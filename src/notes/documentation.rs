//! Review documentation for completed visits and completed services separately.
//! A date match alone is never proof that a clinician documented a service.
use super::*;
use std::collections::BTreeMap;
mod assignment;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/documentation.js",
            asset(
                "text/javascript",
                include_str!("../../static/documentation.js"),
            ),
        )
        .route(
            "/documentation.css",
            asset("text/css", include_str!("../../static/documentation.css")),
        )
        .route(
            "/documentation-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/documentation-model.js"),
            ),
        )
        .route("/api/care/documentation/report", post(report))
        .route("/api/care/documentation/policy", post(policy))
        .route("/api/care/documentation/assign", post(assignment::assign))
}
async fn policy(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &["previous_id", "codes", "reason", "request_id", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, RULES, &v)?;
    if let Some(p) = prior {
        return Ok((StatusCode::OK, Json(p)));
    }
    let previous = list(&tx, RULES)?.pop();
    if previous.as_ref().map(|x| &x["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "Documentation settings changed. Refresh before saving.",
        ));
    }
    let mut codes = BTreeSet::new();
    for item in v["codes"]
        .as_array()
        .filter(|a| a.len() <= 100)
        .ok_or_else(|| bad("List up to 100 procedure codes"))?
    {
        let code = procedure_catalog::canonical(
            item.as_str()
                .ok_or_else(|| bad("Use valid procedure codes"))?,
            false,
        )?;
        if !codes.insert(code) {
            return Err(bad("List each procedure code once"));
        }
    }
    let reason = text(&v, "reason")?;
    if reason.len() > 500 {
        return Err(bad("Use a brief reason for changing the report"));
    }
    let entry = create(
        &tx,
        RULES,
        json!({"codes":codes,"previous_id":v["previous_id"],"reason":reason,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(entry)))
}
fn dates(v: &Value) -> ApiResult<(NaiveDate, NaiveDate)> {
    object(v, &["from", "through"])?;
    let from = canonical_day(text(v, "from")?)?;
    let through = canonical_day(text(v, "through")?)?;
    if !(0..=365).contains(&(through - from).num_days()) {
        return Err(bad("Choose a period of 1 to 366 days"));
    }
    Ok((from, through))
}
async fn report(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let (from, through) = dates(&v)?;
    let report = build(&c, from, through)?;
    audit(&c, "documentation_review", "note_drafts", 0)?;
    Ok(Json(report))
}

struct Register {
    patients: BTreeMap<i64, Value>,
    placements: Vec<Value>,
    sites: BTreeMap<i64, Value>,
    visits: BTreeMap<i64, Value>,
    services: BTreeMap<i64, Value>,
}
fn indexed(c: &Connection, k: &str) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, k)?
        .into_iter()
        .map(|v| Ok((integer(&v, "id")?, v)))
        .collect()
}
impl Register {
    fn load(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            patients: indexed(c, "patients")?,
            placements: list(c, "room_placements")?,
            sites: indexed(c, "office_sites")?,
            visits: indexed(c, "appointments")?,
            services: indexed(c, "procedures")?,
        })
    }
    fn patient(&self, pid: i64) -> ApiResult<&Value> {
        self.patients
            .get(&pid)
            .ok_or_else(|| bad("A chart in this report is missing"))
    }
    fn site(&self, visit: &Value, day: NaiveDate) -> ApiResult<Value> {
        Ok(
            office::placement(&self.placements, text(visit, "operatory")?, day)?
                .and_then(|x| x["site_id"].as_i64())
                .and_then(|id| self.sites.get(&id))
                .map_or(Value::Null, |s| office::tag(s, "visit")),
        )
    }
    fn service_day(&self, s: &Value) -> ApiResult<NaiveDate> {
        clinical_history::clinical_day(text(s, "completed_at")?)
            .ok_or_else(|| bad("A completed service has no valid date"))
    }
    fn matches_visit(&self, v: &Value, pid: i64, day: NaiveDate) -> Option<&Value> {
        self.visits.get(&v.as_i64()?).filter(|a| {
            a["patient_id"] == pid
                && active(a)
                && timestamp(a, "start").is_ok_and(|d| d.date() == day)
        })
    }
}

