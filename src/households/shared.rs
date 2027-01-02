//! Applying an address or phone to more than one chart is an explicit,
//! reviewed copy. Sharing a number never copies the source's consent.
use super::*;
pub(crate) const UPDATE: &str = "household_contact_changes";
const GROUPS: &[&str] = &["address", "phone", "mobile_phone", "home_phone", "email"];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/shared-contacts.js",
            asset(
                "text/javascript",
                include_str!("../../static/shared-contacts.js"),
            ),
        )
        .route(
            "/shared-contacts.css",
            asset("text/css", include_str!("../../static/shared-contacts.css")),
        )
        .route("/api/households/contact/preview", post(preview_contacts))
        .route("/api/households/contact", post(save_contacts))
        .route("/api/households/contact/log", post(changes))
}
fn details(p: &Value) -> Value {
    let mut o = json!({});
    for key in ADDRESS
        .iter()
        .copied()
        .chain(GROUPS.iter().skip(1).copied())
        .chain(["consent_text"])
    {
        o[key] = json!(p[key].as_str().unwrap_or_default());
    }
    o
}
fn target(p: &Value) -> &str {
    p["mobile_phone"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| p["phone"].as_str().unwrap_or_default().trim())
}
fn update(
    c: &Connection,
    mut p: Value,
    selection: &Value,
    shared: &Value,
) -> ApiResult<(Value, Value)> {
    let pid = integer(&p, "id")?;
    duplicates::consolidation::working(c, pid)?;
    defaults("patients", &mut p);
    if p["status"] == "deceased" || p["status"] == "archived" {
        return Err(conflict(
            "Check the chart status before updating household contacts.",
        ));
    }
    let before = details(&p);
    let keys = selection["groups"]
        .as_array()
        .filter(|s| !s.is_empty() && s.len() <= GROUPS.len())
        .ok_or_else(|| bad("Choose at least one group of fields per selected patient."))?;
    let mut used = BTreeSet::new();
    for key in keys {
        let group = key
            .as_str()
            .filter(|k| GROUPS.contains(k) && used.insert(*k))
            .ok_or_else(|| bad("Choose each contact group only once."))?;
        let single = [group];
        let fields = if group == "address" { ADDRESS } else { &single };
        for k in fields.iter().copied() {
            if !shared[k].is_string() {
                return Err(bad("Include each contact value you want to share."));
            }
            p[k] = json!(short(
                shared,
                k,
                match k {
                    "phone" | "mobile_phone" | "home_phone" => 100,
                    "postal_code" => 50,
                    "region" | "city" => 200,
                    _ => 500,
                }
            )?);
        }
    }
    if target(&p) != target(&before) && before["consent_text"] == "yes" {
        p["consent_text"] = json!("unknown");
    }
    validate(c, "patients", &p, pid)?;
    let after = details(&p);
    let mut diff = vec![];
    for key in before.as_object().into_iter().flat_map(|o| o.keys()) {
        if after[key] != before[key] {
            diff.push(json!({"key":key,"before":before[key],"after":after[key]}))
        }
    }
    let row = json!({"patient_id":pid,"name":p["name"],"changes":diff});
    Ok((p, row))
}
struct Draft {
    people: Vec<Value>,
    view: Value,
}
fn build(c: &Connection, v: &Value) -> ApiResult<Draft> {
    object(v, &["guarantor_id", "shared", "selection", "source_id"])?;
    let h = integer(v, "guarantor_id")?;
    let mut family = BTreeMap::new();
    let mut evidence = Vec::new();
    for mut p in list(c, "patients")? {
        let pid = integer(&p, "id")?;
        if p["guarantor_id"].as_i64().unwrap_or(pid) != h {
            continue;
        }
        defaults("patients", &mut p);
        evidence.push(json!([summary(&p), details(&p)]));
        family.insert(pid, p);
    }
    if !family.contains_key(&h) {
        return Err(conflict("Household changed. Reload the patient list."));
    }
    let mut shared = v["shared"].clone();
    if !v["source_id"].is_null() {
        if !shared.is_null() {
            return Err(bad("Choose the saved contact details or enter new ones."));
        }
        let saved = integer(v, "source_id")?;
        let source = family
            .get(&saved)
            .ok_or_else(|| conflict("Choose the source from this household."))?;
        if matches!(source["status"].as_str(), Some("deceased" | "archived")) {
            return Err(conflict("Choose a current household member."));
        }
        shared = details(source);
        shared.as_object_mut().unwrap().remove("consent_text");
    } else {
        object(
            &shared,
            &[
                "phone",
                "home_phone",
                "mobile_phone",
                "email",
                "address",
                "address2",
                "city",
                "region",
                "postal_code",
            ],
        )?;
    }
    let selected = v["selection"]
        .as_array()
        .filter(|rows| !rows.is_empty() && rows.len() <= 100)
        .ok_or_else(|| bad("Choose 1–100 patients to receive these details."))?;
    let mut rows = vec![];
    let mut people = vec![];
    let mut clears = 0;
    for selection in selected {
        object(selection, &["patient_id", "groups"])?;
        let patient_id = integer(selection, "patient_id")?;
        let person = family
            .remove(&patient_id)
            .ok_or_else(|| conflict("Select each patient in this household only once."))?;
        let (updated, row) = update(c, person, selection, &shared)?;
        let Some(diff) = row["changes"].as_array().filter(|d| !d.is_empty()) else {
            continue;
        };
        clears += diff.iter().filter(|x| x["after"] == "").count();
        people.push(updated);
        rows.push(row);
    }
    if rows.is_empty() {
        return Err(bad("The selected details are already the same."));
    }
    let digest = sha256_hex(&json!([v, evidence, rows]).to_string());
    Ok(Draft {
        people,
        view: json!({"members":rows,"clears":clears,"digest":digest}),
    })
}
async fn preview_contacts(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let draft = build(&c, &v)?;
    for row in &draft.people {
        audit(
            &c,
            "preview_household_contact",
            "patients",
            integer(row, "id")?,
        )?;
    }
    Ok(Json(draft.view))
}
async fn save_contacts(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "form",
            "digest",
            "reason",
            "confirm_clear",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, UPDATE, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, UPDATE, &v)?;
    if let Some(saved) = prior {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let reason = text(&v, "reason")?;
    if reason.chars().count() > 500 {
        return Err(bad("Use a reason of up to 500 characters."));
    }
    let draft = build(&tx, &v["form"])?;
    if v["digest"] != draft.view["digest"] {
        return Err(conflict(
            "Contact details or household changed. Review the household again.",
        ));
    }
    if draft.view["clears"] != 0 && v["confirm_clear"] != true {
        return Err(bad("Confirm removal of saved contact information."));
    }
    for p in draft.people {
        let id = integer(&p, "id")?;
        save(&tx, "patients", id, &p)?;
        portal::expire_patient(&tx, id)?;
        audit(&tx, "update_household_contact", "patients", id)?;
    }
    let record = workflow::create(
        &tx,
        UPDATE,
        json!({"guarantor_id":v["form"]["guarantor_id"],"members":draft.view["members"],"reason":reason,"source_id":v["form"]["source_id"],"request_id":v["request_id"],"fingerprint":fp,"digest":v["digest"]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(record)))
}
async fn changes(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id"])?;
    let id = integer(&v, "patient_id")?;
    let c = lock(&db)?;
    record(&c, "patients", id)?;
    let mut entries = vec![];
    for x in list(&c, UPDATE)?.into_iter().rev() {
        if let Some(member) = x["members"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|m| m["patient_id"] == id)
        {
            entries.push(json!({"id":x["id"],"changes":member["changes"],"reason":x["reason"],"author":x["recorded_by"]["name"],"at":x["created_at"]}));
        }
    }
    audit(&c, "household_contact_history", "patients", id)?;
    Ok(Json(json!({"entries":entries})))
}
