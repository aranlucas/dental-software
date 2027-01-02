//! Fictional inventory. Orders and invoices are records of staff actions.
//! No route sends an order, pays a vendor, or updates a patient balance.
use super::*;
use std::collections::BTreeSet;
use workflow::{check_revision, object, optional, past_day};

mod counts;
mod laboratory;
mod orders;
pub(super) use laboratory::require_unmatched;
mod payables;
pub(crate) mod sites;
mod stock;
mod transfers;
pub(super) use stock::issue_device;
pub(super) const RECORDS: &[&str] = &[
    transfers::TRANSFER,
    transfers::ACTION,
    counts::COUNT,
    counts::STEP,
    sites::BIN,
    sites::TARGET,
    "suppliers",
    "supply_items",
    "supply_orders",
    "supply_receipts",
    "supply_lots",
    "supply_moves",
    "supply_holds",
    "supply_invoices",
    "supply_settlements",
];
type Created = ApiResult<(StatusCode, Json<Value>)>;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(sites::routes())
        .merge(counts::routes())
        .merge(transfers::routes())
        .route(
            "/supplies.js",
            asset("text/javascript", include_str!("../static/supplies.js")),
        )
        .route(
            "/supplies.css",
            asset("text/css", include_str!("../static/supplies.css")),
        )
        .route(
            "/lab-bills.js",
            asset("text/javascript", include_str!("../static/lab-bills.js")),
        )
        .route(
            "/lab-bills.css",
            asset("text/css", include_str!("../static/lab-bills.css")),
        )
        .route("/api/supplies/lab-preview", post(laboratory::preview))
        .route("/api/supplies/lab-invoice", post(laboratory::invoice))
        .route("/api/supplies/suppliers", post(supplier))
        .route("/api/supplies/items", post(item))
        .route("/api/supplies/orders", post(orders::draft))
        .route("/api/supplies/orders/{id}/status", post(orders::status))
        .route("/api/supplies/orders/{id}/receive", post(orders::receive))
        .route("/api/supplies/opening", post(stock::opening))
        .route("/api/supplies/use", post(stock::consume))
        .route("/api/supplies/move", post(stock::change))
        .route("/api/supplies/holds", post(stock::hold))
        .route("/api/supplies/invoices", post(payables::invoice))
        .route("/api/supplies/invoices/{id}/settle", post(payables::settle))
}
fn short<'a>(v: &'a Value, k: &str) -> ApiResult<&'a str> {
    text(v, k).and_then(|s| {
        if s.len() <= 120 && !s.chars().any(char::is_control) {
            Ok(s)
        } else {
            Err(bad(&format!("Use a short single line for {k}")))
        }
    })
}
fn count(v: &Value, k: &str, zero: bool) -> ApiResult<i64> {
    let n = integer(v, k)?;
    if !(if zero { 0 } else { 1 }..=1_000_000).contains(&n) {
        return Err(bad("Use a whole number of units, up to one million"));
    }
    Ok(n)
}
fn matches_key(v: &Value, key: &str, expected: &str) -> bool {
    v[key]
        .as_str()
        .is_some_and(|s| s.trim().eq_ignore_ascii_case(expected))
}
fn active_record(c: &Connection, kind: &str, id: i64) -> ApiResult<Value> {
    let item = record(c, kind, id)?;
    if item["active"] != true {
        return Err(conflict("An archived catalog record cannot be selected"));
    }
    Ok(item)
}
fn require_confirmation(v: &Value) -> ApiResult<()> {
    if v["confirm"] != true {
        return Err(bad("Review and confirm this action"));
    }
    Ok(())
}
fn save_catalog(c: &Connection, kind: &str, v: &Value, mut fields: Value) -> Created {
    let enabled = v["active"]
        .as_bool()
        .ok_or_else(|| bad("Active status is required"))?;
    fields["active"] = json!(enabled);
    let Some(id) = v.get("id") else {
        if v.get("revision").is_some() || !enabled {
            return Err(bad("Create a new active catalog record"));
        }
        fields["events"] = json!([]);
        return Ok((
            StatusCode::CREATED,
            Json(workflow::create(c, kind, fields)?),
        ));
    };
    let id = id.as_i64().ok_or_else(|| bad("Invalid record ID"))?;
    let mut old = record(c, kind, id)?;
    check_revision(&old, v)?;
    let mut prior = json!({});
    for (key, value) in fields.as_object().unwrap() {
        if old[key] != *value {
            prior[key] = old[key].clone();
            old[key] = value.clone();
        }
    }
    if prior == json!({}) {
        return Err(bad("No catalog changes to save"));
    }
    workflow::transition(
        c,
        kind,
        &mut old,
        json!({"status":if enabled{"active"}else{"archived"},"prior":prior}),
    )?;
    Ok((StatusCode::OK, Json(old)))
}
async fn supplier(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "name", "contact", "phone", "email", "account", "address", "active", "id", "revision",
        ],
    )?;
    let name = short(&v, "name")?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if list(&tx, "suppliers")?
        .iter()
        .any(|s| s["id"] != v["id"] && matches_key(s, "name", name))
    {
        return Err(conflict("A supplier with this name already exists"));
    }
    let fields = json!({"name":name,"contact":optional(&v,"contact")?,"phone":optional(&v,"phone")?,"email":optional(&v,"email")?,
        "account":optional(&v,"account")?,"address":optional(&v,"address")?});
    let saved = save_catalog(&tx, "suppliers", &v, fields)?;
    tx.commit()?;
    Ok(saved)
}
async fn item(State(db): State<Db>, headers: HeaderMap, Json(v): Json<Value>) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "id",
            "revision",
            "active",
            "sku",
            "barcode",
            "name",
            "category",
            "unit",
            "supplier_id",
            "supplier_sku",
            "unit_cents",
            "reorder",
            "target",
            "location",
            "track_expiry",
        ],
    )?;
    let sku = short(&v, "sku")?;
    let name = short(&v, "name")?;
    let unit = short(&v, "unit")?;
    let barcode = optional(&v, "barcode")?;
    let reorder = count(&v, "reorder", true)?;
    let target = count(&v, "target", false)?;
    if target <= reorder || barcode.len() > 120 || !v["track_expiry"].is_boolean() {
        return Err(bad(
            "Use a target above the reorder point, a short barcode and an expiry setting",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let id = integer(&v, "supplier_id")?;
    let vendor = record(&tx, "suppliers", id)?;
    if v["active"] == true && vendor["active"] != true {
        return Err(bad("Choose an active supplier"));
    }
    if list(&tx, "supply_items")?.iter().any(|i| {
        i["id"] != v["id"]
            && [sku, barcode].iter().any(|s| {
                !s.is_empty() && (matches_key(i, "sku", s) || matches_key(i, "barcode", s))
            })
    }) {
        return Err(conflict(
            "This stock code or barcode belongs to another item",
        ));
    }
    if v.get("id").is_some() {
        let item_id = integer(&v, "id")?;
        let stored = record(&tx, "supply_items", item_id)?;
        if stored["unit"] != unit
            || stored["sku"] != sku
            || stored["track_expiry"] != v["track_expiry"]
        {
            return Err(bad(
                "Stock code, expiry tracking and unit cannot change. Create a new supply.",
            ));
        }
        if v["active"] == false {
            transfers::check_item(&tx, item_id)?;
            let stock = list(&tx, "supply_lots")?
                .iter()
                .any(|l| l["item_id"] == item_id && l["quantity"].as_i64().unwrap_or_default() > 0);
            let open = list(&tx, "supply_orders")?.iter().any(|o| {
                orders::open(o)
                    && o["lines"]
                        .as_array()
                        .is_some_and(|lines| lines.iter().any(|l| l["item_id"] == item_id))
            });
            if stock || open {
                return Err(conflict(
                    "Clear remaining stock and open orders before archiving this supply",
                ));
            }
        }
    }
    let fields = json!({"sku":sku,"barcode":barcode,"name":name,"unit":unit,"category":short(&v,"category")?,"supplier_id":id,"supplier_sku":optional(&v,"supplier_sku")?,
        "unit_cents":cashier::positive(&v,"unit_cents")?,"reorder":reorder,"target":target,"location":short(&v,"location")?,"track_expiry":v["track_expiry"]});
    let out = save_catalog(&tx, "supply_items", &v, fields)?;
    tx.commit()?;
    Ok(out)
}
