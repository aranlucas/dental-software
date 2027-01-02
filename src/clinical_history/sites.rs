//! Match explicit chart sites and the frozen records cited by a clinical entry.
//! Build the index inside one patient read. Never infer a tooth from free text,
//! a patient, an appointment, a live procedure, or a later case revision.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Filter {
    selected: Vec<String>,
    links: BTreeMap<(&'static str, i64), Vec<String>>,
}

fn values(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn measured(t: &Value) -> bool {
    t["missing"] == true
        || t["implant"] == true
        || t["skip_reason"].as_str().is_some_and(|s| !s.is_empty())
        || t["mobility"].is_number()
        || t["furcation"].is_number()
        || values(&t["sites"]).any(|s| {
            [
                "probing_depth_mm",
                "gingival_margin_mm",
                "mgj_mm",
                "furcation_grade",
                "bleeding",
                "suppuration",
                "plaque",
                "calculus",
            ]
            .into_iter()
            .any(|k| !s[k].is_null())
        })
}
struct Matches<'a> {
    filter: &'a Filter,
    found: BTreeSet<String>,
}
impl Matches<'_> {
    fn add(&mut self, n: &Value) {
        if let Some(s) = n
            .as_str()
            .filter(|s| self.filter.selected.iter().any(|v| v == s))
        {
            self.found.insert(s.to_owned());
        }
    }
    fn list(&mut self, items: &Value) {
        for item in values(items) {
            self.add(if item.is_string() {
                item
            } else {
                &item["tooth"]
            });
        }
    }
    fn inherit(&mut self, kind: &'static str, source: &Value) {
        if let Some(ids) = source
            .as_i64()
            .and_then(|id| self.filter.links.get(&(kind, id)))
        {
            self.found.extend(ids.iter().cloned());
        }
    }
}

