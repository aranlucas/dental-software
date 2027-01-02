use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
use crate::series::capture::RECORD;
const FRAME: &str = "/api/capture/frame";
const FILE: &str = "/api/capture/file";
const CLEAR: &str = "/api/capture/discard";
const KEY: &str = "camera-clinical-first-batch";
fn frame(slot: i64, shade: u8) -> Value {
    let rgb = vec![shade; 96 * 64 * 3];
    json!({"request_id":KEY,"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"},"slot":slot,"width":96,"height":64,
        "pixels":STANDARD.encode(&rgb),"digest":sha256_bytes(&rgb)})
}
fn view(shade: u8) -> Value {
    json!({"width":96,"height":64,"kind":"intraoral","tooth":"8","note":"Fictional photo","rotation":90,"flip_x":true,"digest":frame(0,shade)["digest"]})
}
fn filing() -> Value {
    json!({"request_id":KEY,"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"},"service_date":date_at(0),
        "title":"Fictional photo set","provider":"Dr. Morgan","columns":2,"views":[{"label":"Front","frame":view(31)},{"label":"Left","frame":null},
        {"label":"Right","frame":view(74)}],"allow_duplicates":false,"permission":true,"confirm":true})
}
fn count(db: &Db) -> i64 {
    db.lock()
        .unwrap()
        .query_row("SELECT count(*) FROM temp.camera_frames", [], |r| r.get(0))
        .unwrap()
}
#[tokio::test]
async fn capture_files_only_staged_originals_and_creates_a_reviewable_draft_with_empty_positions() {
    let (a, t, db) = demo_with_admin().await;
    let c = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    for (idx, shade) in [(2, 75), (0, 31), (2, 74)] {
        let response = call(&a, &c, FRAME, frame(idx, shade), 200).await;
        assert_eq!(response["digest"], view(shade)["digest"]);
        assert!(response.get("pixels").is_none());
    }
    assert_eq!(count(&db), 2);
    let pending = state(&a, &t).await;
    assert_eq!(pending["documents"], before["documents"]);
    assert_eq!(pending[RECORD], json!([]));
    let mut v = filing();
    let appt = before["appointments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == 2)
        .unwrap();
    v["appointment"] =
        json!({"id":2,"start":appt["start"],"status":appt["status"],"provider":appt["provider"]});
    v["provider"] = appt["provider"].clone();
    call(&a, &t, FILE, v.clone(), 409).await;
    let receipt = call(&a, &c, FILE, v.clone(), 200).await;
    assert_eq!(count(&db), 0);
    assert_eq!(receipt["views"][1]["slot"], 2);
    assert_eq!(call(&a, &c, FILE, v.clone(), 200).await, receipt);
    v["title"] = json!("Reused batch reference");
    call(&a, &c, FILE, v, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after[RECORD], json!([receipt]));
    let series = &after["image_series"][0];
    assert_eq!(series["id"], receipt["series_id"]);
    assert_eq!(series["status"], "draft");
    assert_eq!(series["appointment_id"], 2);
    assert_eq!(series["slots"][0]["rotation"], 90);
    assert_eq!(series["slots"][0]["flip_x"], true);
    assert!(series["slots"][1]["document_id"].is_null());
    assert_eq!(
        series["slots"][2]["document_id"],
        receipt["views"][1]["document_id"]
    );
    assert_eq!(after["documents"].as_array().unwrap().len(), 2);
    for kind in ["appointments", "procedures", "ledger", "patients"] {
        assert_eq!(before[kind], after[kind]);
    }
    let c = db.lock().unwrap();
    let file: Vec<u8> = c
        .query_row(
            "SELECT content FROM files WHERE id=?",
            [receipt["views"][1]["document_id"].as_i64().unwrap()],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(sha256_bytes(&file), receipt["views"][1]["file_digest"]);
    let mut reader = png::Decoder::new(std::io::Cursor::new(file))
        .read_info()
        .unwrap();
    let mut render = vec![0; reader.output_buffer_size().unwrap()];
    let size = reader.next_frame(&mut render).unwrap();
    assert_eq!((size.width, size.height), (96, 64));
    assert_eq!(render, vec![74; 96 * 64 * 3]);
}
#[tokio::test]
async fn capture_validates_pixels_ownership_and_group_restrictions_before_staging() {
    let (a, t, db) = demo_with_admin().await;
    let staff = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    for member in [
        staff,
        demo_staff(&a, &t, "read_only").await,
        demo_staff(&a, &t, "billing").await,
        demo_staff(&a, &t, "receptionist").await,
    ] {
        call(&a, &member, FRAME, frame(0, 31), 403).await;
        call(&a, &member, FILE, filing(), 403).await;
    }
    for (name, value, status) in [
        ("width", json!(i64::MAX), 422),
        ("slot", json!(24), 422),
        ("height", json!(23), 422),
        ("pixels", json!("broken"), 422),
        ("digest", json!("wrong"), 422),
        ("patient_id", json!(4), 409),
        (
            "identity",
            json!({"name":"Wrong patient","dob":"1990-04-12"}),
            409,
        ),
        ("secret", json!(true), 422),
    ] {
        let mut v = frame(0, 31);
        v[name] = value;
        call(&a, &t, FRAME, v, status).await;
    }
    call(&a, &t, FRAME, frame(0, 31), 200).await;
    assert_eq!(count(&db), 1);
    call(&a, &t, CLEAR, json!({"request_id":KEY}), 200).await;
    assert_eq!(count(&db), 0);
}
#[tokio::test]
async fn capture_partial_stale_wrong_orientation_and_expired_uploads_leave_no_orphans() {
    let (a, t, db) = demo_with_admin().await;
    let before = state(&a, &t).await;
    call(&a, &t, FRAME, frame(0, 31), 200).await;
    call(&a, &t, FILE, filing(), 409).await;
    call(&a, &t, FRAME, frame(2, 74), 200).await;
    for (key, value, status) in [
        ("rotation", json!(20), 422),
        ("kind", json!("extraoral"), 422),
        ("tooth", json!("99"), 422),
        ("digest", json!("stale"), 409),
        ("width", json!(200), 409),
    ] {
        let mut v = filing();
        v["views"][2]["frame"][key] = value;
        call(&a, &t, FILE, v, status).await;
    }
    for key in ["confirm", "permission"] {
        let mut v = filing();
        v[key] = json!(false);
        call(&a, &t, FILE, v, 422).await;
    }
    let mut v = filing();
    v["views"][1]["label"] = json!("FRONT");
    call(&a, &t, FILE, v, 422).await;
    db.lock()
        .unwrap()
        .execute("UPDATE temp.camera_frames SET expires=1 WHERE slot=2", [])
        .unwrap();
    call(&a, &t, FILE, filing(), 409).await;
    assert_eq!(count(&db), 1);
    let after = state(&a, &t).await;
    for k in ["documents", "image_series", RECORD] {
        assert_eq!(before[k], after[k]);
    }
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}
#[tokio::test]
async fn capture_duplicate_confirmation_and_stale_mount_recheck_use_one_transaction() {
    let (a, t, db) = demo_with_admin().await;
    for i in [0, 2] {
        call(&a, &t, FRAME, frame(i, 31), 200).await;
    }
    let mut v = filing();
    v["views"][2]["frame"] = view(31);
    call(&a, &t, FILE, v.clone(), 409).await;
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    let layout = call(
        &a,
        &t,
        "/api/care/images/mounts",
        json!({"title":"Photo mount","columns":2,
       "slots":[{"label":"Front"},{"label":"Left"},{"label":"Right"}],"active":true}),
        201,
    )
    .await;
    v["allow_duplicates"] = json!(true);
    v["mount_id"] = layout["id"].clone();
    v["columns"] = json!(3);
    call(&a, &t, FILE, v.clone(), 409).await;
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    v["columns"] = json!(2);
    let saved = call(&a, &t, FILE, v, 200).await;
    assert_eq!(saved["views"].as_array().unwrap().len(), 2);
    assert_eq!(count(&db), 0);
}
#[tokio::test]
async fn capture_desktop_preview_requires_current_session_chart_and_permissions_without_renewing_idle_time()
 {
    let (a, t, db) = demo_with_admin().await;
    let c = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    let access = "/api/capture/access";
    let body = json!({"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"}});
    let now = Utc::now().timestamp() - 150;
    db.lock()
        .unwrap()
        .execute("UPDATE sessions SET last_active=?", [now])
        .unwrap();
    let binding = call(&a, &t, access, body.clone(), 200).await;
    assert_eq!(binding["binding"].as_str().unwrap().len(), 64);
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row("SELECT MAX(last_active) FROM sessions", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        now
    );
    assert_eq!(binding, call(&a, &t, access, body.clone(), 200).await);
    let other = call(
        &a,
        &t,
        access,
        json!({"patient_id":4,"identity":{"name":"Jamie Chen","dob":"1900-01-01"}}),
        409,
    )
    .await;
    assert!(other["binding"].is_null());
    call(&a, &c, access, body.clone(), 403).await;
    for member in ["billing", "receptionist", "read_only"] {
        let staff = demo_staff(&a, &t, member).await;
        call(&a, &staff, access, body.clone(), 403).await;
    }
    db.lock()
        .unwrap()
        .execute("DELETE FROM sessions", [])
        .unwrap();
    call(&a, &t, access, body, 401).await;
}
#[tokio::test]
async fn capture_desktop_portraits_require_picture_access_and_are_bound_separately() {
    let (a, t, db) = demo_with_admin().await;
    let staff = demo_staff(&a, &t, "receptionist").await;
    let clinical = super::permissions::setup(&a, &t, "clinician", json!(["patient"])).await;
    let body = json!({"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12","status":"active"}});
    let url = "/api/photos/access";
    let now = Utc::now().timestamp() - 120;
    db.lock()
        .unwrap()
        .execute("UPDATE sessions SET last_active=?", [now])
        .unwrap();
    let first = call(&a, &t, url, body.clone(), 200).await;
    let second = call(&a, &staff, url, body.clone(), 200).await;
    assert_ne!(first, second);
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row("SELECT MAX(last_active) FROM sessions", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        now
    );
    let photo = json!({"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"}});
    assert_ne!(
        first,
        call(&a, &t, "/api/capture/access", photo.clone(), 200).await
    );
    call(&a, &staff, "/api/capture/access", photo.clone(), 403).await;
    call(&a, &clinical, url, body.clone(), 403).await;
    call(&a, &clinical, "/api/capture/access", photo.clone(), 200).await;
    call(&a, &t, url, photo, 409).await;
    for role in ["read_only", "billing"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, url, body.clone(), 403).await;
    }
}
