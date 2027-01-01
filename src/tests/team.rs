use super::*;

#[tokio::test]
async fn contact_confirmation_and_callback_are_atomic_and_patient_scoped() {
    let app = test_app();
    let p = patient(&app, "First").await;
    let other = patient(&app, "Second").await;
    let (_, a) = request(
        &app,
        "POST",
        "/api/appointments",
        appointment(p, "Provider", "Room", "09:00", "10:00"),
    )
    .await;
    let contact = json!({"patient_id":p,"appointment_id":a["id"],"confirmation":"confirmed",
         "expected_start":a["start"],"confirmation_revision":0,"direction":"outbound","channel":"phone",
         "subject":"Follow up","outcome":"connected","body":"Fictional response","follow_up":"2026-12-01"});
    for patch in [
        json!({"patient_id":other}),
        json!({"expected_start":"2028-01-01T09:00"}),
        json!({"body":""}),
        json!({"channel":"text"}),
        json!({"assignee_id":999}),
        json!({"recorded_by":"someone else"}),
        json!({"follow_up":"unparseable"}),
        json!({"confirmation_revision":5}),
    ] {
        let mut invalid = contact.clone();
        for (k, v) in patch.as_object().unwrap() {
            invalid[k] = v.clone();
        }
        let (status, msg) = request(&app, "POST", "/api/team/contacts", invalid).await;
        assert!(status.is_client_error(), "{patch} {msg}");
    }
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    for kind in ["confirmation_events", "communications", "tasks", "ledger"] {
        assert_eq!(s[kind], json!([]), "{kind}");
    }
    assert_eq!(s["appointments"][0]["confirmation"], "unconfirmed");
    let (status, saved) = request(&app, "POST", "/api/team/contacts", contact.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{saved}");
    assert_eq!(
        request(&app, "POST", "/api/team/contacts", contact).await.0,
        StatusCode::CONFLICT
    );
    let (_, s) = request(&app, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["communications"].as_array().unwrap().len(), 1);
    assert_eq!(s["tasks"].as_array().unwrap().len(), 1);
    assert_eq!(s["tasks"][0]["id"], saved["task_id"]);
    assert_eq!(s["tasks"][0]["patient_id"], p);
    assert_eq!(s["appointments"][0]["confirmation"], "confirmed");
    assert_eq!(s["confirmation_events"][0]["revision"], 1);
    assert_eq!(s["appointments"][0]["status"], "scheduled");
    assert_eq!(s["ledger"], json!([]));
}

#[tokio::test]
async fn staff_directory_omits_logins_and_task_updates_reject_stale_edits() {
    let app = open_app(std::path::Path::new(":memory:"), true).unwrap();
    let (_,setup)=request(&app,"POST","/api/auth/bootstrap",json!({"username":"admin","display_name":"Admin","password":"Fictional-only-passphrase-901!"})).await;
    let token = setup["token"].as_str().unwrap();
    let (_, initial) = authenticated_request(&app, token, "GET", "/api/state", json!(null)).await;
    assert_eq!(
        initial["team"],
        json!([{"id":1,"name":"Admin","role":"admin"}])
    );
    let task = json!({"title":"Call","patient_id":1,"assignee_id":1,"due_date":"2026-12-01","priority":"urgent"});
    let (status, item) = authenticated_request(&app, token, "POST", "/api/tasks", task).await;
    assert_eq!(status, StatusCode::CREATED, "{item}");
    assert_eq!(item["assignee"]["id"], 1);
    let uri = format!("/api/tasks/{}", item["id"]);
    let edit = json!({"revision":1,"status":"done","comment":"Reached patient","assignee_id":null});
    let (status, updated) = authenticated_request(&app, token, "PUT", &uri, edit.clone()).await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["revision"], 2);
    assert_eq!(updated["events"][0]["before"]["assignee"]["id"], 1);
    assert_eq!(updated["events"][0]["recorded_by"]["id"], 1);
    for invalid in [
        edit,
        json!({"status":"open"}),
        json!({"revision":2,"assignee_id":99}),
        json!({"revision":2,"events":[]}),
        json!({"revision":2,"patient_id":4}),
    ] {
        assert!(
            authenticated_request(&app, token, "PUT", &uri, invalid)
                .await
                .0
                .is_client_error()
        );
    }
    let (_, s) = authenticated_request(&app, token, "GET", "/api/state", json!(null)).await;
    assert_eq!(s["tasks"][1], updated);
    assert_eq!(s["ledger"], json!([]));
}
