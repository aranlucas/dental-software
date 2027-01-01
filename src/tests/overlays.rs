use super::*;
const PATH: &str = "/api/care/images/overlays";
async fn post(app: &Router, t: &str, v: Value, expected: u16) -> Value {
    let (status, body) = authenticated_request(app, t, "POST", PATH, v).await;
    assert_eq!(status, expected, "{body}");
    body
}
async fn file(app: &Router, t: &str) -> i64 {
    let (s,out)=authenticated_request(app,t,"POST","/api/documents",json!({"patient_id":1,"name":"Original.png","media_type":"image/png","content_base64":STANDARD.encode(b"\x89PNG\r\n\x1a\nsynthetic only")})).await;
    assert_eq!(s, 201);
    out["id"].as_i64().unwrap()
}
pub(super) fn payload(id: i64) -> Value {
    let a = json!({"x":0.1,"y":0.2});
    let b = json!({"x":0.4,"y":0.2});
    let c = json!({"x":0.4,"y":0.6});
    json!({"request_id":"overlay-fixture-one","patient_id":1,"document_id":id,"document_revision":1,"previous_id":null,"width":100,"height":200,"note":"Demo only",
        "marks":[{"kind":"pin","points":[a],"label":"Point A","color":"gold"},{"kind":"distance","points":[a,b],"color":"aqua"},
        {"kind":"path","points":[a,b,c],"color":"rose"},{"kind":"angle","points":[a,b,c],"color":"white"}],
        "reference":{"length_mm":6.0,"points":[a,b]},"attest":true})
}
#[tokio::test]
async fn overlays_use_source_pixels_versioned_reference_and_append_only_points() {
    let (app, t, db) = demo_with_admin().await;
    let who = demo_staff(&app, &t, "clinician").await;
    let id = file(&app, &t).await;
    let mut v = payload(id);
    let one = post(&app, &who, v.clone(), 201).await;
    assert_eq!(post(&app, &who, v.clone(), 200).await, one);
    for (i, key, expected) in [
        (1, "pixels", 30.),
        (1, "mm", 6.),
        (2, "pixels", 110.),
        (2, "mm", 22.),
        (3, "degrees", 90.),
    ] {
        assert!((one["marks"][i][key].as_f64().unwrap() - expected).abs() < 1e-8);
    }
    v["reference"] = Value::Null;
    post(&app, &t, v.clone(), 409).await;
    v["request_id"] = json!("overlay-fixture-two");
    post(&app, &t, v.clone(), 409).await;
    v["previous_id"] = one["id"].clone();
    v["width"] = json!(150);
    post(&app, &t, v.clone(), 409).await;
    v["width"] = json!(100);
    let two = post(&app, &t, v.clone(), 201).await;
    assert_eq!(two["version"], 2);
    assert!(two["marks"][1]["mm"].is_null());
    let c = db.lock().unwrap();
    assert_eq!(list(&c, "image_overlays").ok().unwrap()[0], one);
    assert_eq!(list(&c, "documents").ok().unwrap()[0]["revision"], 1);
    assert!(list(&c, "ledger").ok().unwrap().is_empty());
}
#[tokio::test]
async fn overlay_record_blocks_bad_geometry_stale_files_and_inaccessible_accounts() {
    let (app, t, _) = demo_with_admin().await;
    let id = file(&app, &t).await;
    for (path, value, status) in [
        ("/patient_id", json!(4), 422),
        ("/width", json!(0), 422),
        ("/marks/0/label", json!("  "), 422),
        ("/marks/1/points/1/x", json!(1.001), 422),
        ("/marks/1/points/0/x", json!(0.4), 422),
        ("/marks/3/points", json!([]), 422),
        ("/reference/length_mm", json!(0), 422),
        ("/reference/points/1/x", json!(0.101), 422),
        ("/document_revision", json!(9), 409),
        ("/attest", json!(false), 422),
    ] {
        let mut input = payload(id);
        *input.pointer_mut(path).unwrap() = value;
        post(&app, &t, input, status).await;
    }
    let mut forged = payload(id);
    forged["marks"][1]["mm"] = json!(8.5);
    post(&app, &t, forged, 422).await;
    post(&app, &t, payload(id), 201).await;
    for role in ["billing", "read_only", "receptionist"] {
        let staff = demo_staff(&app, &t, role).await;
        post(&app, &staff, payload(id), 403).await;
        let (_, state) =
            authenticated_request(&app, &staff, "GET", "/api/state", Value::Null).await;
        assert_eq!(
            state["image_overlays"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
        assert_eq!(state.to_string().contains("Point A"), role == "read_only");
    }
}
