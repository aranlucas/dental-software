//! Named emergency and administrative contacts. Each relationship is explicit,
//! independent of the guarantor used by the ledger. No proxy login is granted.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, create, object, on_patient, optional, transition};
pub(super) const RECORDS: &[&str] = &["patient_contacts", "practice_flags", "flag_reads"];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/relatives.js",
            asset("text/javascript", include_str!("../static/relatives.js")),
        )
        .route(
            "/relatives.css",
            asset("text/css", include_str!("../static/relatives.css")),
        )
        .route("/api/people/contacts", post(contact))
        .route("/api/people/contacts/{id}/revoke", post(revoke))
        .route("/api/people/flags", post(flag))
        .route("/api/people/flags/{id}/close", post(close))
        .route("/api/people/flags/{id}/read", post(acknowledge))
}

fn labels(v: &Value, key: &str, allowed: &[&str]) -> ApiResult<()> {
    let entries = v[key]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Select at least one option"))?;
    let mut seen = BTreeSet::new();
    for item in entries {
        if !item
            .as_str()
            .is_some_and(|s| allowed.contains(&s) && seen.insert(s))
        {
            return Err(bad("Choose each permitted option once"));
        }
    }
    Ok(())
}
fn window(v: &Value) -> ApiResult<()> {
    let start = canonical_day(text(v, "starts_on")?)?;
    if !v["ends_on"].is_null() && start > canonical_day(text(v, "ends_on")?)? {
        return Err(bad("End date cannot precede start date"));
    }
    Ok(())
}
pub(crate) fn in_effect(row: &Value) -> ApiResult<bool> {
    let today = Local::now().date_naive();
    Ok(row["status"] == "active"
        && date(row, "starts_on")? <= today
        && (row["ends_on"].is_null() || date(row, "ends_on")? >= today))
}
fn required(v: &Value, k: &str) -> ApiResult<()> {
    let s = text(v, k)?;
    if s.len() > 180 || s.chars().any(char::is_control) {
        return Err(bad("Use a short, single-line value"));
    }
    Ok(())
}
fn editable(c: &Connection, kind: &str, id: i64, v: &Value) -> ApiResult<Value> {
    let r = on_patient(c, integer(v, "patient_id")?, kind, id)?;
    check_revision(&r, v)?;
    if r["status"] != "active" {
        return Err(conflict("This record is no longer active"));
    }
    Ok(r)
}
async fn contact(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "name",
            "relative_id",
            "relationship",
            "phone",
            "email",
            "permissions",
            "starts_on",
            "ends_on",
            "source",
            "notes",
            "previous_id",
            "revision",
            "reason",
            "attest",
        ],
    )?;
    normalize(&mut v);
    for key in ["name", "phone", "relationship"] {
        required(&v, key)?;
    }
    window(&v)?;
    let email = optional(&v, "email")?;
    if !email.is_empty()
        && (email.len() > 320 || !email.contains('@') || email.contains(char::is_whitespace))
    {
        return Err(bad("Check the contact email"));
    }
    labels(
        &v,
        "permissions",
        &[
            "emergency",
            "scheduling",
            "billing",
            "guardian",
            "caregiver",
        ],
    )?;
    if v["attest"] != true {
        return Err(bad("Verify this contact and the recorded permissions"));
    }
    let pid = integer(&v, "patient_id")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    record(&tx, "patients", pid)?;
    if !v["relative_id"].is_null() {
        let person = record(&tx, "patients", integer(&v, "relative_id")?)?;
        if person["id"] == pid || matches!(person["status"].as_str(), Some("archived" | "deceased"))
        {
            return Err(bad("Choose another active contact"));
        }
        if person["name"] != v["name"] {
            return Err(conflict(
                "The linked patient's name changed. Check the contact again.",
            ));
        }
    }
    if !v["previous_id"].is_null() {
        let mut old = editable(&tx, "patient_contacts", integer(&v, "previous_id")?, &v)?;
        transition(
            &tx,
            "patient_contacts",
            &mut old,
            json!({"status":"replaced","note":text(&v,"reason")?}),
        )?;
    }
    for r in list(&tx, "patient_contacts")? {
        if r["patient_id"] != pid || r["status"] != "active" {
            continue;
        }
        let same = (!v["relative_id"].is_null() && v["relative_id"] == r["relative_id"])
            || (text(&r, "name")?.eq_ignore_ascii_case(text(&v, "name")?)
                && v["phone"] == r["phone"]);
        if same
            && (v["ends_on"].is_null() || date(&v, "ends_on")? >= date(&r, "starts_on")?)
            && (r["ends_on"].is_null() || date(&r, "ends_on")? >= date(&v, "starts_on")?)
        {
            return Err(conflict(
                "This contact already has a record for these dates. Update it instead.",
            ));
        }
    }
    let row = create(
        &tx,
        "patient_contacts",
        json!({"patient_id":pid,"relative_id":v["relative_id"],"name":v["name"],"phone":v["phone"],"email":email,"relationship":v["relationship"],
        "permissions":v["permissions"],"source":text(&v,"source")?,"notes":optional(&v,"notes")?,"starts_on":v["starts_on"],"ends_on":v["ends_on"],"previous_id":v["previous_id"],"status":"active","events":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(row)))
}
async fn revoke(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["revision", "patient_id", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = editable(&tx, "patient_contacts", id, &v)?;
    transition(
        &tx,
        "patient_contacts",
        &mut row,
        json!({"status":"revoked","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
pub(super) fn recipient(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["contact_id"].is_null() {
        if !v["purpose"].is_null() {
            return Err(bad("Choose a named contact first"));
        }
        return Ok(Value::Null);
    }
    let row = on_patient(
        c,
        integer(v, "patient_id")?,
        "patient_contacts",
        integer(v, "contact_id")?,
    )?;
    if !in_effect(&row)? {
        return Err(conflict("The contact record is not currently in effect"));
    }
    if let Some(id) = row["relative_id"].as_i64() {
        let record = record(c, "patients", id)?;
        if matches!(record["status"].as_str(), Some("deceased" | "archived"))
            || record["name"] != row["name"]
        {
            return Err(conflict(
                "The linked person changed. Check the related contact first.",
            ));
        }
    }
    choice(v, "purpose", &["emergency", "scheduling", "billing"])?;
    if !row["permissions"]
        .as_array()
        .is_some_and(|a| a.contains(&v["purpose"]))
    {
        return Err(conflict("Permission for this purpose was not recorded"));
    }
    if !v["confirmation"].is_null() && v["purpose"] != "scheduling" {
        return Err(bad(
            "Use scheduling permission to update visit confirmation",
        ));
    }
    if v["channel"] == "text" || v["channel"] == "email" && row["email"] == "" {
        return Err(conflict(
            "Choose an available phone or email. Patient texting permissions do not transfer.",
        ));
    }
    Ok(
        json!({"id":row["id"],"name":row["name"],"relationship":row["relationship"],"purpose":v["purpose"]}),
    )
}
async fn flag(State(db): State<Db>, headers: HeaderMap, Json(mut v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "also_for",
            "title",
            "body",
            "priority",
            "pages",
            "starts_on",
            "ends_on",
            "attest",
        ],
    )?;
    normalize(&mut v);
    required(&v, "title")?;
    if text(&v, "body")?.len() > 1200 || v["attest"] != true {
        return Err(bad(
            "Confirm the administrative alert and limit it to 1,200 bytes",
        ));
    }
    labels(&v, "pages", &["Patients", "Chart", "Schedule", "Account"])?;
    choice(&v, "priority", &["routine", "important"])?;
    window(&v)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let pid = integer(&v, "patient_id")?;
    let p = record(&tx, "patients", pid)?;
    let head = p["guarantor_id"].as_i64().unwrap_or(pid);
    let extra = v["also_for"]
        .as_array()
        .filter(|a| a.len() <= 49)
        .ok_or_else(|| bad("Choose up to 49 related patients"))?;
    let mut targets = BTreeSet::from([pid]);
    for id in extra {
        let id = id
            .as_i64()
            .filter(|i| targets.insert(*i))
            .ok_or_else(|| bad("Choose each family member once"))?;
        let other = record(&tx, "patients", id)?;
        if other["guarantor_id"].as_i64().unwrap_or(id) != head {
            return Err(conflict(
                "The selected patients no longer share a guarantor",
            ));
        }
    }
    let mut results = Vec::new();
    for target in targets {
        let row = create(
            &tx,
            "practice_flags",
            json!({"patient_id":target,"origin_patient_id":pid,"pages":v["pages"],"title":v["title"],"body":v["body"],
            "priority":v["priority"],"starts_on":v["starts_on"],"ends_on":v["ends_on"],"status":"active","events":[]}),
        )?;
        results.push(row);
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(json!({"alerts":results}))))
}
async fn close(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision", "reason"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut row = editable(&tx, "practice_flags", id, &v)?;
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in to close an alert"))?;
    if actor.role != "admin" && row["recorded_by"]["id"] != actor.id {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "Only the author or an administrator can close this alert".into(),
        ));
    }
    transition(
        &tx,
        "practice_flags",
        &mut row,
        json!({"status":"closed","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
async fn acknowledge(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["patient_id", "revision"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let flag = editable(&tx, "practice_flags", id, &v)?;
    if !in_effect(&flag)? {
        return Err(conflict("This alert is outside its active dates"));
    }
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in to review an alert"))?;
    let today = Local::now().date_naive().to_string();
    if let Some(existing) = list(&tx, "flag_reads")?
        .into_iter()
        .find(|a| a["flag_id"] == id && a["recorded_by"]["id"] == actor.id && a["day"] == today)
    {
        return Ok(Json(existing));
    }
    let out = create(
        &tx,
        "flag_reads",
        json!({"patient_id":flag["patient_id"],"flag_id":id,"day":today}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