impl Filter {
    pub(super) fn parse(param: Option<&str>) -> ApiResult<Self> {
        let mut filter = Self::default();
        if let Some(csv) = param {
            let mut seen = BTreeSet::new();
            for t in csv.split(',') {
                if !teeth::universal(t) || !seen.insert(t) || seen.len() > 104 {
                    return Err(bad(
                        "Use a comma-separated list of distinct Universal tooth identifiers",
                    ));
                }
                filter.selected.push(t.to_owned());
            }
        }
        Ok(filter)
    }
    pub(super) fn enabled(&self) -> bool {
        !self.selected.is_empty()
    }
    // Parents precede children in the history kind list. Records within a
    // single kind are in insertion order and point to older signed entries.
    pub(super) fn parent(&self, k: &str, only: Option<&str>) -> bool {
        self.enabled()
            && match only {
                Some(screenings::EXAM) => k == "perio_exams",
                Some("exam_addenda") => matches!(k, "examinations" | "tooth_findings"),
                Some("examinations") => k == "tooth_findings",
                Some("note_endorsements") => k == "signed_notes",
                Some(prior::REVIEW) => k == prior::ENTRY,
                Some(consults::REVIEW) => k == "referrals",
                Some(cases::decisions::REVIEW) => k == cases::decisions::RECEIPT,
                Some(surgery::FOLLOW) => k == surgery::EVENT,
                _ => false,
            }
    }
    pub(super) fn index(&mut self, kind: &'static str, v: &Value) -> Vec<String> {
        if !self.enabled() {
            return Vec::new();
        }
        let mut m = Matches {
            filter: self,
            found: BTreeSet::new(),
        };
        match kind {
            prior::ENTRY
            | "procedures"
            | "tooth_findings"
            | "referrals"
            | "specialty_records"
            | endo::EVENT
            | "implant_events" => m.add(&v["tooth"]),
            consents::coverage::HISTORY => m.list(&v["tooth_numbers"]),
            "signed_notes" => {
                m.list(&v["tooth_numbers"]);
                m.list(&v["context"]["services"]);
            }
            "note_endorsements" => m.inherit("signed_notes", &v["signed_note_id"]),
            prior::REVIEW => m.inherit(prior::ENTRY, &v["prior_id"]),
            consults::REVIEW => m.inherit("referrals", &v["referral_id"]),
            "examinations" => {
                for id in values(&v["finding_ids"]) {
                    m.inherit("tooth_findings", id);
                }
            }
            "exam_addenda" => m.inherit("examinations", &v["exam_id"]),
            "image_series" => m.list(&v["slots"]),
            screenings::EXAM => {
                m.inherit("perio_exams", &v["chart"]["id"]);
                m.inherit(screenings::EXAM, &v["supersedes_id"]);
            }
            "perio_exams" => {
                for t in values(&v["teeth"]).filter(|t| measured(t)) {
                    m.add(&t["tooth"]);
                }
            }
            "prosthetic_events" => {
                m.list(&v["sites"]);
                m.list(&v["supports"]);
            }
            aftercare::LETTER | diagnosis::REVIEW => m.list(&v["services"]),
            pathology::EVENT => {
                m.list(&v["items"]);
                m.inherit(kind, &v["order_id"]);
            }
            surgery::EVENT => {
                m.list(&v["evaluation"]["teeth"]);
                m.list(&v["services"]);
                m.inherit(kind, &v["evaluation_id"]);
                m.inherit(kind, &v["report_id"]);
            }
            surgery::FOLLOW => m.inherit(surgery::EVENT, &v["departure_id"]),
            cases::decisions::RECEIPT => {
                let handout = &v["handout"];
                if let Some(option) = handout["decision"]["selected_option"]
                    .as_u64()
                    .and_then(|n| handout["options"].get(n as usize))
                {
                    m.list(&option["lines"]);
                }
            }
            cases::decisions::REVIEW => m.inherit(cases::decisions::RECEIPT, &v["decision_id"]),
            _ => {}
        };
        if m.found.is_empty() {
            return Vec::new();
        }
        let ids: Vec<_> = self
            .selected
            .iter()
            .filter(|s| m.found.contains(*s))
            .cloned()
            .collect();
        if matches!(
            kind,
            "tooth_findings"
                | "signed_notes"
                | "examinations"
                | "referrals"
                | prior::ENTRY
                | pathology::EVENT
                | surgery::EVENT
                | cases::decisions::RECEIPT
        ) && let Some(id) = v["id"].as_i64()
        {
            self.links.insert((kind, id), ids.clone());
        }
        ids
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sites_only_inherit_explicit_links_within_the_right_type() {
        let mut f = Filter::parse(Some("2,1,A,TS")).unwrap_or_else(|e| panic!("{}", e.1));
        let r = json!({"id":40,"tooth":"A"});
        assert_eq!(f.index("tooth_findings", &r), ["A"]);
        assert!(
            f.index("note_endorsements", &json!({"signed_note_id":40}))
                .is_empty()
        );
        assert_eq!(
            f.index("examinations", &json!({"id":41,"finding_ids":[40,900]})),
            ["A"]
        );
        assert_eq!(f.index("exam_addenda", &json!({"exam_id":41})), ["A"]);
        assert_eq!(
            f.index(
                "image_series",
                &json!({"slots":[{"tooth":"1"},{"tooth":"11"},{"tooth":"2"}]})
            ),
            ["2", "1"]
        );
        assert_eq!(
            f.index(
                "prosthetic_events",
                &json!({"sites":["2","3"],"supports":["TS","BS"]})
            ),
            ["2", "TS"]
        );
        assert_eq!(
            f.index(
                surgery::EVENT,
                &json!({"id":80,"evaluation":{"teeth":["2"]},"services":[{"tooth":"TS"}]})
            ),
            ["2", "TS"]
        );
        assert_eq!(
            f.index(surgery::EVENT, &json!({"id":81,"evaluation_id":80})),
            ["2", "TS"]
        );
        assert_eq!(
            f.index(surgery::FOLLOW, &json!({"departure_id":81})),
            ["2", "TS"]
        );
        assert_eq!(
            f.index(pathology::EVENT, &json!({"id":82,"items":[{"tooth":"A"}]})),
            ["A"]
        );
        assert_eq!(f.index(pathology::EVENT, &json!({"order_id":82})), ["A"]);
        let decision = json!({"id":85,"handout":{"decision":{"selected_option":1},"options":[{"lines":[{"tooth":"TS"}]},{"lines":[{"tooth":"1"}]}]}});
        assert_eq!(f.index(cases::decisions::RECEIPT, &decision), ["1"]);
        assert_eq!(
            f.index(cases::decisions::REVIEW, &json!({"decision_id":85})),
            ["1"]
        );
        assert!(
            f.index(
                "notes",
                &json!({"id":90,"body":"Tooth 1","appointment_id":81})
            )
            .is_empty()
        );
    }
    #[test]
    fn sites_ignore_empty_perio_rows_but_preserve_skips_zero_and_negative_findings() {
        let mut f = Filter::parse(Some("1,2,3,4,5,6,7,8")).unwrap_or_else(|e| panic!("{}", e.1));
        let new_sites = json!({"teeth":[{"tooth":"1","sites":[{"site":"B","mgj_mm":0}]},{"tooth":"2","sites":[{"site":"L","furcation_grade":0}]},{"tooth":"3","sites":[{"site":"B","mgj_mm":null,"furcation_grade":null}]}]});
        assert_eq!(f.index("perio_exams", &new_sites), ["1", "2"]);
        let v = json!({"teeth":[{"tooth":"1","sites":[{"site":"B","bleeding":null}]},
            {"tooth":"2","missing":true},{"tooth":"3","skip_reason":"Not examined"},
            {"tooth":"4","sites":[{"site":"B","bleeding":false}]},{"tooth":"5","mobility":0},
            {"tooth":"6","sites":[{"site":"B","probing_depth_mm":0}]},{"tooth":"7","implant":true},
            {"tooth":"8","sites":[{"site":"ML","gingival_margin_mm":-2}]}]});
        assert_eq!(
            f.index("perio_exams", &v),
            ["2", "3", "4", "5", "6", "7", "8"]
        );
    }
}
