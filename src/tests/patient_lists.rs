use super::migration::state;
use super::*;
fn scope(f: Value, cols: &[&str]) -> Value {
    json!({"filters":f,"columns":cols,"sort":"name","descending":false})
}
async fn call(a: &Router, t: &str, op: &str, v: Value, code: u16) -> Value {
    let (s, r) = authenticated_request(a, t, "POST", &format!("/api/patient-lists/{op}"), v).await;
    assert_eq!(s, code, "{r}");
    r
}
#[tokio::test]
async fn patient_lists_use_current_roles_for_fields_criteria_and_personal_saved_views() {
    let (a, admin, _) = demo_with_admin().await;
    let reception = demo_staff(&a, &admin, "receptionist").await;
    let billing = demo_staff(&a, &admin, "billing").await;
    let doctor = demo_staff(&a, &admin, "clinician").await;
    let reader = demo_staff(&a, &admin, "read_only").await;
    let services = scope(
        json!({"code":"DEMO-EXAM","service":"planned"}),
        &["name", "planned"],
    );
    let finance = scope(json!({"balance_min":0}), &["name", "coverage", "balance"]);
    for t in [&reception, &doctor] {
        call(&a, t, "run", finance.clone(), 403).await;
        call(
            &a,
            t,
            "run",
            scope(json!({"balance_max":0}), &["name"]),
            403,
        )
        .await;
    }
    for t in [&reception, &billing] {
        call(&a, t, "run", services.clone(), 403).await;
        call(
            &a,
            t,
            "run",
            scope(json!({"service":"completed"}), &["name"]),
            403,
        )
        .await;
    }
    let safe = call(
        &a,
        &reception,
        "run",
        scope(json!({"status":"active"}), &["name", "phone"]),
        200,
    )
    .await;
    assert_eq!(safe["total"], 4);
    for r in safe["rows"].as_array().unwrap() {
        assert_eq!(r.as_object().unwrap().len(), 4);
        assert!(r.get("email").is_none());
    }
    let view = call(
        &a,
        &doctor,
        "save",
        json!({"scope":services,"name":"Current planned care"}),
        201,
    )
    .await;
    assert_eq!(
        call(&a, &doctor, "run", view["scope"].clone(), 200).await["total"],
        4
    );
    assert_eq!(
        state(&a, &doctor).await["patient_list_views"][0]["id"],
        view["id"]
    );
    assert_eq!(state(&a, &admin).await["patient_list_views"], json!([]));
    call(
        &a,
        &reader,
        "save",
        json!({"scope":finance,"name":"My list"}),
        403,
    )
    .await;
    call(&a, &reader, "run", finance, 200).await;
    call(&a, &admin, "archive", json!({"id":view["id"]}), 403).await;
    call(&a, &doctor, "archive", json!({"id":view["id"]}), 200).await;
    assert_eq!(state(&a, &doctor).await["patient_list_views"], json!([]));
}
#[tokio::test]
async fn patient_lists_filter_each_date_and_service_on_the_same_record() {
    let (a, t, db) = demo_with_admin().await;
    let today = Local::now().date_naive();
    let last = today - chrono::Duration::days(84);
    let next = today + chrono::Duration::days(7);
    {
        let c = db.lock().unwrap();
        let mut visit = record(&c, "appointments", 2).unwrap_or_else(|e| panic!("{}", e.1));
        visit["status"] = json!("completed");
        visit["start"] = json!(format!("{last}T09:00"));
        visit["end"] = json!(format!("{last}T09:30"));
        save(&c, "appointments", 2, &visit).unwrap_or_else(|e| panic!("{}", e.1));
        for (kind, item) in [
            (
                "appointments",
                json!({"patient_id":1,"start":format!("{next}T10:30"),"end":format!("{next}T11:00"),"reason":"Return"}),
            ),
            (
                "procedures",
                json!({"patient_id":1,"code":"OTHER","description":"Fictional care","status":"accepted","fee_cents":12000}),
            ),
            (
                "recalls",
                json!({"patient_id":1,"kind":"Recall","due_date":last}),
            ),
            (
                "ledger",
                json!({"patient_id":1,"kind":"charge","description":"Service","amount_cents":12605}),
            ),
            (
                "ledger",
                json!({"patient_id":1,"kind":"payment","description":"Payment","amount_cents":6000}),
            ),
        ] {
            insert(&c, kind, item).unwrap_or_else(|e| panic!("{kind} {}", e.1));
        }
    }
    let mut filters = json!({"status":"active","birthday":4,"first_from":last,"last_to":last,"next_from":next,"next_to":next,"recall":"overdue","code":"DEMO-exam","service":"planned","balance_min":6605,"balance_max":6605});
    let query = scope(
        filters.clone(),
        &[
            "name", "last", "next", "recall", "balance", "planned", "accepted", "age", "site",
        ],
    );
    let result = call(&a, &t, "run", query, 200).await;
    assert_eq!(result["total"], 1);
    let r = &result["rows"][0];
    assert_eq!(r["name"], "Alex Rivera");
    assert_eq!(r["last"], last.to_string());
    assert_eq!(r["next"], next.to_string());
    assert_eq!(r["balance"], 6605);
    assert_eq!(r["accepted"], 1);
    assert_eq!(
        r["age"],
        today
            .years_since(NaiveDate::from_ymd_opt(1990, 4, 12).unwrap())
            .unwrap()
    );
    filters["service"] = json!("accepted");
    assert_eq!(
        call(&a, &t, "run", scope(filters, &["name"]), 200).await["total"],
        0
    );
    for invalid in [
        json!({"birthday":0}),
        json!({"last_from":"2026-02-01","last_to":"2025-03-19"}),
        json!({"contact":"missing"}),
        json!({"age_min":10,"age_max":7}),
    ] {
        call(&a, &t, "run", scope(invalid, &["name"]), 422).await;
    }
}
#[tokio::test]
async fn patient_lists_recheck_follow_up_batches_avoid_open_duplicates_and_never_send_messages() {
    let (a, t, _) = demo_with_admin().await;
    let view = scope(json!({"search":"Rivera"}), &["name", "text"]);
    let result = call(&a, &t, "run", view.clone(), 200).await;
    let mut req = json!({"request_id":"list-follow-up-task-001","due_date":Local::now().date_naive(),"scope":view,"digest":result["digest"],"patient_ids":[1,4],"confirmed":true});
    call(&a, &t, "tasks", req.clone(), 422).await;
    assert_eq!(state(&a, &t).await["tasks"].as_array().unwrap().len(), 1);
    req["patient_ids"] = json!([1]);
    let saved = call(&a, &t, "tasks", req.clone(), 201).await;
    assert_eq!(saved, call(&a, &t, "tasks", req.clone(), 200).await);
    req["request_id"] = json!("list-follow-up-task-002");
    call(&a, &t, "tasks", req.clone(), 409).await;
    req["digest"] = call(&a, &t, "run", view, 200).await["digest"].clone();
    let repeated = call(&a, &t, "tasks", req, 201).await;
    assert_eq!(repeated["skipped"], json!([1]));
    let result = state(&a, &t).await;
    assert_eq!(result["tasks"].as_array().unwrap().len(), 2);
    assert_eq!(result["tasks"][1]["patient_id"], 1);
    assert_eq!(result["communications"], json!([]));
    assert!(result.get("list_batches").is_none());
}
