//! Room and supply storage have independent names. An administrator can
//! map a storage label to one office. The most recent setting applies to
//! stock on hand, but previous movements keep the site recorded at posting.
use super::*;
use std::collections::BTreeMap;
use workflow::{create, signed_attempt};
pub(crate) const BIN: &str = "supply_bin_assignments";
pub(crate) const TARGET: &str = "supply_site_targets";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/site-stock.js",
            asset(
                "text/javascript",
                include_str!("../../static/site-stock.js"),
            ),
        )
        .route(
            "/site-stock.css",
            asset("text/css", include_str!("../../static/site-stock.css")),
        )
        .route("/api/supplies/sites", post(overview))
        .route("/api/supplies/sites/assign", post(assign))
        .route("/api/supplies/sites/target", post(set_target))
}
pub(super) fn key(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}
pub(super) fn bins(c: &Connection) -> ApiResult<BTreeMap<String, Value>> {
    list(c, BIN)?
        .into_iter()
        .map(|b| Ok((key(text(&b, "location")?), b)))
        .collect()
}
pub(crate) fn can_close(c: &Connection, id: i64) -> ApiResult<()> {
    if bins(c)?.values().any(|p| p["site_id"] == id) {
        return Err(conflict(
            "Move or unassign this office’s stock locations before closing it.",
        ));
    }
    Ok(())
}
pub(super) fn location(c: &Connection, name: &str) -> ApiResult<Option<Value>> {
    Ok(bins(c)?
        .get(&key(name))
        .filter(|r| r["site_id"].is_i64())
        .cloned())
}
pub(super) fn movement(c: &Connection, mut v: Value) -> ApiResult<Value> {
    for (from, to) in [
        ("location", "stock_office"),
        ("destination", "destination_office"),
    ] {
        if let Some(name) = v[from].as_str()
            && let Some(bin) = location(c, name)?
        {
            let site = record(c, "office_sites", integer(&bin, "site_id")?)?;
            let mut tag = office::tag(&site, "shelf");
            tag["assignment_id"] = bin["id"].clone();
            v[to] = tag;
        }
    }
    create(c, "supply_moves", v)
}
async fn assign(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "location",
            "site_id",
            "site_revision",
            "previous_id",
            "confirm",
            "request_id",
            "reason",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, BIN, &v)?;
    if let Some(prior) = replay {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let label = short(&v, "location")?;
    counts::check_location(&tx, label)?;
    transfers::check_location(&tx, label)?;
    let previous = bins(&tx)?;
    let before = previous.get(&key(label));
    if before.map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "Storage assignment changed. Review the current office.",
        ));
    }
    if before.map(|p| &p["site_id"]).unwrap_or(&Value::Null) == &v["site_id"] {
        return Err(bad("Choose a different office for this stock location."));
    }
    let site = if v.get("site_id") == Some(&Value::Null) && v["site_revision"].is_null() {
        None
    } else {
        let site = active_record(&tx, "office_sites", integer(&v, "site_id")?)?;
        if site["revision"] != v["site_revision"] {
            return Err(conflict("Office details changed."));
        }
        Some(site)
    };
    let quantity = list(&tx, "supply_lots")?
        .iter()
        .filter(|l| matches_key(l, "location", label))
        .map(|l| integer(l, "quantity"))
        .sum::<ApiResult<i64>>()?;
    let open = list(&tx, "supply_orders")?
        .iter()
        .any(|o| orders::open(o) && matches_key(o, "destination", label));
    if before.is_some_and(|b| !b["site_id"].is_null()) && (quantity > 0 || open) {
        return Err(conflict(
            "Move the remaining units and close outstanding orders before reassigning this storage location.",
        ));
    }
    let event = create(
        &tx,
        BIN,
        json!({"location":label,"site_id":v["site_id"],"site_name":site.as_ref().map(|s|&s["name"]),"site_revision":v["site_revision"],
      "previous_id":v["previous_id"],"units":quantity,"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(event)))
}
async fn set_target(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&h)?;
    object(
        &v,
        &[
            "item_id",
            "item_revision",
            "site_id",
            "site_revision",
            "previous_id",
            "minimum",
            "target",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, TARGET, &v)?;
    if let Some(prior) = replay {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let item = active_record(&tx, "supply_items", integer(&v, "item_id")?)?;
    let site = active_record(&tx, "office_sites", integer(&v, "site_id")?)?;
    let previous = list(&tx, TARGET)?
        .into_iter()
        .rfind(|p| p["item_id"] == item["id"] && p["site_id"] == site["id"]);
    if site["revision"] != v["site_revision"]
        || item["revision"] != v["item_revision"]
        || previous.as_ref().map(|p| &p["id"]).unwrap_or(&Value::Null) != &v["previous_id"]
    {
        return Err(conflict(
            "The supply, location or stock target changed. Refresh the list.",
        ));
    }
    if previous
        .as_ref()
        .is_some_and(|p| p["minimum"] == v["minimum"] && p["target"] == v["target"])
    {
        return Err(bad("Set a different reorder point or target."));
    }
    let clear = v.get("minimum") == Some(&Value::Null) && v.get("target") == Some(&Value::Null);
    if clear && previous.is_none()
        || !clear && count(&v, "minimum", true)? >= count(&v, "target", false)?
    {
        return Err(bad("Set a target above the reorder point."));
    }
    let data = create(
        &tx,
        TARGET,
        json!({"item_id":item["id"],"site_id":site["id"],"office":site["name"],"item":item["name"],"unit":item["unit"],"minimum":v["minimum"],
     "target":v["target"],"previous_id":v["previous_id"],"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(data)))
}
#[derive(Default)]
pub(super) struct Level {
    physical: i64,
    available: i64,
    unusable: i64,
    expiring: i64,
    draft: i64,
    ordered: i64,
    inbound: i64,
    unavailable_inbound: i64,
    requested: i64,
    used: i64,
    cost: i64,
    lots: Vec<Value>,
    policy: Option<Value>,
}
type Levels = BTreeMap<(i64, i64), Level>;
#[derive(Default)]
struct Totals {
    units: i64,
    waiting: i64,
}
pub(super) fn snapshot(c: &Connection) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let assignments = bins(c)?;
    let mut stores = BTreeMap::<String, Totals>::new();
    let mut levels = Levels::new();
    let mut unclassified = BTreeMap::<String, String>::new();
    let find = |location: &str| {
        assignments
            .get(&key(location))
            .and_then(|r| r["site_id"].as_i64())
            .unwrap_or(0)
    };
    let mut holds = BTreeMap::new();
    for h in list(c, "supply_holds")? {
        holds.insert(
            (integer(&h, "item_id")?, key(text(&h, "batch")?)),
            h["held"] == true,
        );
    }
    let sites: BTreeMap<i64, Value> = list(c, "office_sites")?
        .into_iter()
        .map(|p| Ok((integer(&p, "id")?, p)))
        .collect::<ApiResult<_>>()?;
    let items: BTreeMap<i64, Value> = list(c, "supply_items")?
        .into_iter()
        .map(|p| Ok((integer(&p, "id")?, p)))
        .collect::<ApiResult<_>>()?;
    for r in list(c, TARGET)? {
        let pair = (integer(&r, "site_id")?, integer(&r, "item_id")?);
        levels.entry(pair).or_default().policy = Some(r);
    }
    for lot in list(c, "supply_lots")? {
        let qty = integer(&lot, "quantity")?;
        if qty == 0 {
            continue;
        }
        let item = integer(&lot, "item_id")?;
        let place = text(&lot, "location")?;
        let id = find(place);
        let pending = holds.get(&(item, key(text(&lot, "batch")?))) == Some(&true);
        let expires = optional(&lot, "expiry")?;
        let expiry = (!expires.is_empty())
            .then(|| canonical_day(expires))
            .transpose()?;
        let expired = expiry.is_some_and(|d| d < today);
        let soon = expiry.is_some_and(|d| d >= today && (d - today).num_days() <= 30);
        let level = levels.entry((id, item)).or_default();
        level.physical += qty;
        let value = integer(&lot, "unit_cents")?
            .checked_mul(qty)
            .ok_or_else(|| bad("Review the cost of this lot."))?;
        level.cost = level
            .cost
            .checked_add(value)
            .filter(|n| *n <= 9_007_199_254_740_991)
            .ok_or_else(|| bad("The inventory value exceeds this report's range."))?;
        if pending || expired {
            level.unusable += qty;
        } else {
            level.available += qty;
            if soon {
                level.expiring += qty;
            }
        }
        level.lots.push(json!({"id":lot["id"],"revision":lot["revision"],"location":place,"quantity":qty,
         "expiry":expires,"batch":lot["batch"],"held":pending,"expired":expired,"expiring":soon,"unit_cents":lot["unit_cents"]}));
        stores.entry(key(place)).or_default().units += qty;
        if id == 0 {
            unclassified.insert(key(place), place.to_string());
        }
    }
    for o in list(c, "supply_orders")?.into_iter().filter(orders::open) {
        let place = text(&o, "destination")?;
        let id = find(place);
        for line in o["lines"].as_array().into_iter().flatten() {
            let qty = integer(line, "quantity")? - integer(line, "received")?;
            if qty <= 0 {
                continue;
            }
            let level = levels.entry((id, integer(line, "item_id")?)).or_default();
            if o["status"] == "draft" {
                level.draft += qty
            } else {
                level.ordered += qty
            }
            stores.entry(key(place)).or_default().waiting += qty;
        }
        if id == 0 {
            unclassified.insert(key(place), place.to_string());
        }
    }
    for r in list(c, transfers::TRANSFER)?
        .into_iter()
        .filter(transfers::open)
    {
        let dest = &r["destination"];
        let item = integer(&r, "item_id")?;
        let id = integer(dest, "site_id")?;
        let level = levels.entry((id, item)).or_default();
        if r["status"] == "requested" {
            level.requested += integer(&r, "quantity")?;
            continue;
        }
        let pending = integer(&r, "pending")?;
        let expiry = optional(&r, "expiry")?;
        let quarantine = holds.get(&(item, key(text(&r, "batch")?))) == Some(&true)
            || !expiry.is_empty() && canonical_day(expiry)? < today;
        if quarantine {
            level.unavailable_inbound += pending;
        } else {
            level.inbound += pending;
        }
        stores
            .entry(key(text(dest, "location")?))
            .or_default()
            .waiting += pending;
    }
    for m in list(c, "supply_moves")?
        .into_iter()
        .filter(|m| m["kind"] == "use")
    {
        let recorded = chrono::DateTime::parse_from_rfc3339(text(&m, "created_at")?)
            .map_err(|_| bad("Check the stock use date."))?
            .with_timezone(&Local)
            .date_naive();
        if (0..30).contains(&(today - recorded).num_days()) {
            let id = m["stock_office"]["id"].as_i64().unwrap_or(0);
            levels
                .entry((id, integer(&m, "item_id")?))
                .or_default()
                .used -= integer(&m, "change")?;
        }
    }
    let mut output = vec![];
    for ((id, item), level) in levels {
        let office = sites.get(&id);
        let product = items
            .get(&item)
            .ok_or_else(|| bad("A supply item is missing from the catalog."))?;
        let policy = level.policy.unwrap_or(Value::Null);
        let target = policy["target"].as_i64();
        let enabled =
            product["active"] == true && (id == 0 || office.is_some_and(|s| s["active"] == true));
        if target.is_none()
            && level.used
                + level.ordered
                + level.draft
                + level.physical
                + level.requested
                + level.inbound
                + level.unavailable_inbound
                == 0
        {
            continue;
        }
        let low = policy["minimum"]
            .as_i64()
            .is_some_and(|point| level.available <= point)
            && enabled;
        let restock = if low {
            (target.unwrap_or(0) - level.available - level.draft - level.ordered - level.inbound)
                .max(0)
        } else {
            0
        };
        let surplus = target.map_or(0, |goal| (level.available - goal).max(0));
        let mut line = json!({"site_id":id,"site_name":office.map(|s|&s["name"]),"item_id":item,"name":product["name"],"sku":product["sku"],"unit":product["unit"],
         "item_revision":product["revision"],"supplier_id":product["supplier_id"],"active":enabled,"minimum":policy["minimum"],"target":target,"policy_id":policy["id"],
         "physical":level.physical,"usable":level.available,"unusable":level.unusable,"value_cents":level.cost,"used":level.used,"ordered":level.ordered,"draft":level.draft,
         "inbound":level.inbound,"blocked_inbound":level.unavailable_inbound,"requested":level.requested,"expiring":level.expiring,"lots":level.lots,"low":low,"order_units":restock,"surplus":surplus});
        line["stamp"] = json!(sha256_hex(&json!([today, line]).to_string()));
        output.push(line)
    }
    let mut locations = vec![];
    for (k, link) in &assignments {
        if link["site_id"].is_null() {
            unclassified
                .entry(k.clone())
                .or_insert_with(|| link["location"].as_str().unwrap_or_default().to_string());
            continue;
        }
        let site = sites.get(&integer(link, "site_id")?);
        let total = stores.get(k);
        locations.push(json!({"location":link["location"],"site_id":link["site_id"],"site_name":site.map(|s|&s["name"]),
           "units":total.map_or(0,|t|t.units),"pending":total.map_or(0,|t|t.waiting),"last":link["id"]}));
    }
    for (k, name) in unclassified {
        let total = stores.get(&k);
        locations.push(json!({"location":name,"units":total.map_or(0,|t|t.units),"pending":total.map_or(0,|t|t.waiting),
             "site_id":0,"last":assignments.get(&k).map(|p|&p["id"])}));
    }
    Ok(json!({"day":today,"levels":output,"locations":locations}))
}
async fn overview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &[])?;
    let c = lock(&db)?;
    Ok(Json(snapshot(&c)?))
}
pub(super) fn check_order(c: &Connection, v: &Value) -> ApiResult<Value> {
    let input = &v["site_restock"];
    if input.is_null() {
        return Ok(Value::Null);
    }
    object(input, &["site_id", "item_id", "stamp", "assignment_id"])?;
    let id = integer(input, "site_id")?;
    let item = integer(input, "item_id")?;
    let Some(bin) = location(c, short(v, "destination")?)? else {
        return Err(conflict("The delivery location has no assigned office."));
    };
    if bin["site_id"] != id || bin["id"] != input["assignment_id"] {
        return Err(conflict(
            "Delivery location changed. Review stock at this office.",
        ));
    }
    let data = snapshot(c)?;
    let line = data["levels"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|r| r["site_id"] == id && r["item_id"] == item)
        .ok_or_else(|| conflict("Review the office supply levels again."))?;
    if line["stamp"] != input["stamp"] || line["order_units"] == 0 {
        return Err(conflict(
            "Stock or outstanding orders changed. Review the suggested quantity again.",
        ));
    }
    let order = v["items"]
        .as_array()
        .filter(|a| a.len() == 1)
        .map(|a| &a[0])
        .ok_or_else(|| bad("Choose one office replenishment item."))?;
    if order["item_id"] != item
        || integer(order, "quantity")? > integer(line, "order_units")?
        || v["supplier_id"] != line["supplier_id"]
    {
        return Err(bad(
            "Use the suggested item and supplier, up to the suggested quantity.",
        ));
    }
    Ok(
        json!({"site_id":id,"site_name":line["site_name"],"assignment_id":bin["id"],"policy_id":line["policy_id"],
    "recommended":line["order_units"],"stamp":line["stamp"]}),
    )
}
