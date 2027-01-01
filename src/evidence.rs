//! Practice-entered claim attachment checklists. They are local policies,
//! never a live payer lookup. Keep subscriber and fee data out of clinical
//! requests and keep source documents out of the financial worklist.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, on_patient, signed_attempt};
pub(super) mod edi;
mod material;
mod packages;
mod packet_zip;
mod rules;
pub(super) const PROOF: &str = "claim_attachment_proofs";
pub(super) const POLICY: &str = "claim_attachment_policies";
pub(super) const EVENT: &str = "claim_attachment_events";
pub(super) const RECORDS: &[&str] = &[POLICY, EVENT, PROOF, edi::FILE, edi::advice::RESPONSE];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(packages::routes())
        .merge(edi::routes())
        .route(
            "/evidence.js",
            asset("text/javascript", include_str!("../static/evidence.js")),
        )
        .route(
            "/evidence.css",
            asset("text/css", include_str!("../static/evidence.css")),
        )
        .route("/api/evidence/policy", post(rules::publish))
        .route("/api/evidence/work", get(work))
        .route("/api/evidence/event", post(event))
}
const KINDS: &[&str] = &[
    "radiograph",
    "photo",
    "perio",
    "narrative",
    "eob",
    "document",
];
fn categories(v: &Value) -> ApiResult<BTreeSet<String>> {
    let items = v
        .as_array()
        .filter(|x| !x.is_empty() && x.len() <= KINDS.len())
        .ok_or_else(|| bad("Select the supporting material."))?;
    let mut result = BTreeSet::new();
    for item in items {
        let kind = item
            .as_str()
            .filter(|s| KINDS.contains(s))
            .ok_or_else(|| bad("Check each attachment type."))?;
        if !result.insert(kind.to_owned()) {
            return Err(bad("Choose each type only once."));
        }
    }
    Ok(result)
}
pub(super) struct Registry {
    policies: BTreeMap<i64, Value>,
    events: BTreeMap<i64, Value>,
}
impl Registry {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let mut events = BTreeMap::new();
        for row in list(c, EVENT)? {
            events.insert(integer(&row, "claim_id")?, row);
        }
        Ok(Self {
            policies: rules::latest(c)?,
            events,
        })
    }
    fn inspect(&self, claim: &Value, patient: &Value) -> ApiResult<Value> {
        let id = integer(claim, "id")?;
        let plan = &claim["plan_snapshot"];
        let policy = claim["plan_id"]
            .as_i64()
            .and_then(|p| self.policies.get(&p))
            .unwrap_or(&Value::Null);
        let last = self.events.get(&id).unwrap_or(&Value::Null);
        let mut types = BTreeSet::new();
        let mut lines = Vec::new();
        for line in claim["lines"].as_array().into_iter().flatten() {
            let code = text(line, "code")?.to_ascii_uppercase();
            let mut matches = BTreeSet::new();
            for (kind, codes) in policy["by_type"].as_object().into_iter().flatten() {
                if codes
                    .as_array()
                    .is_some_and(|v| v.iter().any(|k| k == "*" || k == code.as_str()))
                {
                    matches.insert(kind);
                    types.insert(kind);
                }
            }
            lines.push(json!({"procedure_id":line["procedure_id"],"code":line["code"],"tooth":line["tooth"],"surfaces":line["surfaces"],"suggestions":matches}));
        }
        let basis = sha256_hex(
            &json!([
                id,
                patient["id"],
                patient["name"],
                patient["dob"],
                claim["service_date"],
                claim["plan_id"],
                claim["enrollment_id"],
                policy["id"],
                lines
            ])
            .to_string(),
        );
        let changed = last.is_object() && last["basis"] != basis;
        let status = if !matches!(
            claim["status"].as_str(),
            Some("draft" | "ready" | "submitted")
        ) {
            "closed"
        } else if changed {
            "changed"
        } else if !last.is_null() && last["status"] != "cancelled" {
            text(last, "status")?
        } else if !types.is_empty() {
            "suggested"
        } else {
            "none"
        };
        let blocked = match status {
            "suggested" => policy["enforce"] == true,
            "requested" | "changed" | "returned" | "proposed" | "approved" | "paired" => true,
            _ => false,
        };
        let reference = if matches!(status, "external" | "paired") {
            &last["reference"]
        } else {
            &Value::Null
        };
        let digest = sha256_hex(&json!([basis, claim["status"], last["id"]]).to_string());
        Ok(
            json!({"claim_id":id,"patient_id":patient["id"],"name":patient["name"],"service_date":claim["service_date"],
    "claim_status":claim["status"],"carrier":plan["carrier"],"plan":plan["plan_name"],"plan_id":claim["plan_id"],
    "policy_id":policy["id"],"enforce":policy["enforce"],"suggestions":types,"lines":lines,"basis":basis,"digest":digest,
    "stage":status,"event_id":last["id"],"needs":last["needs"],"assignee":last["assignee"],"due":last["due_date"],
    "reference":reference,"blocked":blocked,"paired":last["status"]=="paired"}),
        )
    }
    pub(super) fn review(&self, c: &Connection, claim: &Value) -> ApiResult<Value> {
        let p = record(c, "patients", integer(claim, "patient_id")?)?;
        self.inspect(claim, &p)
    }
    pub(super) fn for_file(&self, c: &Connection, claim: &Value) -> ApiResult<Value> {
        let id = integer(claim, "id")?;
        let plan = claim["plan_id"].as_i64();
        if !self.events.contains_key(&id) && !plan.is_some_and(|i| self.policies.contains_key(&i)) {
            return Ok(Value::Null);
        }
        let r = self.review(c, claim)?;
        if r["stage"] == "paired" {
            let e = &self.events[&id];
            packages::unexpired(e)?;
            return Ok(
                json!({"policy_id":r["policy_id"],"event_id":r["event_id"],"reference":r["reference"],"paired":true,"profile_id":e["profile_id"]}),
            );
        }
        if r["blocked"] == true {
            return Err(conflict(
                "Review supporting material in Claim attachments before submission.",
            ));
        }
        Ok(json!({"policy_id":r["policy_id"],"event_id":r["event_id"],"reference":r["reference"]}))
    }
}
pub(super) fn gate(c: &Connection, claim: &Value) -> ApiResult<()> {
    if Registry::load(c)?.for_file(c, claim)?["paired"] == true {
        return Err(conflict(
            "Record the paired 837D and 275 together in Claim files.",
        ));
    }
    Ok(())
}
async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let registry = Registry::load(&c)?;
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in to review attachments."))?;
    let clinical = actor.role == "clinician";
    let people = list(&c, "patients")?
        .into_iter()
        .map(|p| (p["id"].as_i64().unwrap_or_default(), p))
        .collect::<BTreeMap<_, _>>();
    let mut rows = Vec::new();
    for claim in list(&c, "claims")? {
        let id = integer(&claim, "id")?;
        if clinical
            && !registry.events.get(&id).is_some_and(|e| {
                e["assignee"]["id"] == actor.id
                    && matches!(
                        e["status"].as_str(),
                        Some("requested" | "returned" | "proposed")
                    )
            })
        {
            continue;
        }
        if !registry.events.contains_key(&id)
            && matches!(claim["status"].as_str(), Some("void" | "received"))
        {
            continue;
        }
        let Some(p) = people.get(&integer(&claim, "patient_id")?) else {
            continue;
        };
        let mut row = registry.inspect(&claim, p)?;
        if clinical {
            if !matches!(
                row["stage"].as_str(),
                Some("requested" | "returned" | "proposed")
            ) {
                continue;
            }
            let last = &registry.events[&id];
            row = json!({"claim_id":id,"patient_id":p["id"],"name":p["name"],"service_date":claim["service_date"],"lines":row["lines"],
       "needs":last["needs"],"note":last["note"],"due":last["due_date"],"assignee":last["assignee"],"stage":row["stage"],"event_id":last["id"],"digest":row["digest"]});
        }
        rows.push(row);
    }
    Ok(Json(json!({"today":Local::now().date_naive(),"rows":rows})))
}
async fn event(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "claim_id",
            "digest",
            "status",
            "needs",
            "assignee_id",
            "due_date",
            "note",
            "reference",
            "confirm",
            "request_id",
        ],
    )?;
    choice(
        &v,
        "status",
        &["requested", "external", "exempt", "cancelled"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let id = integer(&v, "claim_id")?;
    let pid = integer(&v, "patient_id")?;
    let claim = on_patient(&tx, pid, "claims", id)?;
    let registry = Registry::load(&tx)?;
    let current = registry.review(&tx, &claim)?;
    edi::replacement::guard(&tx, id)?;
    if current["paired"] == true {
        return Err(conflict(
            "Ask an administrator to remove the 275 link before changing this request.",
        ));
    }
    if current["stage"] == "closed"
        || current["digest"] != v["digest"]
        || exchange::reserved(&tx, id)?
    {
        return Err(conflict(
            "This claim is closed, changed or in a prepared test file. Refresh the claim or retire the file before continuing.",
        ));
    }
    let note = text(&v, "note")?;
    if note.chars().count() > 600 || note.chars().any(char::is_control) {
        return Err(bad(
            "Enter a single line of up to 600 characters for the review record.",
        ));
    }
    let mut value = json!({"claim_id":id,"patient_id":pid,"previous_id":current["event_id"],"basis":current["basis"],"policy_id":current["policy_id"],"status":v["status"],
 "note":note,"suggestions":current["suggestions"],"request_id":v["request_id"],"fingerprint":fp});
    let status = text(&v, "status")?;
    if status == "requested" || status == "external" {
        let needs = categories(&v["needs"])?;
        if current["enforce"] == true
            && current["suggestions"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|k| !needs.contains(k.as_str().unwrap_or_default()))
        {
            return Err(bad("Include every required type or document an exception."));
        }
        value["needs"] = json!(needs);
    } else if !v["needs"].is_null() {
        return Err(bad("Only select material for a request or delivery."));
    }
    if status == "requested" {
        let due = canonical_day(text(&v, "due_date")?)?;
        if due < Local::now().date_naive() {
            return Err(bad("Use today or a future review date."));
        }
        let owner = integer(&v, "assignee_id")?;
        let staff = team::directory(&tx)?
            .into_iter()
            .find(|s| s["id"] == owner && matches!(s["role"].as_str(), Some("admin" | "clinician")))
            .ok_or_else(|| bad("Choose a current clinical reviewer."))?;
        value["assignee"] = staff;
        value["due_date"] = json!(due);
    } else if !v["due_date"].is_null() || !v["assignee_id"].is_null() {
        return Err(bad("Only assign a clinical request."));
    }
    if status == "external" {
        if matches!(current["stage"].as_str(), Some("approved" | "proposed")) {
            return Err(conflict(
                "Return the active selection for changes or use its approved delivery action.",
            ));
        }
        value["reference"] = json!(control(&tx, &v)?);
    } else if !v["reference"].is_null() {
        return Err(bad("Only give a reference for an outside attachment."));
    }
    if status == "cancelled" && current["event_id"].is_null() {
        return Err(bad("Choose an existing attachment review."));
    }
    let result = create(&tx, EVENT, value)?;
    tx.commit()?;
    Ok(Json(result))
}
fn control<'a>(tx: &Connection, v: &'a Value) -> ApiResult<&'a str> {
    let code = text(v, "reference")?;
    if !(2..=30).contains(&code.len())
        || !code
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == b'-')
    {
        return Err(bad(
            "Use a fictional attachment reference of 2 to 30 letters, digits and dashes.",
        ));
    }
    if list(tx, EVENT)?.iter().any(|e| {
        e["reference"]
            .as_str()
            .is_some_and(|r| r.eq_ignore_ascii_case(code))
    }) {
        return Err(conflict(
            "That attachment reference has already been recorded.",
        ));
    }
    Ok(code)
}
