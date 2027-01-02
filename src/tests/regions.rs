use super::home_offices::office;
use super::implants::state;
use super::ortho::call;
use super::*;
const SAVE: &str = "/api/insights/regions";
fn member(s: &Value) -> Value {
    json!({"id":s["id"],"revision":s["revision"]})
}
fn draft(sites: Vec<Value>, suffix: &str) -> Value {
    json!({"offices":sites,"request_id":format!("office-region-request-{suffix}"),"confirm":true,"name":"City locations","active":true})
}
async fn save(a: &Router, t: &str, v: &Value) -> Value {
    let row = call(a, t, SAVE, v.clone(), 201).await;
    assert_eq!(row, call(a, t, SAVE, v.clone(), 200).await);
    row
}
#[tokio::test]
async fn regions_are_reporting_scopes_only_preserve_prior_membership_and_recheck_renamed_offices() {
    let (a, t, _) = demo_with_admin().await;
    let west = office(&a, &t, "WEST").await;
    let north = office(&a, &t, "NORTH").await;
    let inactive = draft(vec![], "empty");
    call(&a, &t, SAVE, inactive, 422).await;
    call(
        &a,
        &t,
        SAVE,
        draft(vec![member(&north), member(&north)], "twice"),
        422,
    )
    .await;
    let initial = draft(vec![member(&west), member(&north)], "first");
    let one = save(&a, &t, &initial).await;
    assert_eq!(one["offices"][0]["name"], west["name"]);
    let mut d = draft(vec![member(&west)], "revise");
    d["name"] = json!("CITY LOCATIONS");
    call(&a, &t, SAVE, d.clone(), 409).await;
    d["previous_id"] = one["id"].clone();
    let edited=call(&a,&t,"/api/office/sites",json!({"id":west["id"],"revision":west["revision"],"name":"Fictional West","active":true,"code":west["code"]}),200).await;
    call(&a, &t, SAVE, d.clone(), 409).await;
    d["offices"] = json!([member(&edited)]);
    let two = save(&a, &t, &d).await;
    assert_eq!(two["region_id"], one["id"]);
    let mut stale = d.clone();
    stale["request_id"] = json!("office-region-stale-01");
    call(&a, &t, SAVE, stale, 409).await;
    let mut archive = json!({"request_id":"office-region-retire-01","confirm":true,"active":false,"name":two["name"],"previous_id":two["id"]});
    archive["offices"] = json!([]);
    call(&a, &t, SAVE, archive.clone(), 422).await;
    archive["offices"] = Value::Null;
    let three = save(&a, &t, &archive).await;
    assert_eq!(three["offices"], two["offices"]);
    assert_eq!(three["region_id"], one["id"]);
    let history = state(&a, &t).await;
    assert_eq!(history["report_regions"], json!([one, two, three]));
    assert_eq!(history["ledger"], json!([]));
    assert_eq!(history["room_placements"], json!([]));
}
#[tokio::test]
async fn regions_limit_setup_to_administrators_and_match_capacity_to_the_signed_in_workspace() {
    let (a, t, _) = demo_with_admin().await;
    let site = office(&a, &t, "CENTRAL").await;
    let d = draft(vec![member(&site)], "access");
    let scope = save(&a, &t, &d).await;
    for role in ["clinician", "read_only", "billing", "receptionist"] {
        let person = demo_staff(&a, &t, role).await;
        call(&a, &person, SAVE, d.clone(), 403).await;
        let data = state(&a, &person).await;
        let expected = if matches!(role, "read_only" | "billing") {
            json!([scope])
        } else {
            json!([])
        };
        assert_eq!(data["report_regions"], expected);
        let result = call(
            &a,
            &person,
            "/api/insights/capacity?from=2024-02-01&to=2024-02-29",
            Value::Null,
            200,
        )
        .await;
        assert_eq!(result["workspace_token"], data["workspace_token"]);
    }
}
