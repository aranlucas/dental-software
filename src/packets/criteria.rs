//! Match on the visit day. Multiple values within a filter are alternatives.
//! Every configured filter must match. Never infer a scheduled procedure
//! from the free-text reason, the patient's treatment plan or another visit.
use super::*;
use serde::Serialize;

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Rule {
    min_age: Option<u32>,
    max_age: Option<u32>,
    office_ids: Vec<i64>,
    visit_type_ids: Vec<i64>,
    providers: Vec<String>,
    codes: Vec<String>,
}
impl Rule {
    pub(super) fn parse(packet: &Value) -> ApiResult<Self> {
        match packet.get("criteria") {
            None => Ok(Self::default()),
            Some(raw) => serde_json::from_value(raw.clone()).map_err(|_| {
                bad("Choose valid age limits, offices, visit types, providers and codes.")
            }),
        }
    }
    pub(super) fn validate(c: &Connection, v: &Value) -> ApiResult<Self> {
        let mut rule = Self::parse(v)?;
        if rule.min_age.unwrap_or(0) > rule.max_age.unwrap_or(150)
            || rule.max_age.is_some_and(|x| x > 150)
        {
            return Err(bad(
                "Use whole years from 0 to 150 with the lower age first.",
            ));
        }
        for (kind, ids) in [
            ("office_sites", &rule.office_ids),
            ("visit_types", &rule.visit_type_ids),
        ] {
            if ids.len() > 50 || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
                return Err(bad("Select up to 50 different offices or visit types."));
            }
            for id in ids {
                if *id <= 0 || record(c, kind, *id)?["active"] != true {
                    return Err(conflict("Choose active offices and visit types."));
                }
            }
        }
        if rule.providers.len() > 50 || rule.codes.len() > 100 {
            return Err(bad(
                "Select up to 50 providers and 100 procedure codes per packet.",
            ));
        }
        let mut unique = BTreeSet::new();
        if !rule.providers.is_empty() {
            let directory = list(c, "providers")?;
            let choices: BTreeSet<String> = if directory.is_empty() {
                let mut names = BTreeSet::new();
                for k in ["schedules", "recurring_schedules", "appointments"] {
                    for item in list(c, k)? {
                        for field in ["provider", "secondary_provider"] {
                            if let Some(name) = item[field].as_str() {
                                names.insert(name.to_string());
                            }
                        }
                    }
                }
                names
            } else {
                directory
                    .iter()
                    .filter(|r| r["active"] == true)
                    .filter_map(|r| r["name"].as_str().map(str::to_owned))
                    .collect()
            };
            for p in &rule.providers {
                if p.is_empty() || !choices.contains(p) || !unique.insert(p.clone()) {
                    return Err(bad("Choose each available provider once."));
                }
            }
        }
        unique.clear();
        for code in &mut rule.codes {
            *code = procedure_catalog::canonical(code, false)?;
            if !unique.insert(code.clone()) {
                return Err(bad("Each procedure code must be distinct."));
            }
        }
        Ok(rule)
    }
    fn needs_visit(&self) -> bool {
        !self.visit_type_ids.is_empty()
            || !self.office_ids.is_empty()
            || !self.providers.is_empty()
            || !self.codes.is_empty()
    }
}

