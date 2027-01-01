//! A patient may choose terms on their own pass. If a different guarantor
//! is responsible, staff record a signed copy from that person instead.
use super::*;

pub(crate) const DECISION: &str = "financing_decisions";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/financing/paper", post(record_paper))
        .route("/api/financing/agreement/{id}", post(agreement))
}
fn self_pay(x: &Value) -> bool {
    x["snapshot"]["guarantor_id"].is_null()
}
fn signer(c: &Connection, x: &Value) -> ApiResult<String> {
    if self_pay(x) {
        return Ok(text(&x["snapshot"], "patient_name")?.to_owned());
    }
    let p = record(c, "patients", integer(&x["snapshot"], "guarantor_id")?)?;
    if p["status"] != "active" {
        return Err(conflict("Review the active guarantor."));
    }
    Ok(text(&p, "name")?.to_owned())
}
fn normalized(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}
pub(super) fn require_signer(c: &Connection, x: &Value, v: &Value) -> ApiResult<()> {
    let input = text(v, "signer_name")?;
    if input.chars().any(char::is_control)
        || input.chars().count() > 200
        || normalized(&signer(c, x)?) != normalized(input)
    {
        return Err(bad("Use the full name of the responsible person on file."));
    }
    Ok(())
}
fn decide(c: &Connection, mut offer: Value, v: &Value, retry: Option<String>) -> ApiResult<Value> {
    check_revision(&offer, v)?;
    ensure_current(c, &offer)?;
    if v["confirm"] != true {
        return Err(bad("Confirm the selected terms or decline."));
    }
    require_signer(c, &offer, v)?;
    let choice =
        usize::try_from(integer(v, "choice")?).map_err(|_| bad("Select an available option."))?;
    let label = if choice == 0 {
        Value::Null
    } else {
        offer["snapshot"]["options"]
            .get(choice - 1)
            .ok_or_else(|| bad("Select an available option."))?["label"]
            .clone()
    };
    let status = if choice == 0 { "declined" } else { "signed" };
    let channel = if retry.is_some() { "paper" } else { "portal" };
    let decision = create(
        c,
        DECISION,
        json!({
           "patient_id":offer["patient_id"],"offer_id":offer["id"],"offer_revision":offer["revision"],
           "terms_digest":sha256_hex(&offer["snapshot"].to_string()),
           "choice":choice,"label":label,"status":status,"channel":channel,"signer_name":text(v,"signer_name")?,
           "reference":v["reference"],"fingerprint":retry,"request_id":v["request_id"]
        }),
    )?;
    offer["decision_id"] = decision["id"].clone();
    let note = if let Some(name) = label.as_str() {
        format!("Selected {name} · {channel}")
    } else {
        format!("Declined all options · {channel}")
    };
    transition(
        c,
        OFFER,
        &mut offer,
        json!({"status":status,"decision_id":decision["id"],"note":note}),
    )?;
    Ok(decision)
}
async fn record_paper(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "offer_id",
            "revision",
            "choice",
            "reference",
            "signer_name",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, DECISION, &v)?;
    if let Some(d) = replay {
        return Ok(Json(d));
    }
    let x = on_patient(
        &tx,
        integer(&v, "patient_id")?,
        OFFER,
        integer(&v, "offer_id")?,
    )?;
    let reference = text(&v, "reference")?;
    if reference.chars().count() > 180 || reference.chars().any(char::is_control) {
        return Err(bad("Give a short reference to the signed copy."));
    }
    let d = decide(&tx, x, &v, Some(fp))?;
    tx.commit()?;
    Ok(Json(d))
}

