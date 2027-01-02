use super::home_offices::office;
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const SHELF: &str = "/api/supplies/sites/assign";
pub(super) const REPORT: &str = "/api/supplies/sites";
pub(super) const TARGET: &str = "/api/supplies/sites/target";
const PO: &str = "/api/supplies/orders";
pub(super) fn assignment(x: &Value, name: &str) -> Value {
    json!({"site_id":x["id"],"site_revision":x["revision"],"location":name,"confirm":true,"reason":"Initial storage","request_id":format!("bind-storage-{}-{name}",x["id"])})
}
pub(super) async fn item(a: &Router, t: &str) -> Value {
    let vendor = call(
        a,
        t,
        "/api/supplies/suppliers",
        json!({"name":"Fictional supplier","active":true}),
        201,
    )
    .await;
    call(a,t,"/api/supplies/items",json!({"name":"Demo masks","sku":"DM1","barcode":"008201","supplier_id":vendor["id"],"supplier_sku":"C11","unit":"box","category":"PPE","unit_cents":750,"reorder":6,"target":20,"location":"Central","active":true,"track_expiry":true}),201).await
}
pub(super) async fn open(
    a: &Router,
    t: &str,
    i: &Value,
    qty: i64,
    location: &str,
    batch: &str,
    expiry: Value,
) -> Value {
    call(a,t,"/api/supplies/opening",json!({"request_id":format!("opening-{location}-{batch}-demo").replace(' ',"-"),"item_id":i["id"],"location":location,"quantity":qty,"batch":batch,"expiry":expiry,"unit_cents":700,"note":"Setup"}),201).await
}
pub(super) fn threshold(x: &Value, i: &Value, minimum: i64, max: i64) -> Value {
    json!({"site_id":x["id"],"site_revision":x["revision"],"item_id":i["id"],"item_revision":i["revision"],"minimum":minimum,"target":max,"reason":"Review stock","confirm":true,"request_id":format!("threshold-{}-{minimum}-{max}-demo",x["id"])})
}
pub(super) async fn setup(a: &Router, t: &str) -> (Value, Value, Value, Value) {
    let x = office(a, t, "EAST").await;
    let y = office(a, t, "WEST").await;
    let i = item(a, t).await;
    call(a, t, SHELF, assignment(&x, "East shelf"), 201).await;
    call(a, t, SHELF, assignment(&y, "West shelf"), 201).await;
    call(a, t, TARGET, threshold(&x, &i, 3, 8), 201).await;
    call(a, t, TARGET, threshold(&y, &i, 3, 7), 201).await;
    let r = open(a, t, &i, 15, "East shelf", "B120", date_at(100)).await;
    (x, y, i, r)
}
pub(super) fn line<'a>(s: &'a Value, site: &Value) -> &'a Value {
    s["levels"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["site_id"] == site["id"])
        .unwrap()
}
#[tokio::test]
async fn site_stock_group_physical_units_exclude_all_expired_or_held_units_and_preserve_attribution()
 {
    let (a, t, _) = demo_with_admin().await;
    let (x, y, i, r) = setup(&a, &t).await;
    assert_eq!(r["stock_office"]["id"], x["id"]);
    let hold = open(&a, &t, &i, 2, "west SHELF", "H900", date_at(30)).await;
    call(&a,&t,"/api/supplies/holds",json!({"lot_id":hold["lot_id"],"held":true,"reason":"Check batch","request_id":"hold-office-stock-units"}),201).await;
    open(&a, &t, &i, 7, "West shelf", "OLD", date_at(-1)).await;
    open(&a, &t, &i, 3, "WEST SHELF", "SOON", date_at(0)).await;
    let past = open(&a, &t, &i, 11, "Cabinet", "C08", date_at(51)).await;
    assert!(past.get("stock_office").is_none());
    let v = call(&a, &t, REPORT, json!({}), 200).await;
    let w = line(&v, &y);
    assert_eq!(w["physical"], 12);
    assert_eq!(w["usable"], 3);
    assert_eq!(w["unusable"], 9);
    assert_eq!(w["value_cents"], 8400);
    assert_eq!(w["expiring"], 3);
    assert_eq!(w["order_units"], 4);
    assert_eq!(line(&v, &x)["surplus"], 7);
    assert_eq!(v["levels"][0]["site_id"], 0);
    call(&a, &t, SHELF, assignment(&x, "cabinet"), 201).await;
    let use_one=call(&a,&t,"/api/supplies/use",json!({"request_id":"use-office-location-sample","patient_id":1,"lot_id":past["lot_id"],"revision":1,"quantity":1,"note":"Private issue note"}),201).await;
    assert_eq!(use_one["stock_office"]["id"], x["id"]);
    let now = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&now, &x)["used"], 1);
    assert_eq!(line(&now, &x)["physical"], 25);
    assert!(!now.to_string().contains("Private issue note"));
    assert!(!now.to_string().contains("patient_id"));
    let st = state(&a, &t).await;
    assert_eq!(
        st["supply_moves"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == past["id"]),
        Some(&past)
    );
    assert_eq!(st["ledger"], json!([]))
}
#[tokio::test]
async fn site_stock_draft_guard_and_assignments_recheck_office_and_expected_demand() {
    let (a, t, _) = demo_with_admin().await;
    let (_, y, i, _) = setup(&a, &t).await;
    let board = call(&a, &t, REPORT, json!({}), 200).await;
    let link = &board["locations"][1];
    let data = line(&board, &y);
    let make = |name: &str| {
        json!({"reference":name,"request_id":format!("office-order-draft-{name}"),"supplier_id":i["supplier_id"],"expected":date_at(1),"destination":link["location"],
    "items":[{"item_id":i["id"],"quantity":4,"unit_cents":750,"revision":1}],
    "site_restock":{"site_id":y["id"],"item_id":i["id"],"stamp":data["stamp"],"assignment_id":link["last"]}})
    };
    let mut too_many = make("OVER");
    too_many["items"][0]["quantity"] = json!(8);
    call(&a, &t, PO, too_many, 422).await;
    let mut wrong = make("WRONG");
    wrong["destination"] = json!("East shelf");
    call(&a, &t, PO, wrong, 409).await;
    let po = call(&a, &t, PO, make("FIRST"), 201).await;
    assert_eq!(po["site_restock"]["site_name"], "Sample WEST");
    assert_eq!(call(&a, &t, PO, make("FIRST"), 200).await, po);
    call(&a, &t, PO, make("SAME"), 409).await;
    let board = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&board, &y)["draft"], 4);
    assert_eq!(line(&board, &y)["order_units"], 3);
    let mut unlink = assignment(&Value::Null, "West shelf");
    unlink["previous_id"] = link["last"].clone();
    call(&a, &t, SHELF, unlink, 409).await;
    let close = json!({"id":y["id"],"revision":y["revision"],"active":false,"name":y["name"],"code":y["code"]});
    call(&a, &t, "/api/office/sites", close, 409).await;
    let base = format!("{PO}/{}", po["id"]);
    let placed = call(
        &a,
        &t,
        &format!("{base}/status"),
        json!({"revision":po["revision"],"status":"ordered","note":"Confirmed","confirm":true}),
        200,
    )
    .await;
    let receive = |loc: &str| {
        json!({"revision":placed["revision"],"request_id":"partial-office-receipt","reference":"Delivery slip","confirm":true,
     "lines":[{"item_id":i["id"],"quantity":1,"batch":"DEL1","expiry":date_at(15),"location":"West shelf"},
              {"item_id":i["id"],"quantity":1,"batch":"DEL2","expiry":date_at(20),"location":loc}]})
    };
    call(
        &a,
        &t,
        &format!("{base}/receive"),
        receive("East shelf"),
        409,
    )
    .await;
    assert_eq!(state(&a, &t).await["supply_receipts"], json!([]));
    call(
        &a,
        &t,
        &format!("{base}/receive"),
        receive("West shelf"),
        201,
    )
    .await;
    let board = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&board, &y)["physical"], 2);
    assert_eq!(line(&board, &y)["ordered"], 2);
    assert_eq!(line(&board, &y)["order_units"], 3);
}
#[tokio::test]
async fn site_stock_limits_permissions_protect_held_quantities_and_require_a_fresh_policy() {
    let (a, t, _) = demo_with_admin().await;
    let (x, y, i, _) = setup(&a, &t).await;
    let v = threshold(&y, &i, 3, 9);
    call(&a, &t, TARGET, v.clone(), 409).await;
    let mut edit = v;
    edit["previous_id"] = state(&a, &t).await["supply_site_targets"][1]["id"].clone();
    let mut invalid = edit.clone();
    invalid["minimum"] = json!(10);
    call(&a, &t, TARGET, invalid, 422).await;
    let saved = call(&a, &t, TARGET, edit.clone(), 201).await;
    assert_eq!(call(&a, &t, TARGET, edit.clone(), 200).await, saved);
    let mut label = assignment(&y, "East shelf");
    label["previous_id"] = state(&a, &t).await["supply_bin_assignments"][0]["id"].clone();
    call(&a, &t, SHELF, label, 409).await;
    call(&a, &t, SHELF, assignment(&x, "EAST SHELF"), 409).await;
    for role in ["receptionist", "billing", "clinician", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, SHELF, assignment(&x, "Cabinet"), 403).await;
        call(&a, &u, TARGET, edit.clone(), 403).await;
        call(
            &a,
            &u,
            REPORT,
            json!({}),
            if matches!(role, "clinician" | "read_only") {
                200
            } else {
                403
            },
        )
        .await;
    }
}
