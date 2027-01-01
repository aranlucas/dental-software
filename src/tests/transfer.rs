use super::*;
use std::io::{Cursor, Read};
async fn preview(a: &Router, t: &str, v: &Value) -> Value {
    let (s, out) = authenticated_request(a, t, "POST", "/api/transfer/preview", v.clone()).await;
    assert_eq!(s, 200, "{out}");
    out
}
async fn bundle(a: &Router, t: &str, v: Value) -> zip::ZipArchive<Cursor<Vec<u8>>> {
    let review = preview(a, t, &v).await;
    let request = json!({"selection":v,"digest":review["digest"],"confirmed":true});
    let response = a
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/transfer/export")
                .header("authorization", format!("Bearer {t}"))
                .header("content-type", "application/json")
                .body(Body::from(request.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.headers()["content-type"], "application/zip");
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let info: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    assert_eq!(info, review);
    for entry in info["manifest"]["files"].as_array().unwrap() {
        let mut bytes = vec![];
        zip.by_name(entry["path"].as_str().unwrap())
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        assert_eq!(entry["sha256"], sha256_bytes(&bytes));
        assert_eq!(entry["bytes"], bytes.len());
    }
    zip
}
#[tokio::test]
async fn transfer_signed_open_lines_exclude_allocated_amounts_and_retain_old_dates() {
    let (a, t, _) = demo_with_admin().await;
    let mut ids = vec![];
    for (kind, n, p) in [
        ("charge", 6500, 1),
        ("payment", 4700, 1),
        ("payment", 910, 4),
    ] {
        let(s,item)=authenticated_request(&a,&t,"POST","/api/ledger",json!({"patient_id":p,"kind":kind,"amount_cents":n,"description":"Demo entry","service_date":"2021-04-17"})).await;
        assert_eq!(s, 201, "{item}");
        ids.push(item["id"].clone());
    }
    let (s, out) = authenticated_request(
        &a,
        &t,
        "POST",
        "/api/allocations/create",
        json!({"patient_id":1,"charge_id":ids[0],"credit_id":ids[1],"amount_cents":4700}),
    )
    .await;
    assert_eq!(s, 201, "{out}");
    let v = json!({"sections":["balances"]});
    let review = preview(&a, &t, &v).await;
    assert_eq!(
        review["manifest"]["totals"]["account"],
        json!({"debits":1800,"credits":910,"net":890,"lines":2})
    );
    let mut zip = bundle(&a, &t, v).await;
    let mut csv = String::new();
    zip.by_name("conversion/02-openings-0001.csv")
        .unwrap()
        .read_to_string(&mut csv)
        .unwrap();
    assert!(csv.contains("\"2021-04-17\",\"18.00\""));
    assert!(csv.contains("\"-9.10\""));
    assert!(!csv.contains("47.00"));
    assert_eq!(csv.lines().count(), 3);
}
#[tokio::test]
async fn transfer_confirmations_bind_only_the_selected_sections_and_are_admin_only() {
    let (a, t, _) = demo_with_admin().await;
    let selection = json!({"sections":["roster"]});
    let review = preview(&a, &t, &selection).await;
    let mut v = json!({"selection":selection,"digest":review["digest"],"confirmed":true});
    let other = demo_staff(&a, &t, "read_only").await;
    for path in ["export", "preview"] {
        assert_eq!(
            authenticated_request(
                &a,
                &other,
                "POST",
                &format!("/api/transfer/{path}"),
                v.clone()
            )
            .await
            .0,
            403
        );
    }
    for groups in [json!(["staff"]), json!(["roster", "roster"]), json!([])] {
        assert_eq!(
            authenticated_request(
                &a,
                &t,
                "POST",
                "/api/transfer/preview",
                json!({"sections":groups})
            )
            .await
            .0,
            422
        );
    }
    authenticated_request(
        &a,
        &t,
        "POST",
        "/api/notes",
        json!({"patient_id":1,"body":"Review note"}),
    )
    .await;
    assert_eq!(preview(&a, &t, &selection).await, review);
    v["confirmed"] = json!(false);
    assert_eq!(
        authenticated_request(&a, &t, "POST", "/api/transfer/export", v.clone())
            .await
            .0,
        422
    );
    v["confirmed"] = json!(true);
    v["selection"]["sections"] = json!(["roster", "structured"]);
    assert_eq!(
        authenticated_request(&a, &t, "POST", "/api/transfer/export", v.clone())
            .await
            .0,
        409
    );
    v["selection"] = selection;
    authenticated_request(
        &a,
        &t,
        "POST",
        "/api/patients",
        json!({"name":"New patient"}),
    )
    .await;
    assert_eq!(
        authenticated_request(&a, &t, "POST", "/api/transfer/export", v)
            .await
            .0,
        409
    );
}
#[tokio::test]
async fn transfer_structured_data_separates_authentication_and_original_files() {
    let (a, t, _) = demo_with_admin().await;
    let original = b"%PDF-1.4\nPrivate document";
    let content = STANDARD.encode(original);
    let (s,v)=authenticated_request(&a,&t,"POST","/api/documents",json!({"patient_id":1,"name":"Office file","media_type":"application/pdf","content_base64":content})).await;
    assert_eq!(s, 201, "{v}");
    let mut zip = bundle(&a, &t, json!({"sections":["structured"]})).await;
    let mut found = false;
    for n in 0..zip.len() {
        let mut f = zip.by_index(n).unwrap();
        if !f.name().unwrap().ends_with(".jsonl") {
            continue;
        }
        assert!(!matches!(
            f.name().unwrap().as_ref(),
            "structured/staff.jsonl" | "structured/sessions.jsonl" | "structured/audit.jsonl"
        ));
        let mut data = String::new();
        f.read_to_string(&mut data).unwrap();
        assert!(!data.contains(&content) && !data.contains(&t) && !data.contains("password_hash"));
        if f.name().unwrap() == "structured/documents.jsonl" {
            found = true;
            assert!(data.contains("Office file"));
        }
        for line in data.lines() {
            assert!(serde_json::from_str::<Value>(line).unwrap().is_object());
        }
    }
    assert!(found);
}
#[tokio::test]
async fn transfer_rosters_split_at_five_hundred_without_reordering_the_guarantor_after_dependents()
{
    let (a, t, db) = demo_with_admin().await;
    {
        let c = db.lock().unwrap();
        for n in 0..497 {
            insert(&c, "patients", json!({"name":format!("Fictional {n}")}))
                .unwrap_or_else(|e| panic!("{}", e.1));
        }
        let mut dependent = record(&c, "patients", 1).unwrap_or_else(|e| panic!("{}", e.1));
        dependent["guarantor_id"] = json!(4);
        save(&c, "patients", 1, &dependent).unwrap_or_else(|e| panic!("{}", e.1));
    }
    let report = preview(&a, &t, &json!({"sections":["roster"]})).await;
    assert_eq!(report["manifest"]["exceptions"], json!([]));
    let mut zip = bundle(&a, &t, json!({"sections":["roster"]})).await;
    for (part, n) in [(1, 500), (2, 1)] {
        let mut s = String::new();
        zip.by_name(&format!("conversion/01-roster-{part:04}.csv"))
            .unwrap()
            .read_to_string(&mut s)
            .unwrap();
        assert_eq!(s.lines().count(), n + 1);
        assert_eq!(s.contains("Alex Rivera"), part == 2);
        assert_eq!(s.contains("Jamie Chen"), part == 1);
    }
}
