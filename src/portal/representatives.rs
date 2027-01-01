//! Named and purpose-specific representative access. A shared guarantor,
//! phone or address never authorizes another person's portal session.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, on_patient, signed_attempt, transition};
mod release;
mod session;
pub(super) use session::{act, expire, validate_access, view};
pub(crate) const GRANT: &str = "representative_access";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/representatives.js",
            asset(
                "text/javascript",
                include_str!("../../static/representatives.js"),
            ),
        )
        .route(
            "/representatives.css",
            asset("text/css", include_str!("../../static/representatives.css")),
        )
        .route("/api/representatives/work", get(work))
        .route("/api/representatives/grant", post(grant))
        .route("/api/representatives/revoke", post(revoke))
        .route("/api/representatives/preview", post(release::preview))
        .route("/api/representatives/issue", post(release::issue))
}

fn stale() -> ApiError {
    conflict(
        "The patient, contact or authorization changed. Review the representative’s access again.",
    )
}
fn note(v: &Value) -> ApiResult<&str> {
    let s = text(v, "reference")?;
    if s.chars().count() > 500 || s.chars().any(char::is_control) {
        return Err(bad(
            "Use a single-line verification reference of up to 500 characters.",
        ));
    }
    Ok(s)
}
fn includes(list: &Value, scope: &str) -> bool {
    list.as_array()
        .is_some_and(|a| a.iter().any(|s| s == scope))
}
fn choices(input: &Value, permitted: &Value) -> ApiResult<Value> {
    let mut selected = BTreeSet::new();
    for item in input
        .as_array()
        .filter(|a| (1..=4).contains(&a.len()))
        .ok_or_else(|| bad("Select at least one permitted purpose."))?
    {
        let s = item
            .as_str()
            .ok_or_else(|| bad("Check the selected purposes."))?;
        if !includes(permitted, s) || !selected.insert(s) {
            return Err(bad("Choose each permitted purpose only once."));
        }
    }
    if selected.contains("confirm") && !selected.contains("visits") {
        return Err(bad("Share visit details before allowing confirmations."));
    }
    Ok(json!(selected))
}
fn candidate(c: &Connection, contact: &Value) -> ApiResult<Value> {
    let pid = integer(contact, "patient_id")?;
    let rep = integer(contact, "relative_id")?;
    if pid == rep || !relatives::in_effect(contact)? {
        return Err(stale());
    }
    let patient = record(c, "patients", pid)?;
    let person = record(c, "patients", rep)?;
    if person["name"] != contact["name"]
        || person["status"] != "active"
        || patient["status"] != "active"
    {
        return Err(stale());
    }
    let mut allowed = vec![];
    let permissions = &contact["permissions"];
    if includes(permissions, "scheduling") {
        allowed.extend(["visits", "confirm"]);
    }
    if includes(permissions, "billing") {
        allowed.push("balance");
    }
    if includes(permissions, "caregiver") || includes(permissions, "guardian") {
        allowed.push("instructions");
    }
    if allowed.is_empty() {
        return Err(bad(
            "No linked scheduling, billing or caregiver permission.",
        ));
    }
    let identity = sha256_hex(
        &json!([
            contact["id"],
            contact["revision"],
            contact["permissions"],
            contact["starts_on"],
            contact["ends_on"],
            pid,
            patient["name"],
            patient["dob"],
            patient["guarantor_id"],
            rep,
            person["name"],
            person["dob"]
        ])
        .to_string(),
    );
    Ok(
        json!({"patient_id":pid,"patient":patient["name"],"representative_id":rep,"name":person["name"],
        "contact_id":contact["id"],"relationship":contact["relationship"],"identity":identity,"permissions":allowed,"ends_on":contact["ends_on"]}),
    )
}
fn valid(c: &Connection, g: &Value) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    if g["status"] != "active" || date(g, "through")? < today {
        return Err(stale());
    }
    let contact = on_patient(
        c,
        integer(g, "patient_id")?,
        "patient_contacts",
        integer(g, "contact_id")?,
    )?;
    let row = candidate(c, &contact)?;
    if row["identity"] != g["identity"] || row["representative_id"] != g["representative_id"] {
        return Err(stale());
    }
    choices(&g["scopes"], &row["permissions"])?;
    Ok(row)
}
async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let mut contacts = vec![];
    for item in list(&c, "patient_contacts")?
        .iter()
        .filter(|a| a["relative_id"].is_i64() && a["status"] == "active")
    {
        match candidate(&c, item) {
            Ok(r) => contacts.push(r),
            Err(e) if e.0.is_client_error() => {}
            Err(e) => return Err(e),
        }
    }
    let mut grants = vec![];
    for mut g in list(&c, GRANT)? {
        g["available"] = json!(match valid(&c, &g) {
            Ok(_) => true,
            Err(e) if e.0.is_client_error() => false,
            Err(e) => return Err(e),
        });
        grants.push(g);
    }
    Ok(Json(
        json!({"today":Local::now().date_naive(),"contacts":contacts,"grants":grants}),
    ))
}
async fn grant(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "contact_id",
            "identity",
            "through",
            "scopes",
            "reference",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, old) = signed_attempt(&tx, GRANT, &v)?;
    if let Some(saved) = old {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    let contact = on_patient(&tx, pid, "patient_contacts", integer(&v, "contact_id")?)?;
    let row = candidate(&tx, &contact)?;
    if row["identity"] != v["identity"] {
        return Err(stale());
    }
    let through = canonical_day(text(&v, "through")?)?;
    let today = Local::now().date_naive();
    if through < today || !row["ends_on"].is_null() && through > date(&row, "ends_on")? {
        return Err(bad(
            "Choose an expiration from today through the contact’s verified end date.",
        ));
    }
    let scopes = choices(&v["scopes"], &row["permissions"])?;
    if includes(&scopes, "balance") {
        billing::identity(&tx, &record(&tx, "patients", pid)?)?;
    }
    for prior in list(&tx, GRANT)? {
        if prior["patient_id"] == pid
            && prior["representative_id"] == row["representative_id"]
            && prior["status"] == "active"
            && date(&prior, "through")? >= today
        {
            return Err(conflict(
                "Revoke the prior authorization for this person before issuing a replacement.",
            ));
        }
    }
    let result = create(
        &tx,
        GRANT,
        json!({"patient_id":pid,"representative_id":row["representative_id"],"representative_name":row["name"],"patient_name":row["patient"],
        "contact_id":row["contact_id"],"relationship":row["relationship"],"scopes":scopes,"identity":row["identity"],"through":through,
        "starts_on":today,"reference":note(&v)?,"status":"active","events":[],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
async fn revoke(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["patient_id", "id", "revision", "reference", "confirm"],
    )?;
    if v["confirm"] != true {
        return Err(bad("Confirm revocation."));
    }
    let mut c = lock(&db)?;
    prepare(&c)?;
    let tx = c.transaction()?;
    let id = integer(&v, "id")?;
    let mut g = on_patient(&tx, integer(&v, "patient_id")?, GRANT, id)?;
    check_revision(&g, &v)?;
    if g["status"] != "active" {
        return Err(stale());
    }
    transition(
        &tx,
        GRANT,
        &mut g,
        json!({"status":"revoked","note":note(&v)?}),
    )?;
    tx.execute("DELETE FROM temp.patient_access WHERE EXISTS(SELECT 1 FROM json_each(scope,'$.representatives') AS r WHERE json_extract(r.value,'$.grant_id')=?)",[id])?;
    tx.commit()?;
    Ok(Json(g))
}
