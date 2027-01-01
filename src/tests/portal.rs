use super::*;

async fn issue(app: &Router, admin: &str, pid: i64, ids: Value, offer: Value) -> Value {
    let (status, out) = authenticated_request(
        app,
        admin,
        "POST",
        "/api/portal/issue",
        json!({"patient_id":pid,"form_ids":ids,"offer":offer,"show_balance":true}),
    )
    .await;
    assert_eq!(status, 200, "{out}");
    json!({"pass":out["pass"]})
}
pub(super) async fn enter(app: &Router, pass: Value) -> (String, Value) {
    let (status, v) = request(app, "POST", "/api/portal/enter", pass).await;
    assert_eq!(status, 200, "{v}");
    (v["token"].as_str().unwrap().to_owned(), v["view"].clone())
}
pub(super) async fn act(app: &Router, token: &str, body: Value, status: u16) -> Value {
    let (s, v) =
        authenticated_request(app, token, "POST", "/api/portal/action", body.clone()).await;
    assert_eq!(s, status, "{body} => {v}");
    v
}
#[tokio::test]
async fn pass_exchange_expiry_replacement_logout_and_staff_access_are_independent() {
    let (app, admin, db) = demo_with_admin().await;
    let pass = issue(&app, &admin, 1, json!([]), json!(null)).await;
    let (token, view) = enter(&app, pass.clone()).await;
    assert_ne!(token, pass["pass"]);
    for private in [
        "Jamie Chen",
        "penicillin",
        "demo0@example.com",
        "appointment_id",
        "Room 1",
        "New patient examination",
    ] {
        assert!(!view.to_string().contains(private), "{private} {view}");
    }
    assert_eq!(view["visits"].as_array().unwrap().len(), 1);
    assert_eq!(
        request(&app, "POST", "/api/portal/enter", pass).await.0,
        401
    );
    assert_eq!(
        authenticated_request(&app, &token, "GET", "/api/state", json!(null))
            .await
            .0,
        401
    );
    assert_eq!(
        authenticated_request(&app, &token, "POST", "/api/portal/issue", json!({}))
            .await
            .0,
        401
    );
    let refresh = json!({"action":"refresh"});
    act(&app, &admin, refresh.clone(), 401).await;
    let p2 = issue(&app, &admin, 1, json!([]), json!(null)).await;
    act(&app, &token, refresh.clone(), 401).await;
    let (t2, _) = enter(&app, p2).await;
    act(&app, &t2, json!({"action":"exit"}), 200).await;
    act(&app, &t2, refresh.clone(), 401).await;
    let (t3, _) = enter(&app, issue(&app, &admin, 1, json!([]), json!(null)).await).await;
    db.lock()
        .unwrap()
        .execute("UPDATE temp.patient_access SET expires=0", [])
        .unwrap();
    act(&app, &t3, refresh.clone(), 401).await;
    let (t4, _) = enter(&app, issue(&app, &admin, 1, json!([]), json!(null)).await).await;
    assert_eq!(
        authenticated_request(
            &app,
            &admin,
            "POST",
            "/api/portal/revoke",
            json!({"patient_id":1})
        )
        .await
        .0,
        200
    );
    act(&app, &t4, refresh, 401).await;
    let (_, s) = authenticated_request(&app, &admin, "GET", "/api/state", json!(null)).await;
    assert!(!s.to_string().contains(&token));
    assert!(
        s["audit"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["actor_name"] == "Patient portal #1")
    );
}
#[tokio::test]
async fn a_patient_can_only_change_own_visit_and_book_one_open_slot() {
    let (app, admin, _) = demo_with_admin().await;
    let day = Local::now().date_naive() + chrono::Duration::days(3);
    let offer = json!({"start":format!("{day}T09:00"),"provider":"Dr. Morgan","operatory":"Room 2","reason":"Review visit","duration":30,"count":2});
    let (token, view) = enter(&app, issue(&app, &admin, 1, json!([]), offer.clone()).await).await;
    let (second, other) = enter(&app, issue(&app, &admin, 4, json!([]), offer).await).await;
    let visit = &view["visits"][0];
    let other_visit = &other["visits"][0];
    for kind in ["confirm", "arrive"] {
        for item in [other_visit, visit] {
            let change = json!({"action":kind,"id":item["id"],"start":item["start"],"revision":0});
            if item == visit {
                act(&app, &token, change.clone(), 200).await;
            }
            act(&app, &token, change, 409).await;
        }
    }
    let mut booking = json!({"action":"book","index":0,"start":view["offers"][0]["start"]});
    let booked = act(&app, &token, booking.clone(), 200).await;
    assert_eq!(booked["offers"], json!([]));
    assert_eq!(booked["visits"][1]["confirmed"], true);
    act(&app, &token, booking.clone(), 409).await;
    act(&app, &second, booking.clone(), 409).await;
    let left = act(&app, &second, json!({"action":"refresh"}), 200).await;
    assert_eq!(left["offers"].as_array().unwrap().len(), 1);
    assert_eq!(left["offers"][0]["index"], 1);
    booking["index"] = json!(1);
    booking["start"] = left["offers"][0]["start"].clone();
    act(&app, &second, booking, 200).await;
    let (_, s) = authenticated_request(&app, &admin, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["appointments"].as_array().unwrap().len(), 6);
    for kind in ["attendance_events", "confirmation_events"] {
        assert_eq!(s[kind].as_array().unwrap().len(), 1);
        assert_eq!(s[kind][0]["actor"]["role"], "patient_portal");
    }
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn only_released_forms_are_signed_and_portal_traffic_stays_separate_from_staff_notes() {
    let (app, admin, _) = demo_with_admin().await;
    let (_,t)=authenticated_request(&app,&admin,"POST","/api/form-templates/create",json!({"title":"Visit preference","kind":"intake","body":"Fictional intake","fields":[{"type":"text","key":"contact","label":"Best way to reach you","required":true}]})).await;
    let mut ids = vec![];
    for pid in [1, 1, 4] {
        let (_, f) = authenticated_request(
            &app,
            &admin,
            "POST",
            "/api/patient-forms/create",
            json!({"patient_id":pid,"template_id":t["id"]}),
        )
        .await;
        ids.push(f["id"].clone());
    }
    let (status, _) = authenticated_request(
        &app,
        &admin,
        "POST",
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":[ids[2]],"show_balance":false}),
    )
    .await;
    assert_eq!(status, 422);
    let (token, view) = enter(
        &app,
        issue(&app, &admin, 1, json!([ids[0]]), json!(null)).await,
    )
    .await;
    assert_eq!(view["forms"].as_array().unwrap().len(), 1);
    let mut sign = json!({"action":"sign","answers":{"contact":"Phone"},"signer_name":"Alex Rivera","signer_role":"patient","acknowledged":true,"signature_method":"typed","strokes":[]});
    for id in &ids[1..] {
        sign["id"] = id.clone();
        act(&app, &token, sign.clone(), 422).await;
    }
    sign["id"] = ids[0].clone();
    sign["acknowledged"] = json!(false);
    act(&app, &token, sign.clone(), 422).await;
    sign["acknowledged"] = json!(true);
    let after = act(&app, &token, sign.clone(), 200).await;
    assert_eq!(after["forms"], json!([]));
    act(&app, &token, sign, 409).await;
    let (s, export) = authenticated_request(
        &app,
        &admin,
        "GET",
        &format!("/api/patient-forms/{}/export", ids[0]),
        json!(null),
    )
    .await;
    assert_eq!(s, 200, "{export}");
    assert_eq!(export["valid"], true);
    assert_eq!(export["form"]["captured_actor"]["role"], "patient_portal");
    assert_eq!(export["form"]["answers"]["contact"], "Phone");
    let (_,m)=authenticated_request(&app,&admin,"POST","/api/team/contacts",json!({"patient_id":1,"direction":"inbound","channel":"phone","subject":"Private","body":"Handle internally","outcome":"received"})).await;
    assert_eq!(m["subject"], "Private");
    for (pid, subject) in [(1, "Welcome"), (4, "Other patient")] {
        let (s, _) = authenticated_request(
            &app,
            &admin,
            "POST",
            "/api/portal/reply",
            json!({"patient_id":pid,"subject":subject,"body":"Hello","publish":true}),
        )
        .await;
        assert_eq!(s, 200);
    }
    let view = act(
        &app,
        &token,
        json!({"action":"message","subject":"Visit request","body":"Please call me"}),
        200,
    )
    .await;
    assert_eq!(view["messages"].as_array().unwrap().len(), 2);
    assert_eq!(view["messages"][0]["subject"], "Welcome");
    let (_, s) = authenticated_request(&app, &admin, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["communications"][3]["task_id"], s["tasks"][1]["id"]);
}
#[tokio::test]
async fn front_desk_cannot_share_forms_or_balances_and_issuer_inactivation_ends_access() {
    let (app, admin, db) = demo_with_admin().await;
    let login = json!({"username":"desk","display_name":"Front Desk","role":"receptionist","password":"Fictional-only-passphrase-911!"});
    let (_, staff) = authenticated_request(&app, &admin, "POST", "/api/staff", login.clone()).await;
    let (_, l) = request(&app, "POST", "/api/auth/login", login).await;
    let desk = l["token"].as_str().unwrap();
    for (ids, balance, status) in [
        (json!([1]), false, 403),
        (json!([]), true, 403),
        (json!([]), false, 200),
    ] {
        let (s, v) = authenticated_request(
            &app,
            desk,
            "POST",
            "/api/portal/issue",
            json!({"patient_id":1,"form_ids":ids,"show_balance":balance}),
        )
        .await;
        assert_eq!(s, status, "{v}");
        if s == 200 {
            let (token, view) = enter(&app, json!({"pass":v["pass"]})).await;
            assert!(view["billing"].is_null());
            db.lock()
                .unwrap()
                .execute(
                    "UPDATE staff SET active=0 WHERE id=?",
                    [staff["id"].as_i64().unwrap()],
                )
                .unwrap();
            act(&app, &token, json!({"action":"refresh"}), 401).await;
        }
    }
}
#[tokio::test]
async fn treatment_decision_requires_an_explicit_current_release_and_never_posts_a_charge() {
    let (app, admin, _) = demo_with_admin().await;
    let (s,case)=authenticated_request(&app,&admin,"POST","/api/care/cases",json!({"patient_id":1,"name":"Routine exam","follow_up":"2030-01-12","options":[{"name":"Single visit","notes":"For the team only","insurance_cents":4500,"lines":[{"procedure_id":3,"phase":1,"fee_cents":8500}]}]})).await;
    assert_eq!(s, 201, "{case}");
    let decision = json!({"action":"decision","id":case["id"],"revision":1,"status":"accepted","option_index":0,"signer":"Alex Rivera","attest":true});
    let (first, view) = enter(&app, issue(&app, &admin, 1, json!([]), json!(null)).await).await;
    assert!(view["treatment"].is_null());
    act(&app, &first, decision.clone(), 409).await;
    let grant = json!({"patient_id":1,"form_ids":[],"show_balance":false,"case_id":case["id"],"case_revision":1});
    let (_, pass) =
        authenticated_request(&app, &admin, "POST", "/api/portal/issue", grant.clone()).await;
    let (token, view) = enter(&app, json!({"pass":pass["pass"]})).await;
    assert_eq!(view["treatment"]["options"][0]["total_cents"], 8500);
    assert!(!view.to_string().contains("For the team only"));
    let mut invalid = decision.clone();
    invalid["attest"] = json!(false);
    act(&app, &token, invalid, 422).await;
    let after = act(&app, &token, decision.clone(), 200).await;
    assert!(after["treatment"].is_null());
    act(&app, &token, decision, 409).await;
    assert_eq!(
        authenticated_request(&app, &admin, "POST", "/api/portal/issue", grant)
            .await
            .0,
        409
    );
    let (_, s) = authenticated_request(&app, &admin, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["procedures"][0]["status"], "accepted");
    assert_eq!(
        s["treatment_cases"][0]["events"][0]["recorded_by"]["role"],
        "patient_portal"
    );
    assert_eq!(s["ledger"], json!([]));
}
#[tokio::test]
async fn changed_location_details_retire_an_open_booking_offer() {
    let (app, admin, _) = demo_with_admin().await;
    let site = json!({"name":"East Office","code":"EAST","address":"Example Way","directions":"Side entrance","active":true});
    let (s, location) =
        authenticated_request(&app, &admin, "POST", "/api/office/sites", site.clone()).await;
    assert_eq!(s, 201);
    let day = Local::now().date_naive().succ_opt().unwrap();
    let placement = json!({"room":"Room 1","site_id":location["id"],"effective":Local::now().date_naive(),"reason":"Internal comments"});
    assert_eq!(
        authenticated_request(&app, &admin, "POST", "/api/office/rooms", placement)
            .await
            .0,
        201
    );
    let offer = json!({"start":format!("{day}T09:00"),"provider":"Dr. Morgan","operatory":"Room 1","reason":"Review","duration":30,"count":1});
    let (token, view) = enter(&app, issue(&app, &admin, 1, json!([]), offer).await).await;
    assert_eq!(view["offers"][0]["location"]["name"], "East Office");
    assert_eq!(view["visits"][0]["location"]["directions"], "Side entrance");
    assert!(!view.to_string().contains("Internal comments"));
    let mut edit = site;
    edit["id"] = location["id"].clone();
    edit["revision"] = json!(1);
    edit["address"] = json!("New address");
    assert_eq!(
        authenticated_request(&app, &admin, "POST", "/api/office/sites", edit)
            .await
            .0,
        200
    );
    act(
        &app,
        &token,
        json!({"action":"book","index":0,"start":view["offers"][0]["start"]}),
        409,
    )
    .await;
}
