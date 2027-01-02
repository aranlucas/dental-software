//! Staff registration and changes to direct-guarantor households. Sharing a
//! phone or mailing address never grants contact or representative access.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{object, optional, signed_attempt};
mod reassign;
mod shared;
pub(crate) use reassign::EVENT as MOVE;
pub(crate) use shared::UPDATE as CONTACTS;
pub(crate) const REGISTRATION: &str = "household_registrations";
pub(crate) const PRIVATE: &[&str] = &[REGISTRATION, MOVE, CONTACTS];
const ADDRESS: &[&str] = &["address", "address2", "city", "region", "postal_code"];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .merge(reassign::routes())
        .merge(shared::routes())
        .route(
            "/households.js",
            asset("text/javascript", include_str!("../static/households.js")),
        )
        .route(
            "/households.css",
            asset("text/css", include_str!("../static/households.css")),
        )
        .route("/api/households/preview", post(preview))
        .route("/api/households/register", post(register))
}
fn short<'a>(v: &'a Value, k: &str, max: usize) -> ApiResult<&'a str> {
    let s = optional(v, k)?;
    if s.len() > max || s.chars().any(char::is_control) {
        return Err(bad(&format!(
            "Use a single line for {k} (up to {max} bytes)."
        )));
    }
    Ok(s)
}
fn contact(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "phone",
            "email",
            "address",
            "address2",
            "city",
            "region",
            "postal_code",
        ],
    )?;
    let mut data = json!({});
    for k in ADDRESS.iter().copied().chain(["phone", "email"]) {
        data[k] = json!(short(
            v,
            k,
            if k == "postal_code" {
                50
            } else if k == "phone" {
                100
            } else {
                500
            }
        )?);
    }
    Ok(data)
}
fn person(c: &Connection, v: &Value, shared: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "first_name",
            "last_name",
            "preferred_name",
            "primary_provider",
            "dob",
            "status",
            "address_shared",
            "email_shared",
            "phone_shared",
            "phone",
            "email",
        ],
    )?;
    let given = text(v, "first_name")?;
    let family = short(v, "last_name", 200)?;
    if given.chars().any(char::is_control) {
        return Err(bad("Use a single line for the given name."));
    }
    let status = text(v, "status")?;
    if !matches!(status, "active" | "prospective") {
        return Err(bad("Register an active or prospective patient."));
    }
    let birth = short(v, "dob", 10)?;
    if !birth.is_empty() {
        canonical_day(birth)?;
    }
    let mut p = json!({"name":format!("{given} {family}").trim(),"first_name":given,"last_name":family,
    "preferred_name":short(v,"preferred_name",200)?,"primary_provider":short(v,"primary_provider",200)?,"dob":birth,"status":status});
    for k in ["phone", "email"] {
        let use_shared = v[format!("{k}_shared")]
            .as_bool()
            .ok_or_else(|| bad(&format!("Check the {k} choice for each person.")))?;
        let own = short(v, k, if k == "phone" { 100 } else { 500 })?;
        if use_shared && !own.is_empty() {
            return Err(bad("Choose the household or individual contact value."));
        }
        p[k] = if use_shared {
            shared[k].clone()
        } else {
            json!(own)
        };
    }
    if v["address_shared"]
        .as_bool()
        .ok_or_else(|| bad("Check the address choice for each person."))?
    {
        for k in ADDRESS {
            p[k] = shared[k].clone();
        }
    }
    defaults("patients", &mut p);
    validate(c, "patients", &p, 0)?;
    Ok(p)
}
fn summary(p: &Value) -> Value {
    json!({"name":p["name"],"dob":p["dob"],"id":p["id"],"status":p["status"],"guarantor_id":p["guarantor_id"]})
}
struct Registration {
    people: Vec<Value>,
    payer: Option<usize>,
    existing: Option<i64>,
    review: BTreeSet<i64>,
    view: Value,
}
fn assemble(c: &Connection, v: &Value) -> ApiResult<Registration> {
    object(
        v,
        &[
            "guarantor_id",
            "head_index",
            "shared",
            "people",
            "use_current",
            "registration_office",
        ],
    )?;
    let shared = if v.get("use_current").is_some_and(|x| !x.is_boolean()) {
        return Err(bad("Choose the source of the shared contact details."));
    } else if v["use_current"] == true {
        if !v["shared"].is_null() {
            return Err(bad("Use either saved or entered contact details."));
        }
        let source = record(c, "patients", integer(v, "guarantor_id")?)?;
        let mut details = json!({});
        for k in ADDRESS.iter().copied().chain(["phone", "email"]) {
            details[k] = json!(source[k].as_str().unwrap_or_default());
        }
        contact(&details)?
    } else {
        contact(&v["shared"])?
    };
    let people = v["people"]
        .as_array()
        .filter(|p| !p.is_empty() && p.len() <= 20)
        .ok_or_else(|| bad("Enter 1–20 household members."))?
        .iter()
        .map(|row| person(c, row, &shared))
        .collect::<ApiResult<Vec<_>>>()?;
    let today = Local::now().date_naive();
    let patients = list(c, "patients")?;
    let (payer, existing, head) = if !v["guarantor_id"].is_null() {
        if !v["head_index"].is_null() {
            return Err(bad("Choose just one guarantor."));
        }
        let id = integer(v, "guarantor_id")?;
        let p = record(c, "patients", id)?;
        if p["status"] != "active" || !p["guarantor_id"].is_null() {
            return Err(conflict(
                "The guarantor must be an active head of household.",
            ));
        }
        duplicates::consolidation::working(c, id)?;
        (None, Some(id), summary(&p))
    } else {
        let index = v["head_index"]
            .as_u64()
            .filter(|i| *i < people.len() as u64)
            .ok_or_else(|| bad("Choose a guarantor in this household."))?
            as usize;
        if people[index]["status"] != "active" {
            return Err(bad("Choose an active patient as guarantor."));
        }
        (Some(index), None, summary(&people[index]))
    };
    let mut entered = BTreeSet::new();
    let mut results = Vec::new();
    let mut review = BTreeSet::new();
    for (i, p) in people.iter().enumerate() {
        let key = (
            patient_matches::name_key(text(p, "name")?),
            optional(p, "dob")?,
        );
        if !entered.insert(key) {
            return Err(bad(
                "The same name and birthdate appear twice in this household. Review the entries.",
            ));
        }
        let matches = patient_matches::for_registration(&patients, p);
        let verify = matches.iter().any(|m| m["contact_only"] == false);
        if verify {
            review.insert(i as i64);
        }
        let mut view = p.clone();
        // Preview only registration fields. A staff role must not change the
        // reviewed values when another member of the team completes the form.
        if let Some(fields) = view.as_object_mut() {
            fields.remove("medical_alerts");
            fields.remove("notes");
        }
        let evidence = sha256_hex(&json!(matches).to_string());
        let count = matches.len();
        let first = matches.into_iter().take(12).collect::<Vec<_>>();
        results.push(json!({"index":i,"person":view,"verify":verify,"matches":first,"match_count":count,"match_digest":evidence}));
    }
    let family = patients
        .iter()
        .filter(|p| existing.is_some_and(|id| p["guarantor_id"] == id))
        .map(summary)
        .collect::<Vec<_>>();
    let office = office::picker::registration(c, &v["registration_office"])?;
    let mut view = json!({"office":office,"head":head,"head_index":payer,"existing_members":family,"people":results,"date":today});
    view["digest"] = json!(sha256_hex(&json!([v, view]).to_string()));
    Ok(Registration {
        people,
        payer,
        existing,
        review,
        view,
    })
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let r = assemble(&c, &v)?;
    audit(
        &c,
        "preview_household",
        "patients",
        r.existing.unwrap_or_default(),
    )?;
    Ok(Json(r.view))
}
fn overrides(v: &Value, expected: &BTreeSet<i64>) -> ApiResult<BTreeMap<i64, String>> {
    let rows = v["verified"]
        .as_array()
        .filter(|a| a.len() == expected.len())
        .ok_or_else(|| bad("Review each possible name match."))?;
    let mut notes = BTreeMap::new();
    for r in rows {
        object(r, &["index", "reason"])?;
        let i = integer(r, "index")?;
        let reason = short(r, "reason", 500)?;
        if reason.is_empty()
            || !expected.contains(&i)
            || notes.insert(i, reason.to_owned()).is_some()
        {
            return Err(bad(
                "Explain why each matching name needs a separate chart.",
            ));
        }
    }
    Ok(notes)
}
async fn register(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(&v, &["form", "digest", "verified", "confirm", "request_id"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, REGISTRATION, None, &v)?;
    let (fingerprint, prior) = signed_attempt(&tx, REGISTRATION, &v)?;
    if let Some(r) = prior {
        return Ok((StatusCode::OK, Json(r)));
    }
    let mut r = assemble(&tx, &v["form"])?;
    if v["digest"] != r.view["digest"] {
        return Err(conflict(
            "Household details or possible matches changed. Review registration again.",
        ));
    }
    let verified = overrides(&v, &r.review)?;
    let mut ids = vec![0; r.people.len()];
    let guarantor = if let Some(i) = r.payer {
        let p = insert(&tx, "patients", r.people[i].take())?;
        ids[i] = integer(&p, "id")?;
        ids[i]
    } else {
        r.existing.ok_or_else(|| bad("Choose a guarantor."))?
    };
    for (i, mut p) in r.people.into_iter().enumerate() {
        if r.payer == Some(i) {
            continue;
        }
        p["guarantor_id"] = json!(guarantor);
        ids[i] = integer(&insert(&tx, "patients", p)?, "id")?;
    }
    for id in &ids {
        office::picker::place(&tx, *id, &r.view["office"])?;
    }
    let event = workflow::create(
        &tx,
        REGISTRATION,
        json!({"guarantor_id":guarantor,"patient_ids":ids,"site_id":r.view["office"]["id"],"verified":verified,
   "digest":v["digest"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    for id in ids {
        audit(&tx, "register_household", "patients", id)?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
