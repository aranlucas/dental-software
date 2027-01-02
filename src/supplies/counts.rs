//! Physical inventory by shelf. Count entry never writes to a lot. Starting
//! freezes a set of lot IDs and revisions. Only a reviewed, still-current
//! count may post adjustments, all in the same transaction.
use super::*;
use std::collections::BTreeMap;
use workflow::{create, signed_attempt, transition};

pub(super) const COUNT: &str = "supply_counts";
pub(super) const STEP: &str = "supply_count_steps";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/stock-counts.js",
            asset(
                "text/javascript",
                include_str!("../../static/stock-counts.js"),
            ),
        )
        .route(
            "/stock-counts.css",
            asset("text/css", include_str!("../../static/stock-counts.css")),
        )
        .route("/api/supplies/counts", post(plan))
        .route("/api/supplies/counts/step", post(step))
        .route("/api/supplies/counts/owners", post(owners))
}

fn open(v: &Value) -> bool {
    matches!(
        v["status"].as_str(),
        Some("planned" | "counting" | "review")
    )
}
pub(super) fn check_location(c: &Connection, label: &str) -> ApiResult<()> {
    if list(c, COUNT)?
        .iter()
        .any(|r| open(r) && matches_key(r, "location", label))
    {
        return Err(conflict(
            "Finish or cancel this shelf’s open physical count first.",
        ));
    }
    Ok(())
}
fn eligible(c: &Connection) -> ApiResult<Vec<Value>> {
    let mut result = vec![];
    for s in team::directory(c)? {
        if auth::permissions::inventory_owner(c, integer(&s, "id")?, text(&s, "role")?)? {
            result.push(s);
        }
    }
    Ok(result)
}
async fn owners(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &[])?;
    let c = lock(&db)?;
    Ok(Json(json!(eligible(&c)?)))
}
fn assignment(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["owner_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "owner_id")?;
    eligible(c)?
        .into_iter()
        .find(|s| s["id"] == id)
        .ok_or_else(|| conflict("Choose an active staff member with supply access."))
}
fn check_owner(row: &Value, action: &str) -> ApiResult<()> {
    let actor = auth::current_actor().ok_or_else(|| bad("Sign in again."))?;
    if actor.role == "admin"
        || actor.role == "clinician"
            && matches!(action, "start" | "progress" | "submit")
            && (row["owner"].is_null() || row["owner"]["id"] == actor.id)
    {
        return Ok(());
    }
    Err(ApiError(StatusCode::FORBIDDEN,"Only the assigned counter can enter quantities. An administrator reviews and posts counts.".into()))
}
struct Sheet {
    lines: Vec<Value>,
    stamp: String,
}
fn snapshot(c: &Connection, v: &Value) -> ApiResult<Sheet> {
    let place = short(v, "location")?;
    let category = optional(v, "category")?;
    let bin = sites::location(c, place)?;
    if bin.as_ref().map(|b| &b["id"]).unwrap_or(&Value::Null) != &v["assignment_id"] {
        return Err(conflict("A storage assignment changed. Review the shelf."));
    }
    let items = list(c, "supply_items")?
        .into_iter()
        .filter(|r| {
            r["active"] == true && (category.is_empty() || matches_key(r, "category", category))
        })
        .map(|i| Ok((integer(&i, "id")?, i)))
        .collect::<ApiResult<BTreeMap<_, _>>>()?;
    let mut flags = BTreeMap::new();
    for h in list(c, "supply_holds")? {
        flags.insert((integer(&h, "item_id")?, sites::key(text(&h, "batch")?)), h);
    }
    let mut lines = vec![];
    let mut versions = vec![];
    for l in list(c, "supply_lots")? {
        if !matches_key(&l, "location", place) || integer(&l, "quantity")? <= 0 {
            continue;
        }
        let id = integer(&l, "item_id")?;
        let Some(i) = items.get(&id) else { continue };
        let hold = flags.get(&(id, sites::key(text(&l, "batch")?)));
        versions.push(json!([
            l["id"],
            l["quantity"],
            l["revision"],
            i["revision"],
            hold.map(|h| &h["id"])
        ]));
        lines.push(json!({"lot_id":l["id"],"item_id":id,"sku":i["sku"],"barcode":i["barcode"],"name":i["name"],"unit":l["unit"],
          "batch":l["batch"],"expiry":l["expiry"],"held":hold.is_some_and(|h|h["held"]==true),"receipt_id":l["receipt_id"],
          "category":i["category"],"revision":l["revision"],"expected":l["quantity"],"unit_cents":l["unit_cents"]}));
    }
    if lines.len() > 250 {
        return Err(bad("Choose a category with up to 250 lots at this shelf."));
    }
    Ok(Sheet {
        lines,
        stamp: sha256_hex(&Value::Array(versions).to_string()),
    })
}
fn new_sheet(c: &Connection, r: &mut Value) -> ApiResult<()> {
    let mut sheet = snapshot(c, r)?;
    if sheet.lines.is_empty() {
        return Err(conflict(
            "There are no open lots at this shelf for the selected category.",
        ));
    }
    for row in &mut sheet.lines {
        for k in ["expected", "unit_cents", "revision"] {
            row.as_object_mut().unwrap().remove(k);
        }
    }
    r["lines"] = json!(sheet.lines);
    r["stamp"] = json!(sheet.stamp);
    r["round"] = json!(integer(r, "round")? + 1);
    r["observations"] = json!([]);
    r["submission_id"] = Value::Null;
    Ok(())
}
fn fresh(c: &Connection, r: &Value) -> ApiResult<Vec<Value>> {
    let sheet = snapshot(c, r)?;
    if r["stamp"] != sheet.stamp {
        return Err(conflict(
            "Stock changed during the count. Ask an administrator to start a new count round.",
        ));
    }
    Ok(sheet.lines)
}
async fn plan(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "request_id",
            "confirm",
            "location",
            "assignment_id",
            "category",
            "owner_id",
            "due",
            "interval_days",
            "instructions",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, COUNT, &v)?;
    if let Some(r) = replay {
        return Ok((StatusCode::OK, Json(r)));
    }
    let label = short(&v, "location")?;
    check_location(&tx, label)?;
    let sheet = snapshot(&tx, &v)?;
    if sheet.lines.is_empty() {
        return Err(bad("Choose a shelf and category with stock to count."));
    }
    let interval = integer(&v, "interval_days")?;
    let due = canonical_day(text(&v, "due")?)?;
    if !(0..=365).contains(&interval)
        || !(0..=365).contains(&(due - Local::now().date_naive()).num_days())
    {
        return Err(bad(
            "Use an interval and due date within the next 365 days. Choose zero for a one-time count.",
        ));
    }
    let bin = sites::location(&tx, label)?.unwrap_or(Value::Null);
    let owner = assignment(&tx, &v)?;
    let out = create(
        &tx,
        COUNT,
        json!({"request_id":v["request_id"],"fingerprint":fp,"location":label,"assignment_id":v["assignment_id"],"site_id":bin["site_id"],
        "office":bin["site_name"],"category":optional(&v,"category")?,"owner":owner,"instructions":text(&v,"instructions")?,
        "due":due,"interval_days":interval,"round":0,"status":"planned","events":[],"lines":[],"observations":[]}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
fn accepted(v: &Value, expected: &[Value], submit: bool) -> ApiResult<Vec<Value>> {
    let lines = v["observations"]
        .as_array()
        .filter(|l| !l.is_empty() && l.len() <= expected.len())
        .ok_or_else(|| bad("Enter at least one physical count. Enter zero for a missing lot."))?;
    let mut numbers = BTreeMap::new();
    for line in lines {
        object(line, &["lot_id", "quantity"])?;
        let id = integer(line, "lot_id")?;
        let amount = count(line, "quantity", true)?;
        if !expected.iter().any(|l| l["lot_id"] == id) || numbers.insert(id, amount).is_some() {
            return Err(bad("Enter each lot from this count sheet at most once."));
        }
    }
    if submit && numbers.len() != expected.len() {
        return Err(bad(
            "Count every lot before submitting. Use zero for missing stock.",
        ));
    }
    Ok(numbers
        .into_iter()
        .map(|(id, n)| json!({"lot_id":id,"quantity":n}))
        .collect())
}
fn compare(expected: Vec<Value>, r: &Value) -> ApiResult<Value> {
    let observed = r["observations"]
        .as_array()
        .ok_or_else(|| bad("No counts were recorded."))?;
    let mut lines = vec![];
    let mut changed = 0;
    let mut total = 0i64;
    let mut added = 0;
    let mut removed = 0;
    for mut l in expected {
        let v = observed
            .iter()
            .find(|x| x["lot_id"] == l["lot_id"])
            .ok_or_else(|| bad("A count is missing from the sheet."))?;
        let n = integer(v, "quantity")?;
        let difference = n - integer(&l, "expected")?;
        if difference != 0 {
            changed += 1;
        }
        let value = difference
            .checked_mul(integer(&l, "unit_cents")?)
            .ok_or_else(|| bad("Stock value is too large."))?;
        total = total
            .checked_add(value)
            .filter(|n| n.unsigned_abs() <= 9_007_199_254_740_991)
            .ok_or_else(|| bad("Stock value is too large."))?;
        added += difference.max(0);
        removed += (-difference).max(0);
        l["counted"] = json!(n);
        l["difference"] = json!(difference);
        l["variance_cents"] = json!(value);
        lines.push(l);
    }
    Ok(json!({"lines":lines,"changed":changed,"added":added,"removed":removed,"net_cents":total}))
}
fn next_count(c: &Connection, r: &Value) -> ApiResult<Value> {
    let interval = integer(r, "interval_days")?;
    if interval == 0 {
        return Ok(Value::Null);
    }
    let owner = eligible(c)?
        .into_iter()
        .find(|s| s["id"] == r["owner"]["id"]);
    let due = Local::now().date_naive() + chrono::Duration::days(interval);
    let next = create(
        c,
        COUNT,
        json!({"previous_id":r["id"],"location":r["location"],"assignment_id":r["assignment_id"],"site_id":r["site_id"],"office":r["office"],
         "category":r["category"],"owner":owner,"instructions":r["instructions"],"due":due,"interval_days":interval,"round":0,"status":"planned","events":[],"lines":[],"observations":[]}),
    )?;
    Ok(next["id"].clone())
}
fn approve(c: &Connection, r: &mut Value, v: &Value, step: &mut Value) -> ApiResult<()> {
    let rows = fresh(c, r)?;
    let submission = record(c, STEP, integer(r, "submission_id")?)?;
    let verified = compare(rows, r)?;
    if submission["count_id"] != r["id"]
        || submission["comparison"] != verified
        || submission["id"] != v["submission_id"]
    {
        return Err(conflict(
            "The submitted counts changed. Review the differences again.",
        ));
    }
    let mut posted = vec![];
    for l in verified["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|x| x["difference"] != 0)
    {
        let posting = stock::move_stock(
            c,
            json!({"kind":"count","lot_id":l["lot_id"],"revision":l["revision"],"quantity":l["counted"],
           "note":format!("Physical count #{} · {}",r["id"],short_reason(v)?),"count_id":r["id"]}),
        )?;
        posted.push(posting["id"].clone());
    }
    r["next_id"] = next_count(c, r)?;
    r["posted_on"] = json!(Local::now().date_naive());
    r["changes"] = json!(posted.len());
    step["movement_ids"] = json!(posted);
    step["submission_id"] = r["submission_id"].clone();
    step["next_id"] = r["next_id"].clone();
    Ok(())
}
fn short_reason(v: &Value) -> ApiResult<&str> {
    let s = text(v, "reason")?;
    if s.len() > 2000 {
        return Err(bad("Use a shorter note for the count."));
    }
    Ok(s)
}
async fn step(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    let action = text(&v, "action")?;
    let mut allowed = vec![
        "request_id",
        "confirm",
        "id",
        "revision",
        "action",
        "reason",
    ];
    match action {
        "progress" | "submit" => allowed.push("observations"),
        "approve" => allowed.push("submission_id"),
        "assign" => allowed.push("owner_id"),
        "start" | "cancel" | "recount" => {}
        _ => return Err(bad("Select a physical count action.")),
    };
    object(&v, &allowed)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut r = record(&tx, COUNT, integer(&v, "id")?)?;
    check_owner(&r, action)?;
    let (fp, replay) = signed_attempt(&tx, STEP, &v)?;
    if let Some(replay) = replay {
        return Ok((StatusCode::OK, Json(replay)));
    }
    check_revision(&r, &v)?;
    if !open(&r) {
        return Err(conflict("This physical count is closed."));
    }
    let note = if matches!(action, "start" | "progress") {
        optional(&v, "reason")?
    } else {
        short_reason(&v)?
    };
    let mut data = json!({"request_id":v["request_id"],"fingerprint":fp,"count_id":r["id"],"action":action,"reason":note});
    let before = text(&r, "status")?.to_string();
    let status = match (action, before.as_str()) {
        ("start", "planned") | ("recount", "counting" | "review") => {
            if action == "start" && r["owner"].is_null() {
                r["owner"] = json!(auth::actor_snapshot());
            }
            new_sheet(&tx, &mut r)?;
            "counting"
        }
        ("assign", "planned" | "counting") => {
            let next = assignment(&tx, &v)?;
            if r["owner"]["id"] == next["id"] {
                return Err(bad("Choose a different staff member."));
            }
            data["prior"] = r["owner"].clone();
            data["owner"] = next.clone();
            r["owner"] = next;
            before.as_str()
        }
        ("progress" | "submit", "counting") => {
            let expected = fresh(&tx, &r)?;
            let values = accepted(&v, &expected, action == "submit")?;
            if r["owner"].is_null() {
                r["owner"] = json!(auth::actor_snapshot());
            }
            r["observations"] = json!(values);
            data["observations"] = r["observations"].clone();
            if action == "submit" {
                data["comparison"] = compare(expected, &r)?;
                "review"
            } else {
                "counting"
            }
        }
        ("approve", "review") => {
            approve(&tx, &mut r, &v, &mut data)?;
            "posted"
        }
        ("cancel", _) => "cancelled",
        _ => return Err(conflict("Review the current stage of this physical count.")),
    };
    data["status"] = json!(status);
    data["round"] = r["round"].clone();
    let out = create(&tx, STEP, data)?;
    if action == "submit" {
        r["submission_id"] = out["id"].clone();
    }
    transition(
        &tx,
        COUNT,
        &mut r,
        json!({"status":status,"action":action,"step_id":out["id"],"note":note}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