pub(super) fn linked(c: &Connection, x: &Value) -> ApiResult<Value> {
    let d = on_patient(
        c,
        integer(x, "patient_id")?,
        DECISION,
        integer(x, "decision_id")?,
    )?;
    if d["offer_id"] != x["id"] || d["terms_digest"] != sha256_hex(&x["snapshot"].to_string()) {
        return Err(conflict("Review the decision and original offer."));
    }
    Ok(d)
}
pub(super) fn selected(x: &Value, d: &Value) -> ApiResult<Value> {
    let index = usize::try_from(integer(d, "choice")?)
        .ok()
        .and_then(|i| i.checked_sub(1));
    index
        .and_then(|i| x["snapshot"]["options"].get(i))
        .cloned()
        .ok_or_else(|| conflict("Check the signed choice."))
}
/// No ledger references, guarantor demographics, source document notes or
/// other offers pass through to a patient-facing decision receipt.
fn receipt(x: &Value, d: &Value) -> ApiResult<Value> {
    let s = &x["snapshot"];
    let option = if d["status"] == "signed" {
        selected(x, d)?
    } else {
        Value::Null
    };
    Ok(
        json!({"id":x["id"],"title":s["title"],"patient_name":s["patient_name"],"valid_through":s["valid_through"],
        "choice":d["choice"],"status":d["status"],"option":option,"signer_name":d["signer_name"],"channel":d["channel"],"received":d["created_at"]}),
    )
}
async fn agreement(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision"])?;
    let c = lock(&db)?;
    let x = on_patient(&c, integer(&v, "patient_id")?, OFFER, id)?;
    check_revision(&x, &v)?;
    check_release(&c, &x)?;
    if !matches!(
        x["status"].as_str(),
        Some("declined" | "signed" | "active" | "closed")
    ) {
        return Err(conflict("The patient decision is unavailable."));
    }
    let decision = linked(&c, &x)?;
    require_signer(&c, &x, &decision)?;
    let result = receipt(&x, &decision)?;
    auth::permissions::guard(&c, OFFER, Some(id), &x)?;
    audit(&c, "print_financing_decision", OFFER, id)?;
    Ok(Json(result))
}

pub(crate) fn release(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    if v["financing_id"].is_null() {
        return Ok(Value::Null);
    }
    let x = on_patient(c, pid, OFFER, integer(v, "financing_id")?)?;
    if !self_pay(&x) {
        return Err(conflict(
            "Record a decision from the guarantor at the desk.",
        ));
    }
    ensure_current(c, &x)?;
    audit(c, "release_financing", OFFER, integer(&x, "id")?)?;
    Ok(
        json!({"id":x["id"],"revision":x["revision"],"digest":sha256_hex(&x["snapshot"].to_string())}),
    )
}
fn scoped(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let id = scope["id"]
        .as_i64()
        .ok_or_else(|| conflict("This pass does not include payment options."))?;
    let x = on_patient(c, pid, OFFER, id)?;
    if !self_pay(&x) || scope["digest"] != sha256_hex(&x["snapshot"].to_string()) {
        return Err(conflict(
            "Request current payment options from the practice.",
        ));
    }
    Ok(x)
}
pub(crate) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    if scope.is_null() {
        return Ok(Value::Null);
    }
    let x = scoped(c, pid, scope)?;
    if x["status"] == "offered"
        && x["revision"] == scope["revision"]
        && ensure_current(c, &x).is_ok()
    {
        let s = &x["snapshot"];
        return Ok(
            json!({"id":x["id"],"revision":x["revision"],"status":"offered","title":s["title"],"principal_cents":s["principal_cents"],"valid_through":s["valid_through"],"options":s["options"]}),
        );
    }
    if matches!(
        x["status"].as_str(),
        Some("declined" | "signed" | "active" | "closed")
    ) && check_release(c, &x).is_ok()
    {
        let d = linked(c, &x)?;
        if d["channel"] == "portal" && d["offer_revision"] == scope["revision"] {
            return receipt(&x, &d);
        }
    }
    Ok(Value::Null)
}
pub(crate) fn respond(c: &Connection, pid: i64, scope: &Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "action",
            "offer_id",
            "revision",
            "choice",
            "signer_name",
            "confirm",
        ],
    )?;
    let x = scoped(c, pid, scope)?;
    if v["offer_id"] != x["id"] || v["revision"] != scope["revision"] {
        return Err(conflict("Choose the payment options on this pass."));
    }
    decide(c, x, v, None)?;
    Ok(())
}
