use super::*;
async fn call(app: &Router, t: &str, path: &str, v: Value, expected: u16) -> Value {
    let (s, r) =
        authenticated_request(app, t, if v.is_null() { "GET" } else { "POST" }, path, v).await;
    assert_eq!(s, expected, "{path} {r}");
    r
}
const VIEWS: &str = "/api/insights/views";
const GOALS: &str = "/api/insights/goals";
const ARCHIVE: &str = "/api/insights/archive";
#[tokio::test]
async fn report_shortcuts_are_owner_only_and_goals_are_versioned_by_scope() {
    let (app, t, _) = demo_with_admin().await;
    let billing = demo_staff(&app, &t, "billing").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let view = json!({"name":"Monthly","range":"month","from":"2026-04-01","to":"2026-04-30","metric":"first","grouping":"auto","compare":"prior","provider":"Dr. Morgan"});
    let mut goal = json!({"month":"2026-04-01","provider":"Dr. Morgan","production_cents":250_000,"collections_cents":185_000,"completed":60});
    call(&app, &desk, GOALS, goal.clone(), 403).await;
    call(&app, &billing, GOALS, goal.clone(), 403).await;
    call(&app, &desk, VIEWS, view.clone(), 403).await;
    let own = call(&app, &billing, VIEWS, view.clone(), 201).await;
    call(&app, &billing, VIEWS, view.clone(), 409).await;
    let admin = call(&app, &t, VIEWS, view.clone(), 201).await;
    let first = call(&app, &t, GOALS, goal.clone(), 201).await;
    goal["completed"] = json!(65);
    call(&app, &t, GOALS, goal.clone(), 409).await;
    goal["last_id"] = first["id"].clone();
    call(&app, &t, GOALS, goal.clone(), 422).await;
    goal["note"] = json!("Added another shift");
    let second = call(&app, &t, GOALS, goal.clone(), 201).await;
    let privates = call(&app, &desk, "/api/state", Value::Null, 200).await;
    assert!(privates.get("report_views").is_none());
    assert_eq!(privates["performance_goals"], json!([]));
    let items = call(&app, &billing, "/api/state", Value::Null, 200).await;
    assert_eq!(items["performance_goals"], json!([first, second]));
    assert_eq!(items["report_views"], json!([own]));
    assert_eq!(
        call(&app, &t, "/api/state", Value::Null, 200).await["report_views"],
        json!([admin])
    );
    let key = json!({"id":own["id"]});
    call(&app, &t, ARCHIVE, key.clone(), 403).await;
    call(&app, &billing, ARCHIVE, key.clone(), 200).await;
    call(&app, &billing, ARCHIVE, key, 409).await;
    assert_eq!(
        call(&app, &billing, "/api/state", Value::Null, 200).await["report_views"],
        json!([])
    );
    assert_ne!(
        authenticated_request(&app, &t, "POST", "/api/performance_goals", goal)
            .await
            .0,
        201
    );
}
#[tokio::test]
async fn capacity_combines_weekly_windows_and_overlaps_and_subtracts_blocks_and_visits() {
    let (app, t, db) = demo_with_admin().await;
    let day = "2099-01-01";
    let weekly = json!({"provider":"Dr A","operatory":"Room X","kind":"working","status":"active","reason":"Office hours","date_from":day,"date_to":"2099-01-08","weekdays":[4],"interval_weeks":1,"start_time":"09:00","end_time":"12:00","excluded_dates":["2099-01-08"],"revision":1});
    {
        let c = db.lock().unwrap();
        // Seed overlapping imported working windows and a visit crossing the
        // reporting boundary without requiring the online booker to accept them.
        let add = |kind: &str, mut v: Value| {
            v["operatory"] = json!("Room X");
            c.execute(
                "INSERT INTO records(kind,data) VALUES(?,?)",
                params![kind, v.to_string()],
            )
            .unwrap();
        };
        add("recurring_schedules", weekly);
        for (a, b, kind) in [
            ("10:00", "13:00", "working"),
            ("11:00", "11:30", "block"),
            ("11:20", "11:45", "block"),
        ] {
            add(
                "schedules",
                json!({"provider":"Dr B","kind":kind,"start":format!("{day}T{a}"),"end":format!("{day}T{b}")}),
            );
        }
        for (a, b, status) in [
            ("2098-12-31T23:59", "2099-01-01T00:10", "completed"),
            ("2099-01-01T09:15", "2099-01-01T10:00", "scheduled"),
            ("2099-01-01T10:00", "2099-01-01T11:00", "broken"),
            ("2099-01-01T12:45", "2099-01-01T13:30", "scheduled"),
        ] {
            add(
                "appointments",
                json!({"start":a,"end":b,"provider":"Dr A","patient_id":1,"status":status}),
            );
        }
    }
    let q = call(
        &app,
        &t,
        "/api/insights/capacity?from=2099-01-01&to=2099-01-08",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(q["rows"].as_array().unwrap().len(), 1);
    let r = &q["rows"][0];
    assert_eq!(r["open"], 195 * 60);
    assert_eq!(r["blocked"], 45 * 60);
    assert_eq!(r["booked"], 100 * 60);
    assert_eq!(r["used"], 60 * 60);
    assert_eq!(r["outside"], 40 * 60);
    assert_eq!(r["openings"].as_array().unwrap().len(), 3);
    assert_eq!(r["openings"][1]["seconds"], 3600);
    assert!(r.get("patient_id").is_none());
    call(
        &app,
        &t,
        "/api/insights/capacity?from=2099-01-01&to=2100-01-02",
        Value::Null,
        422,
    )
    .await;
    call(
        &app,
        &t,
        "/api/insights/capacity?from=2028-01-01&to=2027-01-01",
        Value::Null,
        422,
    )
    .await;
}
/// Installing the calendar directory must preserve a provider recorded only on
/// planned services. Otherwise completing those services can fail on the charge.
#[tokio::test]
async fn catalog_review_protects_historical_and_unbooked_provider_names() {
    let (app, token, _) = demo_with_admin().await;
    let p=call(&app,&token,"/api/procedures",json!({"patient_id":1,"description":"Demo service","provider":"Dr. Lake","code":"LOCAL","fee_cents":3450}),201).await;
    let mut catalog =
        json!({"providers":["Dr. Morgan"],"rooms":["Room 1","Room 2"],"confirm":true});
    call(&app, &token, "/api/office/catalog", catalog.clone(), 409).await;
    catalog["providers"] = json!(["Dr. Morgan", "Dr. Lake"]);
    call(&app, &token, "/api/office/catalog", catalog, 201).await;
    call(
        &app,
        &token,
        &format!("/api/procedures/{}/complete", p["id"]),
        json!({}),
        200,
    )
    .await;
    let s = call(&app, &token, "/api/state", Value::Null, 200).await;
    assert_eq!(s["ledger"][0]["provider"], "Dr. Lake");
}
