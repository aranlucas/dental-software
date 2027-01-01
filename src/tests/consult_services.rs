use super::consults::{API, entry, progress, report, start};
use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
pub(super) fn order(r: &Value, n: i64) -> Value {
    entry(
        r,
        n,
        "request_service",
        json!({"code":"demo-exam","description":"Demonstration examination","tooth":"","surfaces":"","requested_on":date_at(-2),"target_date":date_at(1)}),
    )
}

#[tokio::test]
async fn consult_services_link_only_matching_completed_care_once_without_new_production() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "incoming").await;
    let x = call(&a, &t, API, order(&r, 1), 200).await;
    let detail = json!({"service_id":x["id"],"result":"completed","procedure_id":3});
    let v = entry(&r, 2, "service_result", detail.clone());
    call(&a, &t, API, v.clone(), 409).await;
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    call(&a, &t, "/api/procedures/6/complete", json!({}), 200).await;
    let mut bad = v.clone();
    bad["detail"]["procedure_id"] = json!(6);
    call(&a, &t, API, bad, 422).await;
    let original = state(&a, &t).await;
    let y = call(&a, &t, API, v.clone(), 200).await;
    assert_eq!(y, call(&a, &t, API, v, 200).await);
    assert_eq!(y["detail"]["performed_on"], date_at(0));
    assert!(y["detail"].get("fee_cents").is_none());
    let other = start(&a, &t, "incoming").await;
    let another = call(&a, &t, API, order(&other, 1), 200).await;
    let mut data = detail.clone();
    data["service_id"] = another["id"].clone();
    call(
        &a,
        &t,
        API,
        entry(&other, 2, "service_result", data.clone()),
        409,
    )
    .await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            3,
            "reopen_service",
            json!({"service_id":x["id"],"result_id":y["id"]}),
        ),
        200,
    )
    .await;
    call(&a, &t, API, entry(&other, 2, "service_result", data), 200).await;
    progress(&a, &t, &r, 4, "closed", 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after["procedures"], original["procedures"]);
    assert_eq!(after["ledger"], original["ledger"]);
    assert_eq!(after["referral_reviews"][1], y);
}
#[tokio::test]
async fn consult_services_protect_report_sources_and_unresolved_work_across_status_changes() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "outgoing").await;
    let x = call(&a, &t, API, order(&r, 1), 200).await;
    progress(&a, &t, &r, 2, "cancelled", 409).await;
    let file = call(
        &a,
        &t,
        API,
        entry(&r, 2, "report", report(&Value::Null)),
        200,
    )
    .await;
    let mut data = json!({"service_id":x["id"],"provider":"Fictional partner","performed_on":date_at(-1),"result":"completed","source":"Report from provider","report_id":file["id"]});
    call(
        &a,
        &t,
        API,
        entry(&r, 3, "service_result", data.clone()),
        409,
    )
    .await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            3,
            "review",
            json!({"report_id":file["id"],"disposition":"no_action"}),
        ),
        200,
    )
    .await;
    for n in [-4, 1] {
        data["performed_on"] = date_at(n);
        call(
            &a,
            &t,
            API,
            entry(&r, 4, "service_result", data.clone()),
            422,
        )
        .await;
    }
    data["performed_on"] = date_at(0);
    let result = call(&a, &t, API, entry(&r, 4, "service_result", data), 200).await;
    let remove = json!({"report_id":file["id"]});
    call(&a, &t, API, entry(&r, 5, "withdraw", remove.clone()), 409).await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            5,
            "reopen_service",
            json!({"service_id":x["id"],"result_id":result["id"]}),
        ),
        200,
    )
    .await;
    call(&a, &t, API, entry(&r, 6, "withdraw", remove), 200).await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            7,
            "service_result",
            json!({"service_id":x["id"],"result":"declined"}),
        ),
        200,
    )
    .await;
    progress(&a, &t, &r, 8, "closed", 200).await;
    assert_eq!(state(&a, &t).await["ledger"], json!([]));
}
#[tokio::test]
async fn consult_services_validate_surface_dates_and_actual_service_identity() {
    let (a, t, _) = demo_with_admin().await;
    let r = start(&a, &t, "incoming").await;
    for (k, value) in [
        ("surfaces", json!("M")),
        ("tooth", json!("999")),
        ("requested_on", date_at(1)),
        ("target_date", date_at(-3)),
        ("catalog_version_id", json!(3)),
    ] {
        let mut v = order(&r, 1);
        v["detail"][k] = value;
        call(
            &a,
            &t,
            API,
            v,
            if k == "catalog_version_id" { 404 } else { 422 },
        )
        .await;
    }
    let mut v = order(&r, 1);
    v["detail"]["tooth"] = json!("4");
    v["detail"]["surfaces"] = json!("mo");
    let x = call(&a, &t, API, v, 200).await;
    assert_eq!(x["detail"]["surfaces"], "MO");
    call(&a, &t, "/api/procedures/3/complete", json!({}), 200).await;
    call(
        &a,
        &t,
        API,
        entry(
            &r,
            2,
            "service_result",
            json!({"service_id":x["id"],"result":"completed","procedure_id":3}),
        ),
        409,
    )
    .await;
}
