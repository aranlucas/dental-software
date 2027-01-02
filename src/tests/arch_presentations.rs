use super::implants::state;
use super::ortho::call;
use super::*;
use arch_model::presentation::{RECORD, basis};
const REVIEW: &str = "/api/arch-model/review";
const FILE: &str = "/api/arch-model/file";

fn sample(db: &Db) -> Value {
    let source = basis(&db.lock().unwrap(), 1).unwrap_or_else(|e| panic!("{}", e.1));
    json!({"patient_id":1,"source":source,"frame":{
        "primary":false,"roots":true,"isolated":false,"arch":"upper","mode":"single","selected":"8","surface":"F",
        "yaw":1200,"pitch":-1350,"zoom":1270,"dx":0,"dy":0,"gap":12,
        "layers":["findings","planned"],"numbering":"fdi","procedure_ids":[]
    },"pixels":STANDARD.encode(vec![104;1280*800*3])})
}
pub(super) async fn prepare(a: &Router, t: &str, db: &Db) -> Value {
    let mut v = sample(db);
    let check = call(a, t, REVIEW, v.clone(), 200).await;
    assert_eq!(check["patient_id"], 1);
    assert_eq!(check["width"], 1280);
    v["review"] = check["review"].clone();
    v["request_id"] = json!("arch-view-review-request-01");
    v["note"] = json!("Fictional tooth illustration");
    v["confirm"] = json!(true);
    v
}
#[tokio::test]
async fn arch_presentations_file_one_rgb_original_and_leave_all_care_and_accounts_untouched() {
    let (a, t, db) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &t).await;
    let v = prepare(&a, &clinician, &db).await;
    let item = call(&a, &clinician, FILE, v.clone(), 200).await;
    assert_eq!(call(&a, &clinician, FILE, v.clone(), 200).await, item);
    assert_eq!(item["recorded_by"]["role"], "clinician");
    assert_eq!(item["frame"], v["frame"]);
    let mut second = v;
    second["note"] = json!("Different note");
    call(&a, &clinician, FILE, second, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after[RECORD], json!([item]));
    assert!(item.get("pixels").is_none() && item.get("source").is_none());
    for key in [
        "procedures",
        "tooth_findings",
        "ledger",
        "tooth_positions",
        "chart_annotations",
        "patients",
    ] {
        assert_eq!(after[key], before[key]);
    }
    let id = item["document_id"].as_i64().unwrap();
    let file = &after["documents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == id)
        .unwrap();
    assert_eq!(file["category"], "Chart schematic");
    assert_eq!(file["media_type"], "image/png");
    assert_eq!(file["tooth"], "8");
    assert_eq!(file["patient_id"], 1);
    assert!(file["note"].as_str().unwrap().contains("Schematic only"));
    let data: Vec<u8> = db
        .lock()
        .unwrap()
        .query_row("SELECT content FROM files WHERE id=?", [id], |r| r.get(0))
        .unwrap();
    assert_eq!(sha256_bytes(&data), item["document_digest"]);
    let mut read = png::Decoder::new(std::io::Cursor::new(data))
        .read_info()
        .unwrap();
    let mut decoded = vec![0; 1280 * 800 * 3];
    let info = read.next_frame(&mut decoded).unwrap();
    assert_eq!((info.width, info.height), (1280, 800));
    assert_eq!(info.color_type, png::ColorType::Rgb);
    assert_eq!(decoded, vec![104; 1280 * 800 * 3]);
    assert_eq!(sha256_bytes(&decoded), item["pixel_digest"]);
    for role in ["billing", "receptionist", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        let s = state(&a, &u).await;
        assert_eq!(
            s[RECORD].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
        assert_eq!(
            s["documents"].as_array().unwrap().len(),
            usize::from(role == "read_only")
        );
        for route in [REVIEW, FILE] {
            call(&a, &u, route, json!({}), 403).await;
        }
    }
}

#[tokio::test]
async fn arch_presentations_bind_the_review_to_the_patient_pixels_actor_and_current_chart() {
    let (a, t, db) = demo_with_admin().await;
    let clinician = demo_staff(&a, &t, "clinician").await;
    let mut v = prepare(&a, &t, &db).await;
    call(&a, &clinician, FILE, v.clone(), 409).await;
    let mut tamper = v.clone();
    tamper["pixels"] = json!(STANDARD.encode(vec![15; 1280 * 800 * 3]));
    call(&a, &t, FILE, tamper, 409).await;
    let mut shifted = v.clone();
    shifted["frame"]["gap"] = json!(1);
    call(&a, &t, FILE, shifted, 409).await;
    let mut patient = v.clone();
    patient["patient_id"] = json!(4);
    call(&a, &t, FILE, patient, 409).await;
    let mut choice = v.clone();
    choice["frame"]["procedure_ids"] = json!([6]);
    call(&a, &t, FILE, choice, 422).await;
    let mut missing = v.clone();
    missing["confirm"] = json!(false);
    call(&a, &t, FILE, missing, 422).await;
    call(&a,&t,"/api/tooth-visibility/change",json!({"patient_id":1,"tooth":"8","revision":0,"hidden":true,"reason":"Display preference changed"}),201).await;
    call(&a, &t, FILE, v.clone(), 409).await;
    v["source"] = sample(&db)["source"].clone();
    // A hidden site cannot carry a selected surface, even with fresh sources.
    call(&a, &t, FILE, v.clone(), 422).await;
    v["frame"]["surface"] = json!("");
    call(&a, &t, FILE, v, 409).await;
    let c = db.lock().unwrap();
    assert!(list(&c, RECORD).unwrap_or_default().is_empty());
    assert_eq!(
        c.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn arch_presentations_limit_fields_dimensions_and_tooth_and_site_scope() {
    let (a, t, db) = demo_with_admin().await;
    let sample = sample(&db);
    for (field, value) in [
        ("zoom", json!(4500)),
        ("yaw", json!(18001)),
        ("gap", json!(-1)),
        ("numbering", json!("custom")),
        ("arch", json!("lower")),
        ("primary", json!(true)),
        ("selected", json!("51")),
        ("surface", json!("O")),
        ("selected", json!("")),
        ("layers", json!(["planned", "planned"])),
        ("mode", json!("diagnose")),
        ("arbitrary", json!(true)),
    ] {
        let mut frame = sample["frame"].clone();
        frame[field] = value;
        assert!(
            arch_model::presentation::check_frame(&frame, &sample["source"]).is_err(),
            "{field}"
        );
    }
    let mut primary = sample["frame"].clone();
    primary["selected"] = json!("A");
    primary["surface"] = json!("O");
    primary["primary"] = json!(true);
    assert!(arch_model::presentation::check_frame(&primary, &sample["source"]).is_ok());
    let mut bad = sample;
    bad["pixels"] = json!("AAA=");
    call(&a, &t, REVIEW, bad.clone(), 422).await;
    bad["document_id"] = json!(45);
    call(&a, &t, REVIEW, bad, 422).await;
}
#[tokio::test]
async fn arch_presentations_require_document_and_clinical_rights_and_roll_back_the_file_if_blocked()
{
    for right in ["clinical", "documents"] {
        let (a, t, db) = demo_with_admin().await;
        let u = super::permissions::setup(&a, &t, "clinician", json!([right])).await;
        let v = prepare(&a, &u, &db).await;
        call(&a, &u, FILE, v, 403).await;
        let c = db.lock().unwrap();
        for kind in [RECORD, "documents"] {
            assert_eq!(list(&c, kind).unwrap_or_default().len(), 0);
        }
        assert_eq!(
            c.query_row("SELECT COUNT(*) FROM files", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
#[tokio::test]
async fn arch_presentations_compare_only_visible_enabled_work_and_recognize_status_corrections() {
    let (_, _, db) = demo_with_admin().await;
    let mut v = sample(&db);
    v["frame"]["mode"] = json!("care");
    v["frame"]["procedure_ids"] = json!([41]);
    v["source"]["procedures"] = json!([[41, "8", "F", "EXAMPLE", "Example", "accepted"]]);
    let valid =
        |v: &Value| arch_model::presentation::check_frame(&v["frame"], &v["source"]).is_ok();
    assert!(valid(&v));
    v["source"]["tooth_findings"] = json!([[6, "8", "missing", "", "2026-10-01", null, []]]);
    assert!(!valid(&v));
    v["source"]["tooth_findings"]
        .as_array_mut()
        .unwrap()
        .push(json!([7, "8", "present", "", "2026-10-10", null, [6]]));
    assert!(valid(&v));
    v["source"]["tooth_visibility"] = json!([[2, "8", 2, false], [1, "8", 1, true]]);
    assert!(valid(&v));
    for (tooth, status) in [
        ("51", "accepted"),
        ("A", "planned"),
        ("8", "completed"),
        ("18", "planned"),
        ("8", "referred"),
    ] {
        let mut off = v.clone();
        off["source"]["procedures"][0][1] = json!(tooth);
        off["source"]["procedures"][0][5] = json!(status);
        assert!(!valid(&off));
    }
    v["frame"]["isolated"] = json!(true);
    v["source"]["procedures"][0][1] = json!("7");
    assert!(!valid(&v));
}
