//! A shared directory for plan administration. Directory links never overwrite
//! submitted claims, enrollment history or independently reviewed file settings.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{check_revision, create, object, optional, signed_attempt, transition};
mod review;
pub(crate) mod subscribers;
pub(crate) mod terms;

pub(crate) const ORG: &str = "payer_organizations";
pub(crate) const GROUP: &str = "payer_groups";
const ACTION: &str = "payer_directory_changes";
pub(crate) const RECORDS: &[&str] = &[ORG, GROUP, ACTION, subscribers::RUN, terms::CHANGE];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/payers.js",
            asset("text/javascript", include_str!("../static/payers.js")),
        )
        .route(
            "/payers.css",
            asset("text/css", include_str!("../static/payers.css")),
        )
        .merge(subscribers::routes())
        .merge(terms::routes())
        .route("/api/payers/preview", post(preview))
        .route("/api/payers/save", post(save_review))
}

pub(crate) fn available(c: &Connection, plan_id: i64) -> ApiResult<()> {
    if list(c, GROUP)?
        .iter()
        .any(|g| g["plan_id"] == plan_id && g["status"] == "retired")
    {
        return Err(conflict(
            "This plan is closed to new enrollments. Select another plan or reopen it in the payer directory.",
        ));
    }
    Ok(())
}

fn field(v: &Value, key: &str, max: usize) -> ApiResult<String> {
    let s = optional(v, key)?;
    if s.chars().count() > max
        || s.chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\r')
    {
        return Err(bad(&format!("Check {key}. Use up to {max} characters.")));
    }
    Ok(s.to_owned())
}
fn required(v: &Value, key: &str, max: usize) -> ApiResult<String> {
    text(v, key)?;
    field(v, key, max)
}

fn compact(s: &str) -> String {
    s.chars()
        .filter(|x| x.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}
fn org_values(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "kind", "name", "contact", "payer_id", "phone", "fax", "email", "address", "notes",
        ],
    )?;
    choice(v, "kind", &["payer", "employer"])?;
    let name = required(v, "name", 140)?;
    if compact(&name).is_empty() {
        return Err(bad("Use a name with letters or numbers."));
    }
    let mut values = json!({"kind":text(v,"kind")?,"name":name,"contact":field(v,"contact",100)?,"payer_id":field(v,"payer_id",15)?,"address":field(v,"address",500)?,"notes":field(v,"notes",2000)?});
    let payer_id = values["payer_id"].as_str().unwrap();
    if !payer_id.is_empty()
        && (values["kind"] != "payer"
            || payer_id.len() < 2
            || !payer_id
                .bytes()
                .all(|x| x.is_ascii_alphanumeric() || x == b'-'))
    {
        return Err(bad(
            "Only payers can have an electronic ID. Use 2–15 letters, digits or hyphens.",
        ));
    }
    for key in ["phone", "fax"] {
        let number = field(v, key, 40)?;
        if !number.is_empty()
            && (!(5..=24).contains(&number.bytes().filter(u8::is_ascii_digit).count())
                || !number
                    .bytes()
                    .all(|ch| ch.is_ascii_digit() || b"+ -().#Xx".contains(&ch)))
        {
            return Err(bad(
                "Check the phone and fax numbers, including any extension.",
            ));
        }
        values[key] = json!(number);
    }
    let email = field(v, "email", 254)?;
    if !email.is_empty()
        && (email.chars().any(char::is_whitespace)
            || !email.split_once('@').is_some_and(|(a, b)| {
                !a.is_empty()
                    && !b.contains('@')
                    && b.contains('.')
                    && !b.starts_with('.')
                    && !b.ends_with('.')
            }))
    {
        return Err(bad("Check the contact email address."));
    }
    values["email"] = json!(email);
    Ok(values)
}

fn plan_values(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "plan_name",
            "carrier",
            "annual_max_cents",
            "deductible_cents",
            "coverage_percent",
            "is_medical",
        ],
    )?;
    let mut p = v.clone();
    p["plan_name"] = json!(required(v, "plan_name", 140)?);
    p["carrier"] = json!(required(v, "carrier", 140)?);
    defaults("insurance_plans", &mut p);
    Ok(p)
}