pub(super) struct Subject {
    born: Option<NaiveDate>,
    identity: String,
    pub(super) preview: Value,
    pub(super) language: String,
}
impl Subject {
    pub(super) fn new(p: &Value) -> Self {
        let born = p["dob"].as_str().and_then(|s| canonical_day(s).ok());
        let identity = sha256_hex(&json!([p["id"], p["name"], p["dob"], p["status"]]).to_string());
        Self {
            born,
            identity,
            language: p["language"].as_str().unwrap_or("").to_owned(),
            preview: json!({"name":p["name"],"dob":p["dob"]}),
        }
    }
}
pub(super) struct Context {
    rules: BTreeMap<i64, Rule>,
    rooms: Vec<Value>,
    services: BTreeMap<i64, (i64, String)>,
}
impl Context {
    pub(super) fn load(c: &Connection, packets: &[Value], schedule: &[Value]) -> ApiResult<Self> {
        let mut rules = BTreeMap::new();
        for p in packets {
            rules.insert(integer(p, "id")?, Rule::parse(p)?);
        }
        let rooms = if rules.values().any(|r| !r.office_ids.is_empty()) {
            list(c, "room_placements")?
        } else {
            vec![]
        };
        let mut services = BTreeMap::new();
        if rules.values().any(|r| !r.codes.is_empty()) {
            for visit in schedule {
                for id in ids(visit) {
                    if services.contains_key(&id) {
                        continue;
                    }
                    let p = record(c, "procedures", id)?;
                    if matches!(p["status"].as_str(), Some("planned" | "accepted")) {
                        services.insert(
                            id,
                            (
                                integer(&p, "patient_id")?,
                                text(&p, "code")?.to_ascii_uppercase(),
                            ),
                        );
                    }
                }
            }
        }
        Ok(Self {
            rules,
            rooms,
            services,
        })
    }
    pub(super) fn matching(
        &self,
        packet: &Value,
        pid: i64,
        person: &Subject,
        visit: Option<&Value>,
        at: NaiveDate,
    ) -> ApiResult<Option<Value>> {
        let rule = &self.rules[&integer(packet, "id")?];
        let mut matched = json!({});
        if rule.min_age.is_some() || rule.max_age.is_some() {
            let Some(age) = person.born.and_then(|b| at.years_since(b)) else {
                return Ok(None);
            };
            if rule.min_age.is_some_and(|n| age < n) || rule.max_age.is_some_and(|n| age > n) {
                return Ok(None);
            }
            matched["age"] = json!(age);
        }
        if rule.needs_visit() {
            let Some(a) = visit else {
                return Ok(None);
            };
            if !rule.visit_type_ids.is_empty() {
                if !a["visit_type_id"]
                    .as_i64()
                    .is_some_and(|id| rule.visit_type_ids.contains(&id))
                {
                    return Ok(None);
                }
                matched["visit_type_id"] = a["visit_type_id"].clone();
            }
            if !rule.providers.is_empty() {
                let providers = rule
                    .providers
                    .iter()
                    .filter(|name| scheduling::has_provider(a, name))
                    .collect::<Vec<_>>();
                if providers.is_empty() {
                    return Ok(None);
                }
                matched["providers"] = json!(providers);
            }
            if !rule.office_ids.is_empty() {
                let linked = office::placement(&self.rooms, text(a, "operatory")?, at)?
                    .and_then(|v| v["site_id"].as_i64());
                if !linked.is_some_and(|id| rule.office_ids.contains(&id)) {
                    return Ok(None);
                }
                matched["office_id"] = json!(linked);
            }
            if !rule.codes.is_empty() {
                let lines = ids(a)
                    .filter_map(|id| {
                        let (owner, code) = self.services.get(&id)?;
                        (*owner == pid && rule.codes.contains(code))
                            .then(|| json!({"id":id,"code":code}))
                    })
                    .collect::<Vec<_>>();
                if lines.is_empty() {
                    return Ok(None);
                }
                matched["services"] = json!(lines);
            }
        }
        // Compare current identity and assignment at prepare time. Avoid keeping
        // a second copy of demographics or appointment notes in a dispatch.
        let slot = visit.map(|a| {
            json!([
                a["id"],
                a["patient_id"],
                a["provider"],
                a["secondary_provider"],
                a["visit_type_id"],
                a["operatory"],
                a["procedure_ids"],
                a["start"],
                a["end"]
            ])
        });
        let proof = sha256_hex(&json!([person.identity, slot]).to_string());
        Ok(Some(json!({"matched":matched,"proof":proof})))
    }
}
fn ids(visit: &Value) -> impl Iterator<Item = i64> + '_ {
    visit["procedure_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_i64)
}
