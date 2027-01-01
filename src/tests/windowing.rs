use super::*;
use super::{
    dicom::{Sample, download, ramp},
    implants::state,
    ortho::call,
};
const SAVE: &str = "/api/dicom/view";
async fn sample(a: &Router, t: &str, pid: i64, id: &Value, code: u16) -> Vec<u8> {
    let response = a
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/api/dicom/{pid}/{id}/samples"))
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), code);
    if code == 200 {
        assert_eq!(
            response.headers()["content-type"],
            "application/octet-stream"
        );
        assert_eq!(response.headers()["cache-control"], "no-store");
    }
    response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec()
}
async fn setup(a: &Router, t: &str) -> Value {
    let mut s = Sample::new(true);
    s.us(0x00280100, 16);
    s.us(0x00280101, 12);
    s.us(0x00280102, 11);
    s.put(0x7fe00010, "OW", &[0, 0xf0, 0, 8, 255, 15]);
    let v = s.signed(a, t).await;
    call(a, t, "/api/dicom/import", v, 200).await
}
fn input(r: &Value) -> Value {
    json!({"patient_id":1,"instance_id":r["id"],"file_sha256":r["image"]["file_sha256"],"center":2048.5,"width":1,"invert":true,"label":"Fictional threshold","confirm":true,"request_id":"dicom-save-window-1"})
}

#[tokio::test]
async fn native_samples_remove_unused_bits_and_saved_views_match_parameters_replay_and_preserve_source()
 {
    let (a, t, _) = demo_with_admin().await;
    let r = setup(&a, &t).await;
    let id = &r["id"];
    let bytes = sample(&a, &t, 1, id, 200).await;
    assert_eq!(bytes, [0, 0, 0, 8, 255, 15]);
    let original = state(&a, &t).await["documents"].clone();
    let raw = download(&a, &t, &original[0], 200).await;
    let v = input(&r);
    let saved = call(&a, &t, SAVE, v.clone(), 200).await;
    assert_eq!(saved, call(&a, &t, SAVE, v.clone(), 200).await);
    let mut duplicate = v.clone();
    duplicate["request_id"] = json!("second-window-save");
    call(&a, &t, SAVE, duplicate.clone(), 409).await;
    duplicate["width"] = json!(4096);
    duplicate["center"] = json!(2048);
    duplicate["invert"] = json!(false);
    call(&a, &t, SAVE, duplicate, 409).await;
    let s = state(&a, &t).await;
    assert_eq!(s["dicom_views"].as_array().unwrap().len(), 1);
    assert_eq!(s["documents"].as_array().unwrap().len(), 3);
    assert_eq!(original[0], s["documents"][0]);
    assert_eq!(original[1], s["documents"][1]);
    assert_eq!(saved["display_id"], s["documents"][2]["id"]);
    assert_eq!(s["documents"][2]["dicom_original_id"], r["original_id"]);
    assert_eq!(s["documents"][2]["tooth"], "9");
    assert_eq!(
        ramp(&download(&a, &t, &s["documents"][2], 200).await),
        [255, 255, 0]
    );
    assert_eq!(download(&a, &t, &original[0], 200).await, raw);
}
#[tokio::test]
async fn source_and_render_require_the_right_chart_authority_parameters_and_intact_original() {
    let (a, t, db) = demo_with_admin().await;
    let r = setup(&a, &t).await;
    let id = &r["id"];
    let v = input(&r);
    for role in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, role).await;
        sample(
            &a,
            &staff,
            1,
            id,
            if role == "read_only" { 200 } else { 403 },
        )
        .await;
        call(&a, &staff, SAVE, v.clone(), 403).await;
    }
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    call(&a, &restricted, SAVE, v.clone(), 403).await;
    sample(&a, &t, 4, id, 422).await;
    for (k, value, status) in [
        ("width", json!(0), 422),
        ("patient_id", json!(4), 422),
        ("center", json!(1e20), 422),
        ("file_sha256", json!("x"), 409),
        ("confirm", json!(false), 422),
        ("invert", json!(0), 422),
        ("content_base64", json!("test"), 422),
    ] {
        let mut input = v.clone();
        input[k] = value;
        call(&a, &t, SAVE, input, status).await;
    }
    db.lock()
        .unwrap()
        .execute(
            "UPDATE files SET content=? WHERE id=?",
            params![b"changed", r["original_id"].as_i64()],
        )
        .unwrap();
    sample(&a, &t, 1, id, 409).await;
    call(&a, &t, SAVE, v, 409).await;
    assert_eq!(
        state(&a, &t).await["documents"].as_array().unwrap().len(),
        2
    );
}
