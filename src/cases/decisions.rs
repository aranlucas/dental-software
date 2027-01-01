//! Keep decision evidence separate from live charts and later treatment changes.
//! These are declared choices, not identity verification or procedure consent.
use super::*;

pub(crate) const RECEIPT: &str = "treatment_decisions";
pub(crate) const REVIEW: &str = "decision_reviews";

pub(super) fn capture(c: &Connection, case: &Value, input: &Value) -> ApiResult<()> {
    let handout = handout::document(c, case)?;
    let d = &handout["decision"];
    let signer = text(d, "signer")?;
    let portal = auth::current_actor().is_some_and(|a| a.role == "patient_portal");
    let raw = &input["signature"];
    let signature = if raw.is_null() && !portal {
        if signer.len() > 200 {
            return Err(bad("Use a name up to 200 bytes."));
        }
        json!({"method":"reported","signer_role":"representative","signer_name":signer})
    } else {
        let default = json!({"signer_role":"patient","signature_method":"typed","strokes":[]});
        let mut prepared = if raw.is_null() { default } else { raw.clone() };
        object(
            &prepared,
            &[
                "signer_role",
                "guardian_relationship",
                "signature_method",
                "strokes",
            ],
        )?;
        prepared["signer_name"] = json!(signer);
        prepared["acknowledged"] = json!(true);
        let signature = forms::signature(&prepared)?;
        if signature["signer_role"] == "patient" && !same_name(signer, &handout["patient"]) {
            return Err(bad(
                "Use the patient’s full name as shown, or select Guardian and specify the relationship.",
            ));
        }
        signature
    };
    let accepted = d["selected_option"]
        .as_u64()
        .map(|i| handout["options"][i as usize]["name"].clone());
    let pid = integer(case, "patient_id")?;
    workflow::create(
        c,
        RECEIPT,
        json!({
            "case_id":case["id"],"case_revision":case["revision"],"presented_revision":input["revision"],
            "patient_id":pid,"source":if portal{"portal"}else{"office"},"title":handout["name"],
            "status":d["status"],"selected":accepted,"signer":signer,"method":signature["method"],
            "signer_role":signature["signer_role"],"signed_at":d["recorded_at"],
            "signature":signature,"handout":handout
        }),
    )?;
    Ok(())
}
fn same_name(signer: &str, patient: &Value) -> bool {
    let normalize = |s: &str| {
        s.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase()
    };
    patient["name"]
        .as_str()
        .is_some_and(|name| normalize(name) == normalize(signer))
}
pub(crate) fn project(record: &mut Value) {
    if let Some(obj) = record.as_object_mut() {
        obj.remove("signature");
        obj.remove("handout");
    }
}

fn for_case(c: &Connection, id: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, RECEIPT)?.into_iter().find(|d| d["case_id"] == id))
}
fn acknowledgement(c: &Connection, id: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, REVIEW)?
        .into_iter()
        .find(|d| d["decision_id"] == id))
}
pub(super) fn archived(c: &Connection, case: &Value) -> ApiResult<Option<Value>> {
    if !matches!(case["status"].as_str(), Some("accepted" | "declined")) {
        return Ok(None);
    }
    let Some(d) = for_case(c, integer(case, "id")?)? else {
        return Ok(None);
    };
    if d["patient_id"] != case["patient_id"] || d["case_revision"] != case["revision"] {
        return Err(conflict("Check this archived treatment decision."));
    }
    let mut doc = d["handout"].clone();
    doc["receipt"] = json!({"id":d["id"],"source":d["source"],"method":d["method"],"role":d["signer_role"],
        "review":acknowledgement(c,integer(&d,"id")?)?.map(|a|json!({"by":a["recorded_by"]["name"],"at":a["created_at"]}))});
    Ok(Some(doc))
}

