use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) const PUBLISH: &str = "/api/memberships/publish";
const TEST: &str = "/api/memberships/simulate";
pub(super) fn terms() -> Value {
    json!({"code":"care","name":"Fictional dental club","months":12,"price_cents":15000,"family_cents":10500,"cap_cents":25000,"default_bps":1500,"site_ids":[],
  "groups":[{"label":"Visits","limit":2,"codes":["demo-exam","review"],"discount_bps":10000},
      {"label":"Excluded","limit":0,"codes":["EXCLUDED"],"discount_bps":0},
      {"label":"Partial","limit":0,"codes":["HALF"],"discount_bps":5000}],
  "terms":"Fictional self-pay terms. No outside services."})
}
pub(super) fn publish(d: Value, prior: &Value, ref_id: &str) -> Value {
    json!({"definition":d,"prior_id":prior["id"],"action":"publish","confirm":true,"reason":"Reviewed at desk","request_id":format!("membership-version-{ref_id}")})
}
pub(super) async fn setup(a: &Router, t: &str) -> Value {
    call(a, t, PUBLISH, publish(terms(), &Value::Null, "1"), 200).await
}
fn trial(plan: &Value, lines: &[(&str, i64)]) -> Value {
    json!({"plan_id":plan["id"],"price":"standard","service_date":date_at(0),"site_id":null,
  "lines":lines.iter().map(|(code,fee)|json!({"code":code,"fee_cents":fee})).collect::<Vec<_>>()})
}
#[tokio::test]
async fn memberships_published_terms_have_stable_codes_and_history_after_archive_and_reissue() {
    let (a, t, _) = demo_with_admin().await;
    let old = setup(&a, &t).await;
    assert_eq!(old["definition"]["code"], "CARE");
    assert_eq!(
        old["definition"]["groups"][0]["codes"],
        json!(["DEMO-EXAM", "REVIEW"])
    );
    assert_eq!(old, setup(&a, &t).await);
    call(&a, &t, PUBLISH, publish(terms(), &old, "2"), 409).await;
    let mut d = terms();
    d["price_cents"] = json!(20000);
    call(&a, &t, PUBLISH, publish(d.clone(), &Value::Null, "3"), 409).await;
    let second = call(&a, &t, PUBLISH, publish(d, &old, "4"), 200).await;
    assert_eq!(second["prior_id"], old["id"]);
    assert_eq!(second["edition"], 2);
    call(&a, &t, PUBLISH, publish(terms(), &old, "5"), 409).await;
    let archived=call(&a,&t,PUBLISH,json!({"action":"archive","prior_id":second["id"],"confirm":true,"reason":"End offer","request_id":"archive-membership-version-2"}),200).await;
    assert_eq!(archived["definition"], second["definition"]);
    let again = call(&a, &t, PUBLISH, publish(terms(), &archived, "6"), 200).await;
    assert_eq!(again["edition"], 4);
    assert_eq!(again["definition"], old["definition"]);
    let s = state(&a, &t).await;
    assert_eq!(s["membership_plans"][0], old);
    assert_eq!(s["membership_plans"].as_array().unwrap().len(), 4);
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn memberships_try_a_group_cap_exclusion_fractional_cent_and_standard_rate_in_order() {
    let (a, t, _) = demo_with_admin().await;
    let p = setup(&a, &t).await;
    let mut v = trial(
        &p,
        &[
            ("EXCLUDED", 9999),
            ("DEMO-exam", 0),
            ("review", 8500),
            ("DEMO-EXAM", 8500),
            ("REVIEW", 2700),
            ("OTHER", 1050),
            ("HALF", 20001),
            ("ANY", 79000),
        ],
    );
    v["price"] = json!("additional");
    let out = call(&a, &t, TEST, v.clone(), 200).await;
    let l = &out["lines"];
    assert_eq!(l[0]["source"], "excluded");
    assert_eq!(l[1]["uses_left"], 2);
    assert_eq!(l[2]["uses_left"], 1);
    assert_eq!(l[3]["uses_left"], 0);
    assert_eq!(l[4]["source"], "frequency");
    assert_eq!(l[4]["net_cents"], 2700);
    assert_eq!(l[5]["discount_cents"], 158);
    assert_eq!(l[6]["discount_cents"], 7842);
    assert_eq!(l[6]["capped"], true);
    assert_eq!(l[7]["source"], "cap");
    assert_eq!(l[7]["discount_cents"], 0);
    assert_eq!(out["savings_cents"], 25000);
    assert_eq!(out["difference_cents"], 14500);
    assert_eq!(call(&a, &t, TEST, v, 200).await, out);
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn memberships_exact_fee_schedule_versions_and_eligible_locations_respect_rule_precedence() {
    let (a, t, _) = demo_with_admin().await;
    let site=call(&a,&t,"/api/office/sites",json!({"code":"NW","name":"Office NW","active":true,"address":"123 Demo Way","hours":"Weekdays","directions":"West entrance","phone":"555-0111"}),201).await;
    let publish_fee = |cents, prior: &Value| {
        json!({"purpose":"allowed","name":"Club price","fees":[{"code":"OTHER","cents":cents,"effective_from":date_at(-1),"effective_through":date_at(10)},{"code":"EXCLUDED","cents":10,"effective_from":date_at(-10),"effective_through":""}],
 "schedule_id":prior["schedule_id"],"expected_version_id":prior["id"],"reason":"Review prices"})
    };
    let first = call(
        &a,
        &t,
        "/api/insurance/fee-schedules",
        publish_fee(3000, &Value::Null),
        200,
    )
    .await;
    let mut d = terms();
    d["site_ids"] = json!([site["id"]]);
    d["fee_schedule_version_id"] = first["id"].clone();
    let p = call(&a, &t, PUBLISH, publish(d, &Value::Null, "sites"), 200).await;
    call(
        &a,
        &t,
        "/api/insurance/fee-schedules",
        publish_fee(5000, &first),
        200,
    )
    .await;
    let mut v = trial(
        &p,
        &[
            ("OTHER", 6000),
            ("OTHER", 2000),
            ("EXCLUDED", 5000),
            ("UNLISTED", 1000),
        ],
    );
    let unavailable = call(&a, &t, TEST, v.clone(), 200).await;
    assert_eq!(unavailable["savings_cents"], 0);
    assert_eq!(unavailable["lines"][0]["source"], "location");
    v["site_id"] = site["id"].clone();
    let x = call(&a, &t, TEST, v.clone(), 200).await;
    assert_eq!(x["lines"][0]["net_cents"], 3000);
    assert_eq!(x["lines"][1]["net_cents"], 2000);
    assert_eq!(x["lines"][2]["discount_cents"], 0);
    assert_eq!(x["savings_cents"], 3150);
    v["service_date"] = date_at(11);
    assert_eq!(
        call(&a, &t, TEST, v, 200).await["lines"][0]["net_cents"],
        5100
    );
}
#[tokio::test]
async fn memberships_only_admin_can_publish_and_inconsistent_terms_are_rejected() {
    let (a, t, _) = demo_with_admin().await;
    for (key, val) in [
        ("months", json!(7)),
        ("site_ids", json!("x")),
        ("default_bps", json!(-1)),
        ("price_cents", json!(0)),
        ("family_cents", json!(17000)),
        ("cap_cents", json!(0)),
        ("terms", json!("")),
        ("code", json!("bad/")),
    ] {
        let mut d = terms();
        d[key] = val;
        call(&a, &t, PUBLISH, publish(d, &Value::Null, "invalid"), 422).await;
    }
    for (k, v) in [
        ("label", json!("excluded")),
        ("limit", json!(-1)),
        ("discount_bps", json!(10001)),
        ("codes", json!(["half"])),
        ("codes", json!(["X", "x"])),
        ("codes", json!([])),
    ] {
        let mut d = terms();
        d["groups"][0][k] = v;
        call(&a, &t, PUBLISH, publish(d, &Value::Null, "invalid"), 422).await;
    }
    let p = setup(&a, &t).await;
    for role in ["read_only", "billing", "clinician", "receptionist"] {
        let staff = demo_staff(&a, &t, role).await;
        call(&a, &staff, PUBLISH, publish(terms(), &p, "new"), 403).await;
        let can = matches!(role, "billing" | "read_only");
        call(
            &a,
            &staff,
            TEST,
            trial(&p, &[("REVIEW", 3500)]),
            if can { 200 } else { 403 },
        )
        .await;
        assert_eq!(
            state(&a, &staff).await["membership_plans"]
                .as_array()
                .unwrap()
                .len(),
            usize::from(can)
        );
    }
}