fn group_values(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "payer_ref",
            "employer_ref",
            "number",
            "name",
            "class",
            "network",
            "notes",
        ],
    )?;
    choice(
        v,
        "class",
        &[
            "unspecified",
            "ppo",
            "hmo",
            "epo",
            "indemnity",
            "public",
            "other",
        ],
    )?;
    let employer = if v["employer_ref"].is_null() {
        None
    } else {
        Some(integer(v, "employer_ref")?)
    };
    Ok(
        json!({"payer_ref":integer(v,"payer_ref")?,"employer_ref":employer,"number":field(v,"number",60)?,"name":field(v,"name",140)?,"class":text(v,"class")?,"network":field(v,"network",100)?,"notes":field(v,"notes",2000)?}),
    )
}
fn key_for(kind: &str) -> &'static str {
    if kind == "payer" {
        "payer_ref"
    } else {
        "employer_ref"
    }
}

fn latest_group(c: &Connection, plan: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, GROUP)?.into_iter().find(|g| g["plan_id"] == plan))
}

fn active_org(c: &Connection, id: i64, kind: &str) -> ApiResult<Value> {
    let o = record(c, ORG, id)?;
    if o["status"] != "active" || o["values"]["kind"] != kind {
        return Err(conflict(
            "Choose a current organization of the correct type.",
        ));
    }
    Ok(o)
}
fn digest(v: &Value) -> String {
    sha256_hex(&v.to_string())
}

async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    auth::permissions::guard(&c, ACTION, None, &v)?;
    Ok(Json(review::prepare(&c, &v)?))
}
async fn save_review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(
        &v,
        &[
            "change",
            "expected",
            "accept_warnings",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, ACTION, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, ACTION, &v)?;
    if let Some(saved) = prior {
        return Ok((StatusCode::OK, Json(saved)));
    }
    let delta = &v["change"];
    let report = review::prepare(&tx, delta)?;
    if report["stamp"] != v["expected"] {
        return Err(conflict(
            "Plan, organization or subscriber details changed. Review this change again.",
        ));
    }
    if report["warnings"].as_array().is_some_and(|a| !a.is_empty()) && v["accept_warnings"] != true
    {
        return Err(bad("Acknowledge the directory warnings before saving."));
    }
    let operation = text(delta, "operation")?;
    let reason = required(delta, "reason", 500)?;
    let mut plan_ids = Vec::new();
    let (kind, entity) = match operation {
        "organization" => {
            let org = write(
                &tx,
                ORG,
                delta["id"].as_i64(),
                None,
                &report["after"],
                &reason,
            )?;
            (ORG, org)
        }
        "group" => {
            let plan = match delta["plan_id"].as_i64() {
                Some(id) => id,
                None => integer(
                    &insert(&tx, "insurance_plans", report["definition"].clone())?,
                    "id",
                )?,
            };
            plan_ids.push(plan);
            let group = write(
                &tx,
                GROUP,
                report["before"]["id"].as_i64(),
                Some(plan),
                &report["after"],
                &reason,
            )?;
            (GROUP, group)
        }
        "combine" => {
            let source = integer(delta, "id")?;
            let dest = integer(delta, "keep_id")?;
            let key = key_for(text(&report["before"]["values"], "kind")?);
            for group in list(&tx, GROUP)?
                .iter()
                .filter(|g| g["values"][key] == source)
            {
                let mut next = json!({"values":group["values"],"status":group["status"]});
                next["values"][key] = json!(dest);
                write(
                    &tx,
                    GROUP,
                    Some(integer(group, "id")?),
                    None,
                    &next,
                    &reason,
                )?;
                plan_ids.push(integer(group, "plan_id")?);
            }
            let org = write(&tx, ORG, Some(source), None, &report["after"], &reason)?;
            (ORG, org)
        }
        _ => return Err(bad("Unknown directory change.")),
    };
    let event = create(
        &tx,
        ACTION,
        json!({"operation":operation,"entity":kind,"entity_id":entity["id"],"entity_revision":entity["revision"],"plan_ids":plan_ids,"reason":reason,"enrollments":report["enrollments"],"claims":report["claims"],"warnings":report["warnings"],"stamp":report["stamp"],"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
fn write(
    c: &Connection,
    kind: &str,
    id: Option<i64>,
    plan: Option<i64>,
    next: &Value,
    reason: &str,
) -> ApiResult<Value> {
    let mut event = json!({"status":next["status"],"values":next["values"],"combined_into":next["combined_into"],"reason":reason});
    if let Some(id) = id {
        let mut item = record(c, kind, id)?;
        item["values"] = next["values"].clone();
        item["combined_into"] = next["combined_into"].clone();
        transition(c, kind, &mut item, event)?;
        Ok(item)
    } else {
        let mut item = next.clone();
        if let Some(id) = plan {
            item["plan_id"] = json!(id);
        }
        event["recorded_by"] = json!(auth::actor_snapshot());
        event["recorded_at"] = json!(Utc::now().to_rfc3339());
        item["events"] = json!([event]);
        create(c, kind, item)
    }
}
