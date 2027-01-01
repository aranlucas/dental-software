//! An ordered set of office rules selects a first review. Always retain the
//! selected version, owner and deadline on the inquiry for later reporting.
use super::*;
use chrono::{Datelike, Duration, Weekday};
use std::collections::{BTreeMap, BTreeSet};
pub(crate) const POLICY: &str = "inquiry_routing_versions";

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/inquiry-routing.js",
            asset(
                "text/javascript",
                include_str!("../../static/inquiry-routing.js"),
            ),
        )
        .route("/api/prospects/policy", post(publish))
        .route("/api/prospects/simulate", post(simulate))
}
fn staff(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut result = BTreeMap::new();
    for p in team::directory(c)? {
        if !matches!(p["role"].as_str(), Some("receptionist" | "admin")) {
            continue;
        }
        let id = integer(&p, "id")?;
        if auth::permissions::inquiry_owner(c, id, text(&p, "role")?)? {
            result.insert(id, p);
        }
    }
    Ok(result)
}
fn selector(c: &Connection, input: &Value) -> ApiResult<Value> {
    let channel = optional(input, "channel")?;
    if !matches!(
        channel,
        "" | "kiosk" | "phone" | "walk_in" | "referral" | "website" | "email" | "social" | "other"
    ) {
        return Err(bad("Choose a channel or all channels."));
    }
    let site = if !input["site_id"].is_null() {
        let s = record(c, "office_sites", integer(input, "site_id")?)?;
        if s["active"] != true {
            return Err(bad("Choose an active office."));
        }
        json!({"name":s["name"],"id":s["id"]})
    } else {
        Value::Null
    };
    let source = if !input["source_version_id"].is_null() {
        let s = sources::active(c, integer(input, "source_version_id")?)?;
        json!({"name":s["name"],"id":sources::root(&s),"version_id":s["id"]})
    } else {
        Value::Null
    };
    Ok(json!({"channel":channel,"site":site,"source":source}))
}
fn matches(rule: &Value, channel: &Value, details: &Value) -> bool {
    (rule["channel"] == "" || &rule["channel"] == channel)
        && (rule["site"].is_null() || rule["site"]["id"] == details["site"]["id"])
        && (rule["source"].is_null() || rule["source"]["id"] == details["source"]["id"])
}
fn validate(c: &Connection, rows: &Value) -> ApiResult<Vec<Value>> {
    let active = staff(c)?;
    let input = rows
        .as_array()
        .filter(|r| r.len() <= 30)
        .ok_or_else(|| bad("Keep up to 30 rules."))?;
    let mut rules = Vec::new();
    let mut names = BTreeSet::new();
    for row in input {
        object(
            row,
            &[
                "name",
                "site_id",
                "source_version_id",
                "channel",
                "staff_ids",
                "days",
                "weekdays",
                "target_minutes",
            ],
        )?;
        let name = compact(row, "name", true, 80)?;
        if !names.insert(name.to_lowercase()) {
            return Err(bad("Use a unique name for every rule."));
        }
        let filter = selector(c, row)?;
        if rules
            .iter()
            .any(|prior| matches(prior, &filter["channel"], &filter))
        {
            return Err(bad(
                "An earlier rule covers every inquiry this rule can match. Move more specific rules above broader ones.",
            ));
        }
        let mut pool = Vec::new();
        let staff = row["staff_ids"]
            .as_array()
            .filter(|r| (1..=12).contains(&r.len()))
            .ok_or_else(|| bad("Choose 1–12 owners per rule."))?;
        let mut seen = BTreeSet::new();
        for key in staff {
            let person = key
                .as_i64()
                .and_then(|id| active.get(&id))
                .ok_or_else(|| bad("Choose only active front desk staff with outreach access."))?;
            if !seen.insert(key.as_i64()) {
                return Err(bad("Choose an owner only once per rule."));
            }
            pool.push(person);
        }
        let days = integer(row, "days")?;
        let target = integer(row, "target_minutes")?;
        if !(0..=30).contains(&days)
            || !(1..=43200).contains(&target)
            || !row["weekdays"].is_boolean()
        {
            return Err(bad(
                "Use 0–30 days for follow-up and 1–43,200 minutes for the response target.",
            ));
        }
        rules.push(json!({"name":name,"channel":filter["channel"],"site":filter["site"],"source":filter["source"],"staff":pool,
           "days":days,"weekdays":row["weekdays"],"target_minutes":target}));
    }
    Ok(rules)
}
fn deadline(start: NaiveDate, days: i64, weekdays: bool) -> NaiveDate {
    let mut date = start;
    let mut left = days;
    while left > 0 || weekdays && matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        date += Duration::days(1);
        if left > 0 && (!weekdays || !matches!(date.weekday(), Weekday::Sat | Weekday::Sun)) {
            left -= 1;
        }
    }
    date
}
pub(super) fn propose(
    c: &Connection,
    channel: &Value,
    details: &Value,
    start: NaiveDate,
    held: bool,
) -> ApiResult<Value> {
    let mut result = json!({"assignee":null,"next_on":start,"reason":"unmatched","policy_id":null});
    let Some(policy) = list(c, POLICY)?.pop() else {
        return Ok(result);
    };
    result["policy_id"] = policy["id"].clone();
    let Some(rule) = policy["rules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| matches(r, channel, details))
    else {
        return Ok(result);
    };
    let active = staff(c)?;
    let mut loads = BTreeMap::<i64, usize>::new();
    for open in list(c, INQUIRY)? {
        if !matches!(open["status"].as_str(), Some("registered" | "closed"))
            && let Some(id) = open["assignee"]["id"].as_i64()
        {
            *loads.entry(id).or_default() += 1;
        }
    }
    let pool = rule["staff"].as_array().unwrap();
    let chosen = pool
        .iter()
        .filter_map(|p| {
            let id = p["id"].as_i64()?;
            let member = active.get(&id)?;
            Some((member, *loads.get(&id).unwrap_or(&0)))
        })
        .min_by_key(|(_, n)| *n);
    let due = if held {
        start
    } else {
        deadline(start, integer(rule, "days")?, rule["weekdays"] == true)
    };
    let (person, load, reason) = match chosen {
        Some((p, n)) => (p.clone(), json!(n), "matched"),
        None => (Value::Null, Value::Null, "unavailable"),
    };
    Ok(
        json!({"policy_id":policy["id"],"version":policy["version"],"rule":rule["name"],"reason":reason,
        "assignee":person,"previous_load":load,"target_minutes":rule["target_minutes"],"next_on":due}),
    )
}
pub(super) fn assign(
    c: &Connection,
    v: &Value,
    channel: &Value,
    info: &Value,
    held: bool,
    manual_date: Option<NaiveDate>,
) -> ApiResult<Value> {
    check(c, v)?;
    if v["route"] == true {
        return propose(c, channel, info, Local::now().date_naive(), held);
    }
    let due = match manual_date {
        Some(day) => day,
        None => due(v)?,
    };
    Ok(json!({"assignee":owner(c,v)?,"next_on":due,"reason":"manual"}))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["last_id", "rules", "reason", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, done) = signed_attempt(&tx, POLICY, &v)?;
    if let Some(saved) = done {
        return Ok(Json(saved));
    }
    let last = list(&tx, POLICY)?.pop().unwrap_or_default();
    if v["last_id"] != last["id"] {
        return Err(conflict(
            "Office routing changed. Reload the current rules before publishing.",
        ));
    }
    let rules = validate(&tx, &v["rules"])?;
    if last["rules"] == json!(rules) || (last.is_null() && rules.is_empty()) {
        return Err(bad("Change at least one rule before publishing."));
    }
    let next = create(
        &tx,
        POLICY,
        json!({"version":last["version"].as_i64().unwrap_or(0)+1,"previous_id":last["id"],"rules":rules,
        "reason":compact(&v,"reason",true,500)?,"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(next))
}
async fn simulate(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["channel", "site_id", "source_version_id", "held"])?;
    let c = lock(&db)?;
    let p = selector(&c, &v)?;
    if p["channel"] == "" || v["held"] == true && p["channel"] != "kiosk" {
        return Err(bad(
            "Choose an inquiry channel. Only a welcome pass can reserve a time.",
        ));
    }
    Ok(Json(propose(
        &c,
        &p["channel"],
        &p,
        Local::now().date_naive(),
        v["held"] == true,
    )?))
}
pub(crate) fn summary(c: &Connection) -> ApiResult<Value> {
    let latest = list(c, POLICY)?.pop().unwrap_or_default();
    if latest["rules"].as_array().is_none_or(|r| r.is_empty()) {
        return Ok(Value::Null);
    }
    Ok(json!({"id":latest["id"],"version":latest["version"]}))
}
pub(super) fn check(c: &Connection, v: &Value) -> ApiResult<()> {
    if v.get("route").is_some_and(|x| !x.is_boolean()) {
        return Err(bad("Choose office routing or a manual owner."));
    }
    if v["route"] == true {
        if !v["assignee_id"].is_null() || !v["next_on"].is_null() {
            return Err(bad(
                "Remove the manual owner and date when using office routing.",
            ));
        }
        let current = summary(c)?;
        if current.is_null() || v["policy_id"] != current["id"] {
            return Err(conflict(
                "Reception rules changed. Refresh before requesting office routing.",
            ));
        }
    } else if !v["policy_id"].is_null() {
        return Err(bad("Use a policy only with office routing."));
    }
    Ok(())
}

#[test]
fn routing_business_days_exclude_weekends_and_roll_a_saturday_deadline_to_monday() {
    let friday = NaiveDate::from_ymd_opt(2027, 1, 1).unwrap();
    for (offset, days, biz, expected) in [
        (0, 0, true, 1),
        (0, 1, true, 4),
        (0, 2, false, 3),
        (1, 0, true, 4),
        (2, 1, true, 4),
        (3, 5, true, 11),
    ] {
        assert_eq!(
            deadline(friday + chrono::Duration::days(offset), days, biz),
            NaiveDate::from_ymd_opt(2027, 1, expected).unwrap()
        );
    }
}