pub(crate) async fn evidence(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "case_id"])?;
    let c = lock(&db)?;
    let d = on_patient(&c, integer(&v, "patient_id")?, RECEIPT, id)?;
    if d["case_id"] != integer(&v, "case_id")? {
        return Err(conflict("Check the decision and case."));
    }
    audit(&c, "read_decision_signature", RECEIPT, id)?;
    Ok(Json(
        json!({"signature":d["signature"],"review":acknowledgement(&c,id)?}),
    ))
}
pub(crate) async fn countersign(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "case_id",
            "confirm",
            "decision_status",
            "selected",
            "reviewer",
        ],
    )?;
    let a = auth::current_actor().ok_or_else(|| bad("Sign in to acknowledge a decision."))?;
    if v["confirm"] != true || text(&v, "reviewer")? != a.name {
        return Err(bad(
            "Type your staff display name and confirm the decision review.",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let d = on_patient(&tx, pid, RECEIPT, id)?;
    let case_id = integer(&v, "case_id")?;
    if d["case_id"] != case_id
        || d["status"] != v["decision_status"]
        || d["selected"] != v["selected"]
    {
        return Err(conflict(
            "Review the original choice before countersigning.",
        ));
    }
    if acknowledgement(&tx, id)?.is_some() {
        return Err(conflict("A practice review is already recorded."));
    }
    let review = workflow::create(
        &tx,
        REVIEW,
        json!({"patient_id":pid,"case_id":case_id,"decision_id":id,
        "title":d["title"],"status":"reviewed","decision_status":d["status"],"selected":d["selected"]}),
    )?;
    tx.commit()?;
    Ok(Json(review))
}

pub(crate) fn identity(p: &Value) -> Value {
    json!({"name":p["name"],"dob":p["dob"]})
}
fn personal(d: &Value, p: &Value) -> bool {
    d["patient_id"] == p["id"]
        && p["status"] == "active"
        && d["handout"]["patient"] == identity(p)
        && d["signer_role"] == "patient"
        && d["signer"].as_str().is_some_and(|name| same_name(name, p))
}
pub(crate) fn release(c: &Connection, p: &Value, v: &Value) -> ApiResult<Value> {
    if v["decision_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "decision_id")?;
    let d = on_patient(c, integer(p, "id")?, RECEIPT, id)?;
    if !personal(&d, p) {
        return Err(conflict(
            "Only personal decisions matching the active patient can be released.",
        ));
    }
    Ok(json!(id))
}
fn patient_copy(d: &Value) -> Value {
    let h = &d["handout"];
    let selected=h["decision"]["selected_option"].as_u64().map(|index|{
        let o=&h["options"][index as usize];
        let lines=o["lines"].as_array().into_iter().flatten().map(|l|json!({
            "description":l["description"],"phase":l["phase"],"tooth":l["tooth"],"fee_cents":l["fee_cents"]
        })).collect::<Vec<_>>();
        json!({"name":o["name"],"total_cents":o["total_cents"],"insurance_cents":o["insurance_cents"],
          "membership":o["membership"],"discount":o["discount"],"estimate":o["estimate"],"lines":lines})
    });
    json!({"case_id":d["case_id"],"title":d["title"],"status":d["status"],"signed_at":d["signed_at"],
        "signer":d["signer"],"selected":selected})
}
pub(crate) fn portal(c: &Connection, p: &Value, scope: &Value) -> ApiResult<Vec<Value>> {
    let mut receipts = Vec::new();
    if p["status"] != "active" || scope["case_identity"] != identity(p) {
        return Ok(receipts);
    }
    if let Some(id) = scope["decision_id"].as_i64() {
        let d = on_patient(c, integer(p, "id")?, RECEIPT, id)?;
        if personal(&d, p) {
            receipts.push(patient_copy(&d));
        }
    }
    if let Some(id) = scope["case_id"].as_i64()
        && let Some(d) = for_case(c, id)?
        && d["source"] == "portal"
        && d["presented_revision"] == scope["case_revision"]
        && d["patient_id"] == p["id"]
        && d["handout"]["patient"] == identity(p)
    {
        receipts.push(patient_copy(&d));
    }
    Ok(receipts)
}