// Use separate indexes for each type so a legacy id collision cannot link
// a procedure to a visit. Keys include the patient and the service date.
type Subject = (&'static str, i64, i64, NaiveDate);
#[derive(Default)]
struct Evidence {
    notes: Vec<Value>,
    links: BTreeMap<Subject, Vec<usize>>,
    prior: BTreeMap<Subject, Vec<i64>>,
}
impl Evidence {
    fn attach(&mut self, subject: Subject) {
        self.links
            .entry(subject)
            .or_default()
            .push(self.notes.len());
    }
    fn collect(
        c: &Connection,
        register: &Register,
        from: NaiveDate,
        through: NaiveDate,
    ) -> ApiResult<Self> {
        let mut evidence = Self::default();
        let mut reviewers = BTreeMap::new();
        for e in list(c, "note_endorsements")? {
            let id = integer(&e, "signed_note_id")?;
            match e["action"].as_str() {
                Some("cosign") => {
                    reviewers.insert(id, Value::Null);
                }
                Some("reassign") => {
                    reviewers.insert(id, e["reviewer"].clone());
                }
                _ => (),
            }
        }
        for (kind, draft) in [
            ("note_drafts", true),
            ("signed_notes", false),
            ("examinations", false),
        ] {
            for n in list(c, kind)? {
                if draft && n["status"] != "draft" {
                    continue;
                }
                let exam = kind == "examinations";
                if exam && n["status"] != "signed" {
                    continue;
                }
                let line = if draft { &n["content"] } else { &n };
                let id = integer(&n, "id")?;
                let pid = integer(&n, "patient_id")?;
                let day = date(line, if exam { "exam_date" } else { "service_date" })?;
                let inside = (from..=through).contains(&day);
                let visit = register.matches_visit(&line["appointment_id"], pid, day);
                let mut linked = 0;
                let mut services = Vec::new();
                let mut changes = false;
                if inside
                    && let Some(a) = visit
                    && a["status"] == "completed"
                {
                    evidence.attach(("visit", integer(a, "id")?, pid, day));
                    linked += 1;
                }
                if let Some(ids) = line["procedure_ids"].as_array() {
                    for sid in ids.iter().filter_map(Value::as_i64) {
                        let Some(s) = register
                            .services
                            .get(&sid)
                            .filter(|s| s["patient_id"] == pid && s["status"] == "completed")
                        else {
                            continue;
                        };
                        let completed = register.service_day(s)?;
                        let key = ("service", sid, pid, completed);
                        let original = line["context"]["services"]
                            .as_array()
                            .and_then(|a| a.iter().find(|entry| entry["id"] == sid));
                        let planned = original.is_none_or(|r| r["status"] != "completed");
                        if !draft && (planned || completed != day) {
                            if (from..=through).contains(&completed) {
                                evidence.prior.entry(key).or_default().push(id);
                            }
                            continue;
                        }
                        if !inside || completed != day {
                            continue;
                        }
                        if planned {
                            changes = true
                        }
                        services.push(s);
                        evidence.attach(key);
                        linked += 1;
                    }
                }
                if !inside {
                    continue;
                }
                let owner = if draft {
                    &n["assignee"]
                } else {
                    reviewers.get(&id).unwrap_or(&n["reviewer"])
                };
                let missing = line["missing"].as_array().map_or(0, Vec::len);
                let empty = draft
                    && line["rendered"]
                        .as_str()
                        .is_none_or(|t| t.trim().is_empty());
                let status = if draft {
                    if missing > 0 || empty || changes {
                        "incomplete"
                    } else {
                        "unsigned"
                    }
                } else if !owner.is_null() {
                    "review"
                } else {
                    "signed"
                };
                let site = if let Some(a) = visit {
                    register.site(a, day)?
                } else if let Some(first) = services.first().filter(|first| {
                    services
                        .iter()
                        .all(|s| s["service_location"]["id"] == first["service_location"]["id"])
                }) {
                    first["service_location"].clone()
                } else {
                    Value::Null
                };
                let provider = line["provider"]
                    .as_str()
                    .filter(|p| !p.is_empty())
                    .or_else(|| visit.and_then(|a| a["provider"].as_str()))
                    .unwrap_or("");
                evidence.notes.push(json!({"id":id,"kind":kind,"patient_id":pid,"patient":register.patient(pid)?["name"],"day":day,"provider":provider,
       "site":site,"owner":owner,"author":n["recorded_by"],"status":status,"missing":missing,"empty":empty,"changes":changes,"linked":linked}));
            }
        }
        Ok(evidence)
    }
}
fn build(c: &Connection, from: NaiveDate, through: NaiveDate) -> ApiResult<Value> {
    let register = Register::load(c)?;
    let evidence = Evidence::collect(c, &register, from, through)?;
    let policy = list(c, RULES)?.pop().unwrap_or(Value::Null);
    let skip: BTreeSet<_> = policy["codes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut care = Vec::new();
    for (kind, items) in [("visit", &register.visits), ("service", &register.services)] {
        let visit = kind == "visit";
        for (&id, item) in items {
            if item["status"] != "completed" {
                continue;
            }
            let day = if visit {
                timestamp(item, "start")?.date()
            } else {
                register.service_day(item)?
            };
            if !(from..=through).contains(&day) {
                continue;
            }
            let pid = integer(item, "patient_id")?;
            let person = register.patient(pid)?;
            let key = (kind, id, pid, day);
            let notes = evidence.links.get(&key).map_or(&[][..], Vec::as_slice);
            let prior = evidence.prior.get(&key).map_or(&[][..], Vec::as_slice);
            let category = if visit { None } else { item["code"].as_str() };
            let excluded =
                category.is_some_and(|code| skip.contains(code.to_ascii_uppercase().as_str()));
            let site = if visit {
                register.site(item, day)?
            } else {
                item["service_location"].clone()
            };
            let visit_id = if visit {
                Some(id)
            } else {
                register
                    .matches_visit(&item["completed_visit_id"], pid, day)
                    .filter(|a| a["status"] == "completed" && a["provider"] == item["provider"])
                    .and_then(|a| a["id"].as_i64())
            };
            // An independently signed entry covers the subject. Additional drafts or
            // co-signatures are always present in the Notes view regardless of coverage.
            let status = ["signed", "review", "incomplete", "unsigned"]
                .into_iter()
                .find(|status| {
                    notes
                        .iter()
                        .any(|idx| evidence.notes[*idx]["status"] == *status)
                })
                .unwrap_or(if excluded { "excluded" } else { "missing" });
            let mut row = json!({"kind":kind,"id":id,"patient_id":pid,"patient":person["name"],"day":day,"provider":item["provider"],"site":site,"code":category,
      "tooth":item["tooth"],"visit_id":visit_id,"time":item["start"],"status":status,"notes":notes,"prior":prior});
            if status == "missing" {
                row["digest"] = json!(sha256_hex(
                    &json!([&row, &policy["id"], &person["dob"], &person["status"], item])
                        .to_string()
                ));
            }
            care.push(row);
        }
    }
    Ok(
        json!({"from":from,"through":through,"care":care,"notes":evidence.notes,"policy_id":policy["id"]}),
    )
}
