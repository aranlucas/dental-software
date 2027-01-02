use super::implants::state;
use super::ortho::{call, date_at};
use super::site_stock::{REPORT, SHELF, assignment, line, setup};
use super::*;
const NEW: &str = "/api/supplies/transfers";
const CHANGE: &str = "/api/supplies/transfers/action";
async fn request(a: &Router, t: &str, lot: &Value, q: i64) -> Value {
    let b = call(a, t, REPORT, json!({}), 200).await;
    json!({"request_id":format!("ship-{}-east-west-new",lot["lot_id"]),"confirm":true,"lot_id":lot["lot_id"],"quantity":q,"revision":1,
         "source_id":b["locations"][0]["last"],"destination_id":b["locations"][1]["last"],"destination":"West shelf",
         "due":date_at(3),"reason":"Clinic needs more masks"})
}
fn change(r: &Value, revision: i64, kind: &str, qty: i64) -> Value {
    let mut v = json!({"id":r["id"],"request_id":format!("ship-{}-{revision}-{kind}-event",r["id"]),"revision":revision,"confirm":true,"action":kind,"reason":"Checked by staff"});
    if kind == "dispatch" {
        v["reference"] = json!("Bag A");
        v["lot_revision"] = r["lot_revision"].clone();
    } else if matches!(kind, "receive" | "return" | "loss") {
        v["quantity"] = json!(qty);
        if kind != "loss" {
            v["unavailable"] = json!(false)
        }
    }
    v
}
async fn act(a: &Router, t: &str, r: &Value, revision: i64, kind: &str, qty: i64) -> Value {
    let body = change(r, revision, kind, qty);
    let out = call(a, t, CHANGE, body.clone(), 201).await;
    assert_eq!(call(a, t, CHANGE, body, 200).await, out);
    out
}
#[tokio::test]
async fn site_transfers_dispatch_and_partial_reconciliation_conserve_units_and_retain_original_values()
 {
    let (a, t, _) = demo_with_admin().await;
    let (x, y, _, lot) = setup(&a, &t).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let request = request(&a, &t, &lot, 6).await;
    let r = call(&a, &clinician, NEW, request.clone(), 201).await;
    assert_eq!(call(&a, &clinician, NEW, request.clone(), 200).await, r);
    let mut duplicate = request;
    duplicate["request_id"] = json!("second-office-request-key");
    call(&a, &clinician, NEW, duplicate, 409).await;
    let b = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&b, &x)["physical"], 15);
    assert_eq!(line(&b, &y)["requested"], 6);
    assert_eq!(line(&b, &y)["order_units"], 7);
    call(&a, &clinician, CHANGE, change(&r, 1, "dispatch", 0), 403).await;
    call(&a, &t, CHANGE, change(&r, 1, "receive", 4), 409).await;
    let sent = act(&a, &t, &r, 1, "dispatch", 0).await;
    assert_eq!(sent["pending"], 6);
    let b = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&b, &x)["physical"], 9);
    assert_eq!(line(&b, &y)["physical"], 0);
    assert_eq!(line(&b, &y)["inbound"], 6);
    assert_eq!(line(&b, &y)["order_units"], 1);
    assert_eq!(b["locations"][1]["pending"], 6);
    let mut unassign = assignment(&Value::Null, "West shelf");
    unassign["previous_id"] = b["locations"][1]["last"].clone();
    call(&a, &t, SHELF, unassign, 409).await;
    let recv = act(&a, &clinician, &r, 2, "receive", 3).await;
    assert_eq!(recv["status"], "partial");
    assert_eq!(recv["pending"], 3);
    call(&a, &t, CHANGE, change(&r, 2, "return", 1), 409).await;
    call(&a, &t, CHANGE, change(&r, 3, "return", 4), 409).await;
    call(&a, &clinician, CHANGE, change(&r, 3, "loss", 3), 403).await;
    assert_eq!(act(&a, &t, &r, 3, "return", 2).await["pending"], 1);
    let lost = act(&a, &t, &r, 4, "loss", 1).await;
    assert_eq!(lost["pending"], 0);
    assert_eq!(lost["status"], "resolved");
    assert_eq!(lost["movement_id"], Value::Null);
    call(&a, &t, CHANGE, change(&r, 5, "receive", 1), 409).await;
    let s = state(&a, &t).await;
    let info = &s["supply_transfers"][0];
    assert_eq!(info["received"], 3);
    assert_eq!(info["returned"], 2);
    assert_eq!(info["lost"], 1);
    assert_eq!(info["events"].as_array().unwrap().len(), 4);
    assert_eq!(s["supply_transfer_actions"].as_array().unwrap().len(), 4);
    let lots = s["supply_lots"].as_array().unwrap();
    assert_eq!(lots.len(), 3);
    assert_eq!(lots[1]["id"], recv["lot_id"]);
    assert_eq!(lots[1]["location"], "West shelf");
    assert_eq!(lots[2]["location"], "East shelf");
    let moves = s["supply_moves"].as_array().unwrap();
    assert_eq!(moves.len(), 4);
    assert_eq!(moves[1]["change"], -6);
    assert_eq!(moves[1]["destination_office"]["id"], y["id"]);
    assert_eq!(moves[2]["stock_office"]["id"], y["id"]);
    assert_eq!(moves[3]["stock_office"]["id"], x["id"]);
    for l in &lots[1..] {
        assert_eq!(l["unit_cents"], 700);
        assert_eq!(l["batch"], lots[0]["batch"]);
        assert_eq!(l["expiry"], lots[0]["expiry"]);
        assert_eq!(l["transferred_from"], lots[0]["id"]);
    }
    let b = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&b, &x)["physical"], 11);
    assert_eq!(line(&b, &y)["physical"], 3);
    assert_eq!(line(&b, &y)["used"], 0);
    assert_eq!(line(&b, &y)["order_units"], 4);
    assert_eq!(s["ledger"], json!([]));
    assert_eq!(s["supply_receipts"], json!([]));
}
#[tokio::test]
async fn site_transfers_quarantine_in_flight_removes_arrivals_from_usable_totals_and_rechecks_hold()
{
    let (a, t, _) = demo_with_admin().await;
    let (_, y, _, lot) = setup(&a, &t).await;
    let v = request(&a, &t, &lot, 7).await;
    let r = call(&a, &t, NEW, v, 201).await;
    act(&a, &t, &r, 1, "dispatch", 0).await;
    let hold = json!({"lot_id":lot["lot_id"],"reason":"Review product notice","held":true,"request_id":"hold-office-transfer-motion"});
    call(&a, &t, "/api/supplies/holds", hold, 201).await;
    let b = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&b, &y)["blocked_inbound"], 7);
    assert_eq!(line(&b, &y)["order_units"], 7);
    let mut receive = change(&r, 2, "receive", 7);
    call(&a, &t, CHANGE, receive.clone(), 409).await;
    receive["unavailable"] = json!(true);
    let receipt = call(&a, &t, CHANGE, receive, 201).await;
    assert_eq!(receipt["status"], "received");
    assert_eq!(receipt["unavailable"], true);
    let b = call(&a, &t, REPORT, json!({}), 200).await;
    assert_eq!(line(&b, &y)["unusable"], 7);
    assert_eq!(line(&b, &y)["usable"], 0);
    assert_eq!(line(&b, &y)["inbound"], 0);
    let issue = json!({"lot_id":receipt["lot_id"],"revision":1,"quantity":1,"request_id":"issue-after-office-transfer"});
    call(&a, &t, "/api/supplies/use", issue, 409).await;
}
#[tokio::test]
async fn site_transfers_recheck_assignments_permissions_and_source_balances() {
    let (a, t, _) = demo_with_admin().await;
    let (_x, _y, _i, lot) = setup(&a, &t).await;
    let v = request(&a, &t, &lot, 7).await;
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, NEW, v.clone(), 403).await;
        call(&a, &u, CHANGE, json!({}), 403).await;
    }
    let movement = json!({"kind":"transfer","request_id":"move-offices-without-approval","lot_id":lot["lot_id"],"quantity":1,"revision":1,"note":"Wrong office","location":"WEST SHELF"});
    call(&a, &t, "/api/supplies/move", movement, 409).await;
    let mut direct = v.clone();
    direct["destination_id"] = v["source_id"].clone();
    direct["destination"] = json!("East shelf");
    call(&a, &t, NEW, direct, 422).await;
    let mut stale = v.clone();
    stale["source_id"] = json!(9999);
    call(&a, &t, NEW, stale, 409).await;
    let mut late = v.clone();
    late["due"] = date_at(121);
    call(&a, &t, NEW, late, 422).await;
    let r = call(&a, &t, NEW, v.clone(), 201).await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    call(&a, &clinician, CHANGE, change(&r, 1, "withdraw", 0), 403).await;
    let issue = json!({"lot_id":lot["lot_id"],"revision":1,"quantity":9,"request_id":"consumed-during-office-transfer"});
    call(&a, &t, "/api/supplies/use", issue, 201).await;
    let mut dispatch = change(&r, 1, "dispatch", 0);
    call(&a, &t, CHANGE, dispatch.clone(), 409).await;
    dispatch["lot_revision"] = json!(2);
    call(&a, &t, CHANGE, dispatch, 409).await;
    assert_eq!(act(&a, &t, &r, 1, "decline", 0).await["status"], "declined");
    let mut another = v;
    another["request_id"] = json!("revised-request-office");
    another["revision"] = json!(2);
    another["quantity"] = json!(5);
    let r = call(&a, &clinician, NEW, another, 201).await;
    assert_eq!(
        act(&a, &clinician, &r, 1, "withdraw", 0).await["status"],
        "withdrawn"
    );
    call(&a, &t, CHANGE, change(&r, 2, "dispatch", 0), 409).await;
    let st = state(&a, &t).await;
    assert_eq!(st["supply_lots"][0]["quantity"], 6);
    assert_eq!(st["supply_moves"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn site_transfers_held_lot_blocks_dispatch_and_stock_cannot_be_archived_in_transit() {
    let (a, t, _) = demo_with_admin().await;
    let (_, _, i, lot) = setup(&a, &t).await;
    let v = request(&a, &t, &lot, 15).await;
    let h=call(&a,&t,"/api/supplies/holds",json!({"lot_id":lot["lot_id"],"held":true,"request_id":"hold-before-new-transfer","reason":"Review"}),201).await;
    call(&a, &t, NEW, v.clone(), 409).await;
    call(&a,&t,"/api/supplies/holds",json!({"lot_id":lot["lot_id"],"held":false,"last_id":h["id"],"request_id":"release-before-transfer","reason":"Resolved"}),201).await;
    let r = call(&a, &t, NEW, v, 201).await;
    let held=call(&a,&t,"/api/supplies/holds",json!({"lot_id":lot["lot_id"],"held":true,"last_id":state(&a,&t).await["supply_holds"][1]["id"],"request_id":"hold-again-before-transfer","reason":"New alert"}),201).await;
    call(&a, &t, CHANGE, change(&r, 1, "dispatch", 0), 409).await;
    call(&a,&t,"/api/supplies/holds",json!({"lot_id":lot["lot_id"],"held":false,"last_id":held["id"],"request_id":"release-for-transfer","reason":"Released"}),201).await;
    act(&a, &t, &r, 1, "dispatch", 0).await;
    let mut archived = i;
    for k in [
        "created_at",
        "recorded_by",
        "events",
        "status",
        "updated_at",
    ] {
        archived.as_object_mut().unwrap().remove(k);
    }
    archived["active"] = json!(false);
    call(&a, &t, "/api/supplies/items", archived, 409).await;
}
