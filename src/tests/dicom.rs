//! Synthetic ramps only. The fixture is assembled independently from the reader.
use super::*;
use super::{implants::state, ortho::call};
use std::collections::BTreeMap;
use std::io::Cursor;
const PREVIEW: &str = "/api/dicom/preview";
const IMPORT: &str = "/api/dicom/import";
const IO: &str = "1.2.840.10008.5.1.4.1.1.1.3";
const SOP: &str = "2.25.123456789";
#[derive(Clone)]
pub(super) struct Sample {
    pub(super) values: BTreeMap<u32, (&'static str, Vec<u8>)>,
    explicit: bool,
}
fn entry(target: &mut Vec<u8>, tag: u32, code: &str, bytes: &[u8], explicit: bool) {
    let n = bytes.len().next_multiple_of(2);
    target.extend(((tag >> 16) as u16).to_le_bytes());
    target.extend((tag as u16).to_le_bytes());
    if explicit {
        target.extend(code.as_bytes());
        if matches!(code, "OB" | "OW" | "SQ") {
            target.extend([0, 0]);
            target.extend((n as u32).to_le_bytes())
        } else {
            target.extend((n as u16).to_le_bytes())
        }
    } else {
        target.extend((n as u32).to_le_bytes())
    }
    target.extend(bytes);
    if n != bytes.len() {
        target.push(if matches!(code, "UI" | "OB" | "OW") {
            0
        } else {
            32
        })
    }
}
impl Sample {
    pub(super) fn new(explicit: bool) -> Self {
        let mut s = Self {
            values: BTreeMap::new(),
            explicit,
        };
        for (tag, vr, x) in [
            (0x00020002, "UI", IO),
            (0x00020003, "UI", SOP),
            (
                0x00020010,
                "UI",
                if explicit {
                    "1.2.840.10008.1.2.1"
                } else {
                    "1.2.840.10008.1.2"
                },
            ),
            (0x00020012, "UI", "2.25.700"),
            (0x00080016, "UI", IO),
            (0x00080018, "UI", SOP),
            (0x00080020, "DA", "20241031"),
            (0x00080060, "CS", "IO"),
            (0x00080068, "CS", "FOR PRESENTATION"),
            (0x00100010, "PN", "Rivera^Alex"),
            (0x00100020, "LO", "XRAY-123"),
            (0x00100030, "DA", "19900412"),
            (0x0020000d, "UI", "2.25.400"),
            (0x0020000e, "UI", "2.25.500"),
            (0x00280004, "CS", "MONOCHROME2"),
            (0x00281052, "DS", "0"),
            (0x00281053, "DS", "1"),
            (0x20500020, "CS", "IDENTITY"),
        ] {
            s.put(tag, vr, x.as_bytes())
        }
        s.put(0x00020001, "OB", &[0, 1]);
        s.put(0x00111010, "LO", b"Private demo data");
        for (tag, x) in [
            (0x00280002, 1),
            (0x00280010, 1),
            (0x00280011, 3),
            (0x00280100, 8),
            (0x00280101, 8),
            (0x00280102, 7),
            (0x00280103, 0),
        ] {
            s.us(tag, x)
        }
        s.put(0x7fe00010, "OB", &[0, 128, 255]);
        s
    }
    pub(super) fn put(&mut self, tag: u32, vr: &'static str, b: &[u8]) {
        self.values.insert(tag, (vr, b.to_vec()));
    }
    pub(super) fn us(&mut self, tag: u32, n: u16) {
        self.put(tag, "US", &n.to_le_bytes());
    }
    pub(super) fn instance(&mut self, n: &str) {
        self.put(0x00080018, "UI", n.as_bytes());
        self.put(0x00020003, "UI", n.as_bytes())
    }
    pub(super) fn file(&self) -> Vec<u8> {
        let mut h = vec![];
        let mut all = vec![];
        for (&tag, (vr, v)) in &self.values {
            if tag >> 16 == 2 {
                entry(&mut h, tag, vr, v, true)
            } else {
                entry(&mut all, tag, vr, v, self.explicit)
            }
        }
        let mut bytes = vec![0; 128];
        bytes.extend(b"DICM");
        entry(
            &mut bytes,
            0x00020000,
            "UL",
            &(h.len() as u32).to_le_bytes(),
            true,
        );
        bytes.extend(h);
        bytes.extend(all);
        bytes
    }
    pub(super) fn body(&self) -> Value {
        json!({"patient_id":1,"content_base64":STANDARD.encode(self.file())})
    }
    pub(super) async fn signed(&self, a: &Router, t: &str) -> Value {
        let mut v = self.body();
        let q = call(a, t, PREVIEW, v.clone(), 200).await;
        v["service_date"] = q["image"]["image_date"].clone();
        v["label"] = json!("Example bitewing");
        v["tooth"] = json!("9");
        v["confirm"] = json!(true);
        v["digest"] = q["digest"].clone();
        v["request_id"] = json!(format!(
            "review-image-{}",
            q["image"]["instance_uid"].as_str().unwrap()
        ));
        v
    }
}
pub(super) fn ramp(bytes: &[u8]) -> Vec<u8> {
    let mut read = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
    let mut buf = vec![0; read.output_buffer_size().unwrap()];
    let frame = read.next_frame(&mut buf).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Grayscale);
    buf.truncate(frame.buffer_size());
    buf
}
pub(super) async fn download(a: &Router, t: &str, d: &Value, status: u16) -> Vec<u8> {
    let r = a
        .clone()
        .oneshot(
            Request::builder()
                .uri(d["url"].as_str().unwrap())
                .header("authorization", format!("Bearer {t}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(r.status(), status);
    if status == 200 {
        assert_eq!(
            r.headers()["content-type"],
            d["media_type"].as_str().unwrap()
        )
    }
    r.into_body().collect().await.unwrap().to_bytes().to_vec()
}

#[tokio::test]
async fn preview_is_read_only_import_replays_and_preserves_the_exact_file_plus_one_view() {
    let (a, t, _) = demo_with_admin().await;
    let s = Sample::new(true);
    let q = call(&a, &t, PREVIEW, s.body(), 200).await;
    assert_eq!(q["file_name"], "Alex Rivera");
    assert_eq!(q["manual_id"], false);
    assert_eq!(
        ramp(&STANDARD.decode(q["thumbnail"].as_str().unwrap()).unwrap()),
        [0, 128, 255]
    );
    let v = s.signed(&a, &t).await;
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    let row = call(&a, &t, IMPORT, v.clone(), 200).await;
    assert_eq!(row, call(&a, &t, IMPORT, v.clone(), 200).await);
    let mut again = v.clone();
    again["request_id"] = json!("repeat-id-for-existing-instance");
    call(&a, &t, IMPORT, again, 409).await;
    let mut modified = v.clone();
    modified["label"] = json!("Another title");
    call(&a, &t, IMPORT, modified, 409).await;
    let data = state(&a, &t).await;
    assert_eq!(data["dicom_instances"].as_array().unwrap().len(), 1);
    assert_eq!(data["documents"].as_array().unwrap().len(), 2);
    assert!(
        !data.to_string().contains("XRAY-123") && !data.to_string().contains("Private demo data")
    );
    assert!(
        !data
            .to_string()
            .contains(v["content_base64"].as_str().unwrap())
    );
    let raw = &data["documents"][0];
    let png = &data["documents"][1];
    assert_eq!(raw["id"], row["original_id"]);
    assert_eq!(png["id"], row["display_id"]);
    assert_eq!(png["dicom_original_id"], row["original_id"]);
    assert_eq!(download(&a, &t, raw, 200).await, s.file());
    assert_eq!(ramp(&download(&a, &t, png, 200).await), [0, 128, 255]);
    assert_eq!(raw["service_date"], "2024-10-31");
    let (status, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/documents/{}/metadata", raw["id"]),
        json!({"revision":1,"name":"wrong.pdf"}),
    )
    .await;
    assert_eq!(status, 422);
}
#[tokio::test]
async fn implicit_little_endian_twelve_bit_mask_inversion_threshold_and_window_pairs() {
    let (a, t, _) = demo_with_admin().await;
    let mut s = Sample::new(false);
    s.us(0x00280100, 16);
    s.us(0x00280101, 12);
    s.us(0x00280102, 11);
    s.put(0x7fe00010, "OW", &[0, 0xf0, 0, 8, 255, 15]);
    s.put(0x00280004, "CS", b"MONOCHROME1");
    s.put(0x20500020, "CS", b"INVERSE");
    let q = call(&a, &t, PREVIEW, s.body(), 200).await;
    assert_eq!(q["image"]["explicit"], false);
    assert_eq!(
        ramp(&STANDARD.decode(q["thumbnail"].as_str().unwrap()).unwrap()),
        [255, 127, 0]
    );
    s.put(0x00281050, "DS", b"2048.5\\2048");
    s.put(0x00281051, "DS", b"1\\4096");
    let q = call(&a, &t, PREVIEW, s.body(), 200).await;
    assert_eq!(q["image"]["windows"].as_array().unwrap().len(), 2);
    assert_eq!(
        ramp(&STANDARD.decode(q["thumbnail"].as_str().unwrap()).unwrap()),
        [255, 255, 0]
    );
}

#[tokio::test]
async fn review_binds_demographics_id_study_and_exact_file_before_both_document_writes() {
    let (a, t, _) = demo_with_admin().await;
    let mut s = Sample::new(true);
    s.put(0x00100010, "PN", b"Other^Alex");
    call(&a, &t, PREVIEW, s.body(), 422).await;
    s.put(0x00100010, "PN", b"Rivera^Alex");
    s.put(0x00100030, "DA", b"19900413");
    call(&a, &t, PREVIEW, s.body(), 422).await;
    s.values.remove(&0x00100030);
    let mut v = s.signed(&a, &t).await;
    call(&a, &t, IMPORT, v.clone(), 422).await;
    v["verified_id"] = json!("XRAY-123");
    let mut change = v.clone();
    change["service_date"] = json!("2024-11-01");
    call(&a, &t, IMPORT, change, 422).await;
    let mut other = s.clone();
    other.put(0x7fe00010, "OB", &[1, 129, 0]);
    let mut swapped = v.clone();
    swapped["content_base64"] = other.body()["content_base64"].clone();
    call(&a, &t, IMPORT, swapped, 409).await;
    let mut updated = state(&a, &t).await["patients"][0].clone();
    updated["dob"] = json!("1990-04-13");
    let (code, _) = authenticated_request(&a, &t, "PUT", "/api/patients/1", updated).await;
    assert_eq!(code, 200);
    call(&a, &t, IMPORT, v, 409).await;
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    let mut live = s.signed(&a, &t).await;
    live["verified_id"] = json!("XRAY-123");
    let saved = call(&a, &t, IMPORT, live, 200).await;
    assert_eq!(saved["manual_id"], true);
    s.instance("2.25.4011");
    s.put(0x0020000d, "UI", b"2.25.499");
    call(&a, &t, PREVIEW, s.body(), 409).await;
    s.put(0x0020000e, "UI", b"2.25.510");
    s.put(0x00100010, "PN", b"Chen^Jamie");
    let mut moved = s.body();
    moved["patient_id"] = json!(4);
    call(&a, &t, PREVIEW, moved, 409).await;
    s.values.remove(&0x00100020);
    let mut no_id = s.body();
    no_id["patient_id"] = json!(4);
    call(&a, &t, PREVIEW, no_id, 422).await;
}

#[tokio::test]
async fn malformed_truncated_compressed_and_unsupported_objects_are_rejected_without_writes() {
    let (a, t, _) = demo_with_admin().await;
    for (tag, vr, data) in [
        (0x00020001, "OB", "00"),
        (0x00020003, "UI", "1.2.3"),
        (0x00020010, "UI", "1.2.840.10008.1.2.4.50"),
        (0x00080068, "CS", "FOR PROCESSING"),
        (0x00080020, "DA", "20240231"),
        (0x00100010, "PN", "Rivera^Alex=Alex"),
        (0x0020000d, "UI", "3..5"),
        (0x00280008, "IS", "2"),
        (0x00280004, "CS", "RGB"),
        (0x00281050, "DS", "125"),
        (0x00281053, "DS", "2"),
        (0x00281056, "CS", "SIGMOID"),
        (0x20500020, "CS", "INVERSE"),
        (0x7fe00010, "OW", "abcde1"),
        (0x7fe00010, "SQ", "1234"),
    ] {
        let mut s = Sample::new(true);
        s.put(tag, vr, data.as_bytes());
        call(&a, &t, PREVIEW, s.body(), 422).await;
    }
    for (tag, n) in [
        (0x00280010, 0),
        (0x00280011, 65535),
        (0x00280100, 32),
        (0x00280101, 17),
        (0x00280102, 4),
        (0x00280103, 1),
    ] {
        let mut s = Sample::new(true);
        s.us(tag, n);
        call(&a, &t, PREVIEW, s.body(), 422).await;
    }
    let ramp = Sample::new(true).file();
    for end in [0, 1, 130, 139, ramp.len() - 1] {
        call(
            &a,
            &t,
            PREVIEW,
            json!({"patient_id":1,"content_base64":STANDARD.encode(&ramp[..end])}),
            422,
        )
        .await;
    }
    for (i, value) in [(128, 0), (140, 255), (ramp.len() - 5, 255)] {
        let mut data = ramp.clone();
        data[i] = value;
        call(
            &a,
            &t,
            PREVIEW,
            json!({"patient_id":1,"content_base64":STANDARD.encode(&data)}),
            422,
        )
        .await;
    }
    assert_eq!(state(&a, &t).await["documents"], json!([]));
}
#[tokio::test]
async fn restricted_roles_cannot_view_or_import_by_alternate_routes() {
    let (a, t, _) = demo_with_admin().await;
    let s = Sample::new(true);
    let limited = super::permissions::setup(&a, &t, "clinician", json!(["documents"])).await;
    let v = s.signed(&a, &limited).await;
    call(&a, &limited, IMPORT, v, 403).await;
    assert_eq!(state(&a, &t).await["documents"], json!([]));
    for body in [
        json!({"patient_id":1,"name":"Unreviewed","media_type":"application/dicom","content_base64":s.body()["content_base64"]}),
        json!({"patient_id":1,"name":"Unreviewed","media_type":"image/png","content_base64":STANDARD.encode(b"\x89PNG\r\n\x1a\n"),"dicom_uid":SOP}),
    ] {
        call(&a, &t, "/api/documents", body, 422).await;
    }
    let v = s.signed(&a, &t).await;
    call(&a, &t, IMPORT, v.clone(), 200).await;
    let d = state(&a, &t).await["documents"][0].clone();
    for role in ["receptionist", "billing", "read_only"] {
        let u = demo_staff(&a, &t, role).await;
        call(&a, &u, PREVIEW, s.body(), 403).await;
        call(&a, &u, IMPORT, v.clone(), 403).await;
        if role != "read_only" {
            assert_eq!(state(&a, &u).await["dicom_instances"], json!([]));
            download(&a, &u, &d, 403).await;
        }
    }
}
