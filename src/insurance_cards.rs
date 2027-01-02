//! An administrator may release only selected insurance documents for a
//! submitted policy or one enrollment. Billing never opens a chart by file ID.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, signed_attempt};
pub(crate) const EVENT: &str = "insurance_card_releases";
pub(crate) const RECORDS: &[&str] = &[EVENT];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/insurance_cards.js",
            asset(
                "text/javascript",
                include_str!("../static/insurance_cards.js"),
            ),
        )
        .route(
            "/insurance_cards.css",
            asset("text/css", include_str!("../static/insurance_cards.css")),
        )
        .route("/api/insurance-cards/board", post(board))
        .route("/api/insurance-cards/sign", post(sign))
        .route("/api/insurance-cards/open", post(open))
}
fn changed() -> ApiError {
    conflict(
        "This insurance card is unavailable or has changed. Review the current patient and release.",
    )
}
fn hash(v: &Value) -> String {
    sha256_hex(&v.to_string())
}
fn admin() -> bool {
    auth::current_actor().is_some_and(|s| s.role == "admin")
}
fn insurance_document(doc: &Value) -> bool {
    doc["category"]
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case("insurance"))
        && matches!(
            doc["media_type"].as_str(),
            Some("image/png" | "image/jpeg" | "application/pdf")
        )
        && doc["byte_count"]
            .as_u64()
            .is_some_and(|b| (1..=5 * 1024 * 1024).contains(&b))
}
struct Records {
    pid: i64,
    patient: Value,
    docs: BTreeMap<i64, Value>,
    releases: Vec<Value>,
    targets: Vec<Value>,
}
impl Records {
    fn load(c: &Connection, pid: i64) -> ApiResult<Self> {
        let mut p = record(c, "patients", pid)?;
        defaults("patients", &mut p);
        duplicates::consolidation::working(c, pid)?;
        let patient = json!({"name":p["name"],"dob":p["dob"],"status":p["status"],"patient_id":pid,"guarantor_id":p["guarantor_id"]});
        let mut targets = vec![];
        let docs = patient_records(c, "documents", pid)?
            .into_iter()
            .filter(insurance_document)
            .map(|doc| Ok((integer(&doc, "id")?, doc)))
            .collect::<ApiResult<_>>()?;
        let releases = patient_records(c, EVENT, pid)?;
        let decisions = patient_records(c, coverage_intake::REVIEW, pid)?;
        let processed: BTreeSet<_> = decisions
            .iter()
            .filter_map(|r| r["submission_id"].as_i64())
            .collect();
        let submitted = patient_records(c, coverage_intake::INTAKE, pid)?;
        let filed: BTreeMap<_, _> = patient_records(c, uploads::REVIEW, pid)?
            .into_iter()
            .filter(|r| r["decision"] == "filed")
            .filter_map(|r| Some((r["upload_id"].as_i64()?, r["document_id"].as_i64()?)))
            .collect();
        for s in submitted {
            let id = integer(&s, "id")?;
            if processed.contains(&id) || s["front"].is_null() {
                continue;
            }
            let front = s["front"]["upload_id"].as_i64().and_then(|k| filed.get(&k));
            let back = s["back"]["upload_id"].as_i64().and_then(|k| filed.get(&k));
            let src = &s["identity"];
            let current = ["name", "dob", "status", "guarantor_id"]
                .iter()
                .all(|k| src[*k] == p[*k]);
            let ready = current && front.is_some() && (s["back"].is_null() || back.is_some());
            targets.push(json!({"scope":"submission","id":id,"priority":s["priority"],"carrier":s["values"]["carrier"],"plan":s["values"]["plan_name"],
                "subscriber":s["values"]["subscriber_name"],"member":s["values"]["subscriber_id"],"suggested":{"front":front,"back":back},
                "ready":ready&&p["status"]=="active","stamp":hash(&json!([patient,s,front,back]))}));
        }
        for e in patient_records(c, "enrollments", pid)? {
            let plan = record(c, "insurance_plans", integer(&e, "plan_id")?)?;
            let decision = decisions.iter().rev().find(|s| {
                s["enrollment_id"] == e["id"]
                    && s["cards"].as_array().is_some_and(|a| !a.is_empty())
            });
            let mut suggested = json!({});
            if let Some(cards) = decision.and_then(|d| d["cards"].as_array()) {
                for card in cards {
                    if card["status"] == "filed"
                        && matches!(card["side"].as_str(), Some("front" | "back"))
                    {
                        suggested[text(card, "side")?] = card["document_id"].clone();
                    }
                }
            }
            targets.push(json!({"scope":"enrollment","id":e["id"],"priority":e["priority"],"carrier":plan["carrier"],"plan":plan["plan_name"],
                "subscriber":e["subscriber_name"],"member":e["subscriber_id"],"effective_date":e["effective_date"],"end_date":e["end_date"],
                "stamp":hash(&json!([patient,e,plan["carrier"],plan["plan_name"],plan["is_medical"]])),"suggested":suggested,"ready":p["status"]=="active"}));
        }
        Ok(Self {
            pid,
            patient,
            docs,
            releases,
            targets,
        })
    }
    fn target(&self, v: &Value) -> ApiResult<&Value> {
        let id = integer(v, "target_id")?;
        self.targets
            .iter()
            .find(|t| t["scope"] == v["scope"] && t["id"] == id)
            .ok_or_else(changed)
    }
    fn latest(&self, v: &Value) -> Option<&Value> {
        self.releases
            .iter()
            .rev()
            .find(|r| r["scope"] == v["scope"] && r["target_id"] == v["target_id"])
    }
    fn status(&self, t: &Value, last: &Value) -> &'static str {
        if last.is_null() {
            return "unreleased";
        }
        if last["action"] == "withdraw" {
            return "withdrawn";
        }
        if !t["ready"].as_bool().unwrap_or(false) || last["target_stamp"] != t["stamp"] {
            return "changed";
        }
        if last["through"]
            .as_str()
            .and_then(|s| canonical_day(s).ok())
            .is_none_or(|d| d < Local::now().date_naive())
        {
            return "expired";
        }
        let Some(files) = last["files"].as_array().filter(|a| !a.is_empty()) else {
            return "changed";
        };
        for entry in files {
            let Some(doc) = entry["document_id"]
                .as_i64()
                .and_then(|i| self.docs.get(&i))
            else {
                return "changed";
            };
            if doc["revision"] != entry["revision"]
                || doc["media_type"] != entry["media_type"]
                || doc["byte_count"] != entry["byte_count"]
            {
                return "changed";
            }
        }
        "active"
    }
    fn board(&self) -> Value {
        let manager = admin();
        let rows=self.targets.iter().map(|target|{
            let last=self.latest(&json!({"target_id":target["id"],"scope":target["scope"]})).unwrap_or(&Value::Null);
            let phase=self.status(target,last);
            let mut current=target.clone();
            if !manager{current.as_object_mut().unwrap().remove("suggested");}
            current["status"]=json!(phase);
            current["latest_id"]=last["id"].clone();
            current["through"]=last["through"].clone();
            let files=if phase=="active"{last["files"].as_array().unwrap().iter()
                .map(|f|json!({"side":f["side"],"media_type":f["media_type"],"byte_count":f["byte_count"]})).collect::<Vec<_>>()}else{vec![]};
            current["files"]=json!(files);
            current
        }).collect::<Vec<_>>();
        let mut result =
            json!({"patient":self.patient,"targets":rows,"today":Local::now().date_naive()});
        if manager {
            result["documents"]=Value::Array(self.docs.values().map(|doc|json!({"id":doc["id"],"name":doc["name"],"revision":doc["revision"],"media_type":doc["media_type"]})).collect());
            result["history"] = json!(self.releases);
        }
        result
    }
    fn file(&self, c: &Connection, target: &Value, raw: &Value, side: &str) -> ApiResult<Value> {
        object(raw, &["document_id", "revision"])?;
        let id = integer(raw, "document_id")?;
        let doc = self
            .docs
            .get(&id)
            .ok_or_else(|| bad("Select an Insurance document from this patient."))?;
        if target["scope"] == "submission" && target["suggested"][side] != id {
            return Err(bad(
                "Use only the file submitted for this side of the card.",
            ));
        }
        let mut src = raw.clone();
        src["title"] = json!(side);
        let mut file = sharing::checked(c, self.pid, &src)?;
        if file["revision"] != doc["revision"] {
            return Err(changed());
        }
        if target["scope"] == "submission" {
            let ticket = on_patient(c, self.pid, coverage_intake::INTAKE, integer(target, "id")?)?;
            if ticket[side]["digest"] != file["digest"] {
                return Err(changed());
            }
        }
        file["side"] = json!(side);
        Ok(file)
    }
}
// Bind the office review to the latest grant without exposing the underlying
// file identifiers or a chart's release history to the billing user.
pub(crate) fn intake_state(c: &Connection, pid: i64, id: i64) -> ApiResult<Value> {
    let records = Records::load(c, pid)?;
    let key = json!({"scope":"submission","target_id":id});
    let t = records.target(&key)?;
    let last = records.latest(&key).unwrap_or(&Value::Null);
    Ok(json!({"id":last["id"],"status":records.status(t,last)}))
}
async fn board(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id"])?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, EVENT, None, &v)?;
    Ok(Json(Records::load(&c, integer(&v, "patient_id")?)?.board()))
}
async fn sign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::recheck_admin(&tx, &h)?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = prior {
        return Ok(Json(r));
    }
    choice(&v, "action", &["release", "withdraw"])?;
    choice(&v, "scope", &["submission", "enrollment"])?;
    let pid = integer(&v, "patient_id")?;
    let records = Records::load(&tx, pid)?;
    let t = records.target(&v)?;
    let prior = records.latest(&v).unwrap_or(&Value::Null);
    if t["stamp"] != v["target_stamp"] || v["previous_id"] != prior["id"] {
        return Err(changed());
    }
    let mut row = json!({"patient_id":pid,"scope":t["scope"],"target_id":t["id"],"target_stamp":t["stamp"],"previous_id":prior["id"],"action":text(&v,"action")?,"request_id":v["request_id"],"fingerprint":fp});
    if row["action"] == "withdraw" {
        object(
            &v,
            &[
                "action",
                "scope",
                "patient_id",
                "target_id",
                "target_stamp",
                "previous_id",
                "reason",
                "confirm",
                "request_id",
            ],
        )?;
        if prior["action"] != "release" {
            return Err(changed());
        }
        choice(
            &v,
            "reason",
            &["replaced", "incorrect", "consent", "closed"],
        )?;
        row["reason"] = json!(text(&v, "reason")?);
    } else {
        object(
            &v,
            &[
                "action",
                "scope",
                "patient_id",
                "target_id",
                "target_stamp",
                "previous_id",
                "front",
                "back",
                "through",
                "reviewed",
                "confirm",
                "request_id",
            ],
        )?;
        if v["reviewed"] != true || t["ready"] != true {
            return Err(bad(
                "Review the patient, coverage and each original before releasing the card.",
            ));
        }
        let day = canonical_day(text(&v, "through")?)?;
        if !(0..=366).contains(&(day - Local::now().date_naive()).num_days()) {
            return Err(bad(
                "Choose a last day from today through 366 days from today.",
            ));
        }
        let front = records.file(&tx, t, &v["front"], "front")?;
        let mut files = vec![front];
        if !v["back"].is_null() {
            let back = records.file(&tx, t, &v["back"], "back")?;
            if files[0]["digest"] == back["digest"] {
                return Err(bad("Select a different back, or use one complete file."));
            }
            files.push(back);
        }
        row["through"] = json!(day);
        row["files"] = json!(files);
    }
    let item = create(&tx, EVENT, row)?;
    tx.commit()?;
    Ok(Json(item))
}
async fn open(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Response> {
    origin(&h)?;
    object(
        &v,
        &["patient_id", "scope", "target_id", "release_id", "side"],
    )?;
    choice(&v, "side", &["front", "back"])?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, EVENT, None, &v)?;
    let pid = integer(&v, "patient_id")?;
    let records = Records::load(&c, pid)?;
    let t = records.target(&v)?;
    let selected = records.latest(&v).ok_or_else(changed)?;
    if selected["id"] != v["release_id"] || records.status(t, selected) != "active" {
        return Err(changed());
    }
    let f = selected["files"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["side"] == v["side"])
        .ok_or_else(changed)?;
    let id = integer(f, "document_id")?;
    let source = on_patient(&c, pid, "documents", id)?;
    let bytes = sharing::file(&c, id, &source)?;
    if f["digest"] != sha256_bytes(&bytes) {
        return Err(changed());
    }
    audit(
        &c,
        if v["side"] == "front" {
            "open_card_front"
        } else {
            "open_card_back"
        },
        EVENT,
        integer(selected, "id")?,
    )?;
    sharing::file_response(text(f, "media_type")?, bytes)
}
