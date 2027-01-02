//! The selected workplace is a convenience filter. Staff roles and
//! permissions still authorize every record operation independently.
use super::*;

pub(crate) const PREFERENCE: &str = "staff_office_preferences";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/office-picker.js",
            asset(
                "text/javascript",
                include_str!("../../static/office-picker.js"),
            ),
        )
        .route("/api/office/preference", post(set))
}
pub(crate) fn mine(c: &Connection, a: &auth::Actor) -> ApiResult<Value> {
    let row:Option<String>=c.query_row("SELECT data FROM records WHERE kind=? AND json_extract(data,'$.recorded_by.id')=? ORDER BY id DESC LIMIT 1",params![PREFERENCE,a.id],|r|r.get(0)).optional()?;
    let Some(data) = row else {
        return Ok(Value::Null);
    };
    let v: Value =
        serde_json::from_str(&data).map_err(|_| bad("Check the stored office choice."))?;
    Ok(json!({"id":v["id"],"site_id":v["site_id"],"changed_at":v["created_at"]}))
}
async fn set(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "site_id",
            "site_revision",
            "last_id",
            "confirm",
            "request_id",
        ],
    )?;
    let actor = auth::current_actor().ok_or_else(|| bad("Select your office while signed in."))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, PREFERENCE, &v)?;
    if let Some(r) = prior {
        return Ok((StatusCode::OK, Json(r)));
    }
    let current = mine(&tx, &actor)?;
    if current["id"] != v["last_id"] {
        return Err(conflict(
            "Your sign-in office changed. Refresh the workspace before changing it again.",
        ));
    }
    if current["site_id"] == v["site_id"] {
        return Err(bad("Choose a different sign-in office."));
    }
    let selected = if v.get("site_id") == Some(&Value::Null) && v["site_revision"].is_null() {
        None
    } else {
        Some(check_site(
            &tx,
            &json!({"id":v["site_id"],"revision":v["site_revision"]}),
        )?)
    };
    let receipt = workflow::create(
        &tx,
        PREFERENCE,
        json!({"site_id":v["site_id"],"site_name":selected.as_ref().map(|p|&p["name"]),
        "previous_id":v["last_id"],"site_revision":v["site_revision"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
pub(crate) fn check_site(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["id", "revision"])?;
    let site = active_site(c, integer(v, "id")?)?;
    check_revision(&site, v)?;
    Ok(site)
}
pub(crate) fn registration(c: &Connection, choice: &Value) -> ApiResult<Value> {
    if choice.is_null() {
        return Ok(Value::Null);
    }
    auth::permissions::guard(c, "patient_sites", None, choice)?;
    let site = check_site(c, choice)?;
    Ok(tag(&site, "registration"))
}
pub(crate) fn place(c: &Connection, pid: i64, site: &Value) -> ApiResult<()> {
    if !site.is_null() {
        links::save_home(
            c,
            &json!({"patient_id":pid,"site_id":site["id"],"note":"Selected at registration."}),
        )?;
    }
    Ok(())
}
