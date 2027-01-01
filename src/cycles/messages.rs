//! One opted-in practice message on a family statement, chosen by explicit
//! priority. A saved rule edition and reviewed text travel with the copy.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/cycles/messages", post(publish))
        .route(
            "/statement-messages.js",
            asset(
                "text/javascript",
                include_str!("../../static/statement-messages.js"),
            ),
        )
        .route(
            "/statement-messages.css",
            asset(
                "text/css",
                include_str!("../../static/statement-messages.css"),
            ),
        )
}
fn current(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut result = BTreeMap::new();
    for row in list(c, MESSAGE)? {
        result.insert(row["root_id"].as_i64().unwrap_or(integer(&row, "id")?), row);
    }
    Ok(result)
}
pub(super) fn active(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut rules = current(c)?
        .into_values()
        .filter(|r| r["enabled"] == true)
        .collect::<Vec<_>>();
    rules.sort_by_key(|r| r["rule"]["priority"].as_i64());
    Ok(rules)
}
fn rule(c: &Connection, source: &Value) -> ApiResult<Value> {
    object(
        source,
        &[
            "name",
            "priority",
            "age",
            "billing_type",
            "site_id",
            "claims",
            "plans",
            "missed",
            "last_payment",
            "minimum_cents",
            "body",
            "emphasis",
        ],
    )?;
    let name = text(source, "name")?;
    let kind = workflow::optional(source, "billing_type")?;
    let body = text(source, "body")?;
    if name.chars().count() > 64
        || kind.chars().count() > 50
        || name.chars().chain(kind.chars()).any(char::is_control)
    {
        return Err(bad("Use a short rule name and a single billing type."));
    }
    if body.chars().count() > 450
        || body
            .chars()
            .any(|v| v.is_control() && v != '\n' && v != '\r')
        || body
            .replace("{amount}", "")
            .replace("{due_date}", "")
            .contains(['{', '}'])
    {
        return Err(bad(
            "Use up to 450 characters. The supported fields are {amount} and {due_date}.",
        ));
    }
    if !source["site_id"].is_null() {
        reference(c, source, "site_id", "office_sites")?;
    }
    choice(source, "age", &["any", "current", "31", "61", "91"])?;
    choice(source, "claims", &["any", "open", "none"])?;
    choice(source, "plans", &["any", "active", "none"])?;
    choice(
        source,
        "last_payment",
        &["any", "never", "30", "60", "90", "120", "180", "365"],
    )?;
    choice(source, "emphasis", &["standard", "strong"])?;
    let missed = integer(source, "missed")?;
    let priority = integer(source, "priority")?;
    let amount = integer(source, "minimum_cents")?;
    if !(0..=120).contains(&missed)
        || missed > 0 && source["plans"] != "active"
        || !(1..=999).contains(&priority)
        || !(0..=100_000_000).contains(&amount)
    {
        return Err(bad(
            "Use priority 1 to 999, a valid minimum and up to 120 overdue installments on active plans.",
        ));
    }
    let mut value = source.clone();
    value["name"] = json!(name);
    value["billing_type"] = json!(kind);
    value["body"] = json!(body);
    Ok(value)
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
            "root_id",
            "last_id",
            "enabled",
            "rule",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, MESSAGE, &v)?;
    if let Some(old) = replay {
        return Ok(Json(old));
    }
    let enabled = v["enabled"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to publish this message."))?;
    let rules = current(&tx)?;
    let root = v["root_id"].as_i64();
    if root.is_none() && !v["root_id"].is_null() {
        return Err(bad("Choose an existing rule."));
    }
    let prev = root.and_then(|id| rules.get(&id));
    if root.is_some() != prev.is_some()
        || &v["last_id"] != prev.map(|r| &r["id"]).unwrap_or(&Value::Null)
    {
        return Err(conflict(
            "This rule changed. Refresh and check the latest edition.",
        ));
    }
    let revision = if enabled {
        let next = rule(&tx, &v["rule"])?;
        if rules.iter().any(|(k, r)| {
            Some(*k) != root && r["enabled"] == true && r["rule"]["priority"] == next["priority"]
        }) {
            return Err(conflict(
                "This priority is in use. Pick a different number.",
            ));
        }
        next
    } else {
        let prior = prev
            .filter(|p| p["enabled"] == true && v["rule"].is_null())
            .ok_or_else(|| bad("Choose a published message to retire."))?;
        prior["rule"].clone()
    };
    let row = create(
        &tx,
        MESSAGE,
        json!({"root_id":root,"previous_id":v["last_id"],"enabled":enabled,"rule":revision,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
struct Criteria<'a> {
    r: &'a Value,
    amount: i64,
    age: &'static str,
    open: bool,
    plan: bool,
    missed: i64,
    since: Option<i64>,
}
impl Criteria<'_> {
    fn accepts(&self, s: &Value) -> bool {
        let kind = s["billing_type"].as_str().unwrap_or("");
        let matches = |k: &str, key: &str| s[k] == "any" || s[k] == key;
        matches("age", self.age)
            && matches("claims", if self.open { "open" } else { "none" })
            && matches("plans", if self.plan { "active" } else { "none" })
            && self.missed >= s["missed"].as_i64().unwrap_or(0)
            && self.amount >= s["minimum_cents"].as_i64().unwrap_or(0)
            && (kind.is_empty()
                || self.r["settings"]["billing_type"]
                    .as_str()
                    .is_some_and(|t| kind.eq_ignore_ascii_case(t)))
            && (s["site_id"].is_null() || self.r["site_id"] == s["site_id"])
            && match s["last_payment"].as_str() {
                Some("any") => true,
                Some("never") => self.since.is_none(),
                Some(d) => d
                    .parse::<i64>()
                    .is_ok_and(|days| self.since.is_none_or(|n| n >= days)),
                None => false,
            }
    }
}
pub(super) fn choose(book: &Book, head: i64, r: &Value) -> ApiResult<Value> {
    if book.messages.is_empty()
        || r["settings"]["include_notice"] != true
        || !matches!(r["status"].as_str(), Some("ready" | "later"))
    {
        return Ok(Value::Null);
    }
    let amount = integer(r, "request_cents")?;
    if amount <= 0 {
        return Ok(Value::Null);
    }
    let members: Vec<_> = r["members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["net_due_cents"].as_i64().is_some_and(|n| n > 0))
        .collect();
    let mut paid = None;
    for id in &book.members[&head] {
        let when = receivables::receipts(&book.accounts[id])?
            .into_iter()
            .filter(|(day, _, _)| *day <= book.day)
            .map(|(d, _, _)| d)
            .max();
        paid = paid.max(when);
    }
    let age = match r["aging"]
        .as_array()
        .and_then(|b| b.iter().rposition(|c| c.as_i64().is_some_and(|v| v > 0)))
    {
        Some(3) => "91",
        Some(2) => "61",
        Some(1) => "31",
        _ => "current",
    };
    let ctx = Criteria {
        r,
        amount,
        age,
        open: members.iter().any(|m| m["open_claim"] == true),
        plan: members.iter().any(|m| m["payment_plan"] == true),
        missed: members
            .iter()
            .filter_map(|m| {
                m["patient_id"]
                    .as_i64()
                    .and_then(|id| book.missed.get(&id).copied())
            })
            .sum(),
        since: paid.map(|day| (book.day - day).num_days()),
    };
    let Some(rule) = book.messages.iter().find(|m| ctx.accepts(&m["rule"])) else {
        return Ok(Value::Null);
    };
    let setting = &rule["rule"];
    let body = text(setting, "body")?
        .replace(
            "{amount}",
            &format!("{}{}.{:02}", '$', amount / 100, amount % 100),
        )
        .replace("{due_date}", text(r, "due_date")?);
    Ok(
        json!({"rule_id":rule["id"],"name":setting["name"],"priority":setting["priority"],"body":body,"emphasis":setting["emphasis"]}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn statement_messages_require_all_selected_conditions_and_the_exact_age_bucket() {
        let r = json!({"site_id":5,"settings":{"billing_type":"Family"}});
        let c = Criteria {
            r: &r,
            amount: 5500,
            age: "61",
            open: true,
            plan: true,
            missed: 2,
            since: Some(60),
        };
        let v = json!({"age":"61","claims":"open","plans":"active","missed":2,"minimum_cents":5500,"billing_type":"family","site_id":5,"last_payment":"60"});
        assert!(c.accepts(&v));
        for (k, bad) in [
            ("age", json!("31")),
            ("claims", json!("none")),
            ("plans", json!("none")),
            ("missed", json!(3)),
            ("minimum_cents", json!(5501)),
            ("billing_type", json!("Family Plan")),
            ("site_id", json!(6)),
            ("last_payment", json!("90")),
            ("last_payment", json!("never")),
        ] {
            let mut x = v.clone();
            x[k] = bad;
            assert!(!c.accepts(&x), "{k}");
        }
    }
}
