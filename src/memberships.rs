//! Versioned, practice-owned in-house discount terms for fictional self-pay care.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, signed_attempt};
pub(super) mod agreements;
pub(super) mod benefits;
mod ending;
pub(super) mod estimates;
mod register;
mod savings;
pub(super) const PREF: &str = "membership_preferences";
pub(super) const ENDING: &str = "membership_endings";
pub(super) const SIGNUP: &str = "membership_signups";
pub(super) const TERM: &str = "membership_terms";
pub(super) const USE: &str = "membership_uses";
pub(super) const RETURN: &str = "membership_returns";
pub(super) const OFFER: &str = "membership_offers";
pub(super) const DECISION: &str = "membership_decisions";
pub(super) const PLAN: &str = "membership_plans";
pub(super) const RECORDS: &[&str] = &[
    PLAN, OFFER, DECISION, SIGNUP, TERM, USE, RETURN, ENDING, PREF,
];
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(agreements::routes())
        .merge(register::routes())
        .merge(benefits::routes())
        .merge(ending::routes())
        .merge(estimates::routes())
        .route(
            "/memberships.js",
            asset("text/javascript", include_str!("../static/memberships.js")),
        )
        .route(
            "/memberships.css",
            asset("text/css", include_str!("../static/memberships.css")),
        )
        .route("/api/memberships/publish", post(publish))
        .route("/api/memberships/simulate", post(savings::simulate))
}
fn code(raw: &str) -> ApiResult<String> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty()
        || s.len() > 24
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    {
        return Err(bad(
            "Use 1–24 letters, digits, dots or dashes for each code.",
        ));
    }
    Ok(s)
}
fn basis(v: &Value, k: &str) -> ApiResult<i64> {
    let n = integer(v, k)?;
    if !(0..=10000).contains(&n) {
        return Err(bad("Use a discount from 0% to 100%."));
    }
    Ok(n)
}
fn groups(v: &Value) -> ApiResult<Vec<Value>> {
    let input = v
        .as_array()
        .filter(|a| a.len() <= 50)
        .ok_or_else(|| bad("Set at most 50 service groups."))?;
    let mut names = BTreeSet::new();
    let mut assigned = BTreeSet::new();
    let mut result = vec![];
    for item in input {
        object(item, &["label", "codes", "discount_bps", "limit"])?;
        let label = text(item, "label")?;
        if label.len() > 100 || !names.insert(label.to_lowercase()) {
            return Err(bad("Give each group a distinct label of up to 100 bytes."));
        }
        let pct = basis(item, "discount_bps")?;
        let mut codes = vec![];
        for raw in item["codes"]
            .as_array()
            .filter(|a| !a.is_empty())
            .ok_or_else(|| bad("Add codes to each service group."))?
        {
            let value = code(
                raw.as_str()
                    .ok_or_else(|| bad("Check the procedure code."))?,
            )?;
            if !assigned.insert(value.clone()) || assigned.len() > 1000 {
                return Err(bad(
                    "Each code can occur once across all groups. Use at most 1,000 codes.",
                ));
            }
            codes.push(value);
        }
        codes.sort();
        let limit = integer(item, "limit")?;
        if !(0..=500).contains(&limit) || pct == 0 && limit > 0 {
            return Err(bad(
                "Use 0 for unlimited or enter 1–500 uses per term. Excluded codes cannot have a limit.",
            ));
        }
        result.push(json!({"label":label,"codes":codes,"discount_bps":pct,"limit":limit}));
    }
    Ok(result)
}
fn definition(c: &Connection, d: &Value) -> ApiResult<Value> {
    object(
        d,
        &[
            "code",
            "name",
            "months",
            "price_cents",
            "family_cents",
            "cap_cents",
            "default_bps",
            "groups",
            "fee_schedule_version_id",
            "terms",
            "site_ids",
        ],
    )?;
    let key = code(text(d, "code")?)?;
    let name = text(d, "name")?;
    let terms = text(d, "terms")?;
    let months = integer(d, "months")?;
    if name.len() > 140 || terms.len() > 5000 || !matches!(months, 1 | 3 | 6 | 12) {
        return Err(bad(
            "Use a short plan name, terms up to 5,000 bytes and a 1, 3, 6 or 12 month term.",
        ));
    }
    let price = cashier::positive(d, "price_cents")?;
    if !d["family_cents"].is_null() && cashier::positive(d, "family_cents")? > price {
        return Err(bad(
            "The additional member price cannot exceed the standard price.",
        ));
    }
    if !d["cap_cents"].is_null() {
        cashier::positive(d, "cap_cents")?;
    }
    let pct = basis(d, "default_bps")?;
    let rules = groups(&d["groups"])?;
    let mut sites = vec![];
    let mut ids = BTreeSet::new();
    for id in d["site_ids"]
        .as_array()
        .filter(|a| a.len() <= 200)
        .ok_or_else(|| bad("Choose up to 200 practice locations, or none for all."))?
    {
        let id = id
            .as_i64()
            .ok_or_else(|| bad("Invalid practice location."))?;
        let s = record(c, "office_sites", id)?;
        if !ids.insert(id) || s["active"] != true {
            return Err(bad("Select each active location once."));
        }
        sites.push(office::tag(&s, "membership"));
    }
    let schedule = if !d["fee_schedule_version_id"].is_null() {
        let s = record(
            c,
            "fee_schedule_versions",
            integer(d, "fee_schedule_version_id")?,
        )?;
        if s["purpose"].as_str().unwrap_or("allowed") != "allowed" {
            return Err(bad("Choose an allowed fee schedule for member prices."));
        }
        json!({"id":s["id"],"name":s["name"],"revision":s["revision"]})
    } else {
        Value::Null
    };
    if schedule.is_null() && pct == 0 && rules.iter().all(|r| r["discount_bps"] == 0) {
        return Err(bad("Include at least one benefit or member price."));
    }
    Ok(
        json!({"code":key,"name":name,"months":months,"terms":terms,"price_cents":price,"family_cents":d["family_cents"],"cap_cents":d["cap_cents"],"default_bps":pct,"groups":rules,"schedule":schedule,"fee_schedule_version_id":schedule["id"],"sites":sites}),
    )
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "prior_id",
            "definition",
            "action",
            "confirm",
            "request_id",
            "reason",
        ],
    )?;
    choice(&v, "action", &["publish", "archive"])?;
    let reason = text(&v, "reason")?;
    if reason.len() > 500 {
        return Err(bad("Keep the publication reason within 500 bytes."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, PLAN, &v)?;
    if let Some(p) = prior {
        return Ok(Json(p));
    }
    let history = list(&tx, PLAN)?;
    let prev = if v["prior_id"].is_null() {
        None
    } else {
        let id = integer(&v, "prior_id")?;
        Some(
            history
                .iter()
                .find(|p| p["id"] == id)
                .ok_or_else(|| bad("Unknown membership version."))?,
        )
    };
    let archived = v["action"] == "archive";
    let d = if archived {
        if !v["definition"].is_null() {
            return Err(bad("Archive the current terms without changes."));
        }
        prev.filter(|p| p["status"] == "published")
            .ok_or_else(|| conflict("Choose a published plan."))?["definition"]
            .clone()
    } else {
        definition(&tx, &v["definition"])?
    };
    let current = history
        .iter()
        .rev()
        .find(|x| x["definition"]["code"] == d["code"]);
    if current.map(|r| &r["id"]) != prev.map(|r| &r["id"]) {
        return Err(conflict(
            "The plan code or version changed. Review the current terms.",
        ));
    }
    if !archived && prev.is_some_and(|p| p["status"] == "published" && p["definition"] == d) {
        return Err(conflict("No change to the current plan."));
    }
    let edition = prev.and_then(|p| p["edition"].as_i64()).unwrap_or(0) + 1;
    let saved = create(
        &tx,
        PLAN,
        json!({"edition":edition,"prior_id":v["prior_id"],"definition":d,"status":if archived{"archived"}else{"published"},
    "reason":reason,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
