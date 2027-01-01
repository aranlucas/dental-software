use super::*;
const IMPORT: &str = "/api/care/images/import";
const MOUNT: &str = "/api/care/images/mounts";
const SERIES: &str = "/api/care/images/series";

async fn post(app: &Router, t: &str, path: &str, v: Value, status: u16) -> Value {
    let (s, out) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, status, "{path} {out}");
    out
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, 200, "{out}");
    out
}
fn batch() -> Value {
    json!({"patient_id":1,"request_id":"image-import-fixture-one","service_date":Local::now().date_naive(),"allow_duplicates":false,
    "files":[{"name":"North.png","category":"Research","media_type":"image/png","content_base64":STANDARD.encode(b"\x89PNG\r\n\x1a\nsimulated image")},
    {"name":"Example.pdf","category":"Documents","media_type":"application/pdf","content_base64":STANDARD.encode(b"%PDF-1.0 sample")}]})
}
fn mount() -> Value {
    json!({"title":"Pairs","columns":2,"slots":[{"label":"First"},{"label":"Second"}],"active":true})
}
fn series(id: i64) -> Value {
    json!({"patient_id":1,"request_id":"image-series-request-one","service_date":Local::now().date_naive(),
    "title":"Example study","provider":"Dr. Morgan","appointment_id":2,"status":"draft","columns":2,"slots":[
        {"label":"First","document_id":id,"document_revision":1,"rotation":90,"flip_x":true},{"label":"Second"}]})
}
#[tokio::test]
async fn batch_is_atomic_replay_safe_and_never_includes_the_file_in_state() {
    let (app, t, db) = demo_with_admin().await;
    let mut malformed = batch();
    malformed["files"][1]["content_base64"] = json!(STANDARD.encode(b"No file"));
    post(&app, &t, IMPORT, malformed, 422).await;
    let mut duplicate = batch();
    duplicate["files"][1] = duplicate["files"][0].clone();
    post(&app, &t, IMPORT, duplicate, 409).await;
    assert!(
        get(&app, &t, "/api/state").await["documents"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        db.lock()
            .unwrap()
            .query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    let result = post(&app, &t, IMPORT, batch(), 201).await;
    assert_eq!(post(&app, &t, IMPORT, batch(), 200).await, result);
    let mut retry = batch();
    retry["files"][0]["name"] = json!("Renamed");
    post(&app, &t, IMPORT, retry.clone(), 409).await;
    retry["request_id"] = json!("image-import-fixture-two");
    post(&app, &t, IMPORT, retry.clone(), 409).await;
    retry["patient_id"] = json!(4);
    post(&app, &t, IMPORT, retry.clone(), 201).await;
    retry["allow_duplicates"] = json!(true);
    retry["request_id"] = json!("image-import-fixture-three");
    post(&app, &t, IMPORT, retry, 201).await;
    let state = get(&app, &t, "/api/state").await;
    assert_eq!(state["documents"].as_array().unwrap().len(), 6);
    assert!(!state.to_string().contains("content_base64"));
    assert!(
        !state
            .to_string()
            .contains(batch()["files"][0]["content_base64"].as_str().unwrap())
    );
    assert_eq!(
        state["image_imports"][0]["document_ids"][0],
        state["documents"][0]["id"]
    );
}
#[tokio::test]
async fn slots_bind_patient_visit_image_revision_and_exact_layout() {
    let (app, t, _) = demo_with_admin().await;
    let import = post(&app, &t, IMPORT, batch(), 201).await;
    let m = post(&app, &t, MOUNT, mount(), 201).await;
    let id = import["document_ids"][0].as_i64().unwrap();
    let mut v = series(id);
    v["mount_id"] = m["id"].clone();
    for (path, value, expected) in [
        ("/appointment_id", json!(5), 422),
        (
            "/slots/0/document_id",
            import["document_ids"][1].clone(),
            422,
        ),
        ("/slots/0/rotation", json!(1800), 422),
        ("/slots/0/document_revision", json!(5), 409),
        ("/slots/1/label", json!("Third"), 409),
        ("/slots/1/label", json!("first"), 422),
        (
            "/slots/1",
            json!({"label":"Second","document_id":id,"document_revision":1,"rotation":0,"flip_x":false}),
            422,
        ),
        ("/columns", json!(0), 422),
    ] {
        let mut invalid = v.clone();
        *invalid.pointer_mut(path).unwrap() = value;
        post(&app, &t, SERIES, invalid, expected).await;
    }
    let mut wrong = v.clone();
    wrong["patient_id"] = json!(4);
    wrong["appointment_id"] = Value::Null;
    post(&app, &t, SERIES, wrong, 422).await;
    let draft = post(&app, &t, SERIES, v.clone(), 201).await;
    assert_eq!(draft["slots"][0]["name"], "North.png");
    let mut retire = mount();
    retire["active"] = json!(false);
    retire["reason"] = json!("New workflow");
    retire["previous_id"] = m["id"].clone();
    post(&app, &t, MOUNT, retire.clone(), 201).await;
    post(&app, &t, MOUNT, retire, 409).await;
    v["request_id"] = json!("image-study-02-retry");
    post(&app, &t, SERIES, v.clone(), 409).await;
    v["previous_id"] = draft["id"].clone();
    post(&app, &t, SERIES, v, 201).await;
}
#[tokio::test]
async fn print_only_includes_signed_reports_and_serial_corrections_keep_the_original() {
    let (app, t, _) = demo_with_admin().await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let doc = post(&app, &clinician, IMPORT, batch(), 201).await["document_ids"][0]
        .as_i64()
        .unwrap();
    let mut v = series(doc);
    let draft = post(&app, &clinician, SERIES, v.clone(), 201).await;
    let history = "/api/patients/1/clinical-history/print?kind=image_series";
    assert_eq!(get(&app, &t, history).await["total"], 0);
    v["previous_id"] = draft["id"].clone();
    v["request_id"] = json!("image-study-02-retry");
    v["status"] = json!("final");
    post(&app, &t, SERIES, v.clone(), 422).await;
    v["attest"] = json!(true);
    v["body"] = json!("First review");
    post(&app, &t, SERIES, v.clone(), 422).await;
    v["partial_reason"] = json!("Only one file available");
    let final_record = post(&app, &clinician, SERIES, v.clone(), 201).await;
    assert_eq!(
        post(&app, &clinician, SERIES, v.clone(), 200).await,
        final_record
    );
    v["request_id"] = json!("image-study-03-retry");
    post(&app, &t, SERIES, v.clone(), 409).await;
    v["previous_id"] = final_record["id"].clone();
    v["body"] = json!("Updated");
    post(&app, &t, SERIES, v.clone(), 422).await;
    v["reason"] = json!("Review note corrected");
    post(&app, &t, SERIES, v, 201).await;
    let view = get(&app, &t, history).await;
    assert_eq!(view["total"], 2);
    assert!(!view.to_string().contains("request_id"));
    assert_eq!(
        get(&app, &t, "/api/state").await["image_series"][1],
        final_record
    );
    for role in ["receptionist", "billing", "read_only"] {
        let staff = demo_staff(&app, &t, role).await;
        for key in [IMPORT, MOUNT, SERIES] {
            post(&app, &staff, key, json!({}), 403).await;
        }
        let state = get(&app, &staff, "/api/state").await;
        assert_eq!(
            state.to_string().contains("First review"),
            role == "read_only"
        );
    }
}
#[tokio::test]
async fn prepare_sheet_checks_role_chart_layout_latest_saved_layer_and_audits_the_run() {
    let (a, t, db) = demo_with_admin().await;
    let docs = post(&a, &t, IMPORT, batch(), 201).await;
    let id = docs["document_ids"][0].as_i64().unwrap();
    let row = post(&a, &t, SERIES, series(id), 201).await;
    let path = "/api/care/images/sheet";
    let body = json!({"patient_id":1,"series_id":row["id"],"markups":false,"labels":false,"confirm":true,
 "files":[{"slot":0,"document_id":id,"overlay_id":null}]});
    for (role, status) in [
        ("clinician", 200),
        ("read_only", 200),
        ("receptionist", 403),
        ("billing", 403),
    ] {
        let u = demo_staff(&a, &t, role).await;
        post(&a, &u, path, body.clone(), status).await;
    }
    for (key, x) in [
        ("/patient_id", json!(4)),
        ("/files/0/document_id", docs["document_ids"][1].clone()),
        ("/files/0/slot", json!(1)),
        ("/files", json!([])),
        ("/files", json!([body["files"][0], body["files"][0]])),
        ("/confirm", json!(false)),
    ] {
        let mut v = body.clone();
        *v.pointer_mut(key).unwrap() = x;
        post(&a, &t, path, v, 422).await;
    }
    let mut marked = body.clone();
    marked["markups"] = json!(true);
    let overlay = post(
        &a,
        &t,
        "/api/care/images/overlays",
        super::overlays::payload(id),
        201,
    )
    .await;
    post(&a, &t, path, marked.clone(), 409).await;
    marked["files"][0]["overlay_id"] = overlay["id"].clone();
    let detail = post(&a, &t, path, marked, 200).await;
    assert_eq!(detail, json!({"series_id":row["id"],"version":1,"count":1}));
    let mut revised = series(id);
    revised["request_id"] = json!("new-draft-sheet-v2");
    revised["previous_id"] = row["id"].clone();
    post(&a, &t, SERIES, revised, 201).await;
    post(&a, &t, path, body, 409).await;
    let count: i64 = db
        .lock()
        .unwrap()
        .query_row(
            "SELECT count(*) FROM audit WHERE action='prepare_series_export' AND patient_id=1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 3);
}
