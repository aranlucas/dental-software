use super::*;
const SEARCH: &str = "/api/activity/search";
fn query(filters: Value) -> Value {
    json!({"filters":filters,"order":"newest","offset":0,"limit":50})
}
async fn search(a: &Router, t: &str, input: Value, code: u16) -> Value {
    let (s, r) = authenticated_request(a, t, "POST", SEARCH, input).await;
    assert_eq!(s, code, "{r}");
    r
}
#[tokio::test]
async fn activity_new_and_legacy_records_are_append_only_and_resolve_only_the_exact_record() {
    let db = storage::reference(5).unwrap_or_else(|e| panic!("{}", e.1));
    db.execute("INSERT INTO records(id,kind,data) VALUES(1,'patients','{\"id\":1,\"name\":\"Historical\"}'),(2,'ledger','{\"id\":2,\"patient_id\":1,\"amount_cents\":150}')",[]).unwrap();
    db.execute("INSERT INTO audit(action,entity,entity_id,created_at) VALUES('create','ledger',2,'2025-04-12T10:00:00+00:00'),('create','staff',2,'2025-04-12T12:30:00+00:00')",[]).unwrap();
    init(&db).unwrap_or_else(|e| panic!("{}", e.1));
    for (k, p) in [("ledger", Some(1)), ("staff", None)] {
        let resolved: Option<i64> = db
            .query_row("SELECT patient_id FROM audit WHERE entity=?", [k], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(resolved, p);
    }
    assert!(
        db.execute("UPDATE audit SET actor_name='other'", [])
            .is_err()
    );
    assert!(db.execute("DELETE FROM audit", []).is_err());
    init(&db).unwrap_or_else(|e| panic!("{}", e.1));
    assert_eq!(
        db.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        2
    );
}
#[tokio::test]
async fn activity_preserves_actor_role_station_and_record_ids_without_exposing_payloads() {
    let (a, admin, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &admin, "receptionist").await;
    let reader = demo_staff(&a, &admin, "read_only").await;
    let worker = json!({"station":"Reception 3"});
    assert_eq!(
        authenticated_request(&a, &desk, "POST", "/api/access/label", worker)
            .await
            .0,
        200
    );
    let (s, task) = authenticated_request(
        &a,
        &desk,
        "POST",
        "/api/tasks",
        json!({"title":"NOT IN THE AUDIT TRAIL","patient_id":4}),
    )
    .await;
    assert_eq!(s, 201, "{task}");
    for t in [&reader, &desk] {
        search(&a, t, query(json!({})), 403).await;
    }
    let date = Local::now().date_naive();
    let q = query(
        json!({"patient_id":4,"station":"Reception 3","start":date,"end":date,"actor_role":"receptionist","entity":"tasks","action":"create"}),
    );
    let v = search(&a, &admin, q, 200).await;
    assert_eq!(v["total"], 1);
    assert_eq!(v["patients"], 1);
    let row = &v["rows"][0];
    assert_eq!(row["actor_name"], "receptionist");
    assert_eq!(row["patient_name"], "Jamie Chen");
    assert_eq!(row["entity_id"], task["id"]);
    for value in [
        admin.as_str(),
        desk.as_str(),
        "password_hash",
        "token_hash",
        "NOT IN THE AUDIT TRAIL",
    ] {
        assert!(!v.to_string().contains(value))
    }
    let rejected = search(
        &a,
        &admin,
        query(json!({"group":"staff","entity":"access_denied"})),
        200,
    )
    .await;
    assert_eq!(rejected["total"], 2);
    let state = super::migration::state(&a, &reader).await;
    assert_eq!(state["audit"], json!([]));
}
#[tokio::test]
async fn activity_pages_and_exports_remain_consistent_across_new_writes_and_malformed_filters_fail()
{
    let (a, t, _) = demo_with_admin().await;
    let mut q = query(json!({}));
    q["limit"] = json!(3);
    let v = search(&a, &t, q.clone(), 200).await;
    assert_eq!(v["rows"].as_array().unwrap().len(), 3);
    q["as_of"] = v["as_of"].clone();
    q["offset"] = json!(3);
    let page = search(&a, &t, q.clone(), 200).await;
    assert_eq!(page["total"], v["total"]);
    assert!(v["rows"][2]["id"].as_i64().unwrap() > page["rows"][0]["id"].as_i64().unwrap());
    q["offset"] = json!(0);
    q["export"] = json!(true);
    let export = search(&a, &t, q.clone(), 200).await;
    assert_eq!(export["rows"][3], page["rows"][0]);
    assert_eq!(export["total"], v["total"]);
    assert_eq!(
        export["rows"].as_array().unwrap().len() as i64,
        integer(&v, "total").unwrap_or_default()
    );
    let current = search(&a, &t, query(json!({})), 200).await;
    assert_eq!(current["rows"][0]["action"], "export_history");
    q["as_of"] = json!(9999999);
    search(&a, &t, q, 422).await;
    for bad in [
        json!({"actor_id":-99}),
        json!({"from":"2023"}),
        json!({"group":"unknown"}),
        json!({"end":"2024-02-30"}),
        json!({"start":"2025-06-05","end":"2025-05-22"}),
    ] {
        search(&a, &t, query(bad), 422).await;
    }
    let empty = search(&a, &t, query(json!({"station":"None recorded"})), 200).await;
    assert_eq!(empty["total"], 0);
}
#[tokio::test]
async fn activity_tracks_clinical_prints_account_document_and_section_reads_separately_from_record_changes()
 {
    let (a, t, _) = demo_with_admin().await;
    let (_,doc)=authenticated_request(&a,&t,"POST","/api/documents",json!({"patient_id":1,"name":"Example.pdf","media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.4\nFictional record")})).await;
    let _ = download(&a, &t, &format!("/api/documents/{}/file", doc["id"])).await;
    for route in [
        "clinical-history",
        "clinical-history/print",
        "account",
        "family",
        "appointment-history",
    ] {
        let (s, _) = authenticated_request(
            &a,
            &t,
            "GET",
            &format!("/api/patients/1/{route}"),
            Value::Null,
        )
        .await;
        assert_eq!(s, 200, "{route}");
    }
    let send = |v| authenticated_request(&a, &t, "POST", "/api/activity/section", v);
    assert_eq!(send(json!({"patient_id":1,"section":"Chart"})).await.0, 200);
    assert_eq!(
        send(json!({"patient_id":1,"section":"Chart","actor_id":22}))
            .await
            .0,
        422
    );
    let view = search(&a, &t, query(json!({"group":"reads","patient_id":1})), 200).await;
    assert_eq!(view["total"], 7, "{view}");
    for action in [
        "read_history",
        "prepare_history_print",
        "read_account",
        "read_family",
        "read_visits",
        "open_document",
        "view_chart",
    ] {
        assert!(
            view["rows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["action"] == action)
        );
    }
    assert!(!view.to_string().contains("Example.pdf"));
}
