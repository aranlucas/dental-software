use super::attachments::{approve, choose, key, setup, sign};
use super::evidence::{EVENT, action as review, row_for, submit};
use super::exchange::{action, path, prepare, profile, reviewed, selection};
use super::implants::state;
use super::ortho::call;
use super::sharing::add;
use super::*;
const PAIR: &str = "/api/evidence/pair";
const UNPAIR: &str = "/api/evidence/unpair";
const QUEUE: &str = "/api/exchange/queue";
const FILE: &str = "claim_attachment_files";
const PROFILES: &str = "/api/exchange/profiles";

async fn material(a: &Router, t: &str, mixed: bool) -> (Value, Value) {
    let needs = if mixed {
        json!(["narrative", "radiograph"])
    } else {
        json!(["radiograph"])
    };
    let (cl, k) = setup(a, t, 1, needs).await;
    let mut selection = choose(&add(a, t, 1, false).await);
    if mixed {
        selection["narrative"]["text"] = json!("Test {\\b faux} – résumé");
    } else {
        selection["narrative"] = Value::Null;
    }
    sign(a, t, &k, &selection).await;
    let (_, preview) = approve(a, t, &cl).await;
    let p = call(a, t, PROFILES, profile(&json!({"id":cl["plan_id"]})), 200).await;
    let mut link = key(&row_for(a, t, &cl).await);
    link["reference"] = json!("CASE-275-199");
    link["packet_digest"] = preview["packet_digest"].clone();
    link["profile_id"] = p["id"].clone();
    link["confirm"] = json!(true);
    link["request_id"] = json!("paired-release-test-01");
    (cl, link)
}
async fn removal(a: &Router, t: &str, cl: &Value) -> Value {
    let mut rm = key(&row_for(a, t, cl).await);
    rm["confirm"] = json!(true);
    rm["request_id"] = json!("unpaired-client-test-1");
    rm["note"] = json!("Recheck with another recipient");
    rm
}
async fn prepared(a: &Router, t: &str) -> (Value, Value) {
    let row = call(a, t, QUEUE, Value::Null, 200).await[0].clone();
    let mut v = reviewed(&row);
    v["values"]["attachment_ref"] = json!("CASE-275-199");
    call(a, t, "/api/exchange/details", v, 200).await;
    let row = call(a, t, QUEUE, Value::Null, 200).await[0].clone();
    let list = json!({"items":[selection(&row)]});
    let preview = call(a, t, "/api/exchange/preview", list.clone(), 200).await;
    let post = prepare(&list, &preview);
    let batch = call(a, t, "/api/exchange/prepare", post.clone(), 200).await;
    assert_eq!(batch, call(a, t, "/api/exchange/prepare", post, 200).await);
    assert!(
        batch["content"]
            .as_str()
            .unwrap()
            .contains("PWK*OZ*EL***AC*CASE-275-199~")
    );
    let view = state(a, t).await;
    assert_eq!(view[FILE].as_array().unwrap().len(), 1);
    assert!(!view.to_string().contains("<FileData>"));
    (batch, view[FILE][0].clone())
}

pub(super) async fn fixture(a: &Router, t: &str, mixed: bool) -> (Value, Value, Value) {
    let (cl, link) = material(a, t, mixed).await;
    call(a, t, PAIR, link, 200).await;
    let (batch, f) = prepared(a, t).await;
    (cl, batch, f)
}
pub(super) fn route(f: &Value) -> String {
    format!("/api/evidence/files/{}", f["id"])
}
pub(super) fn change(batch: &Value) -> String {
    format!("{}/status", path(batch))
}
pub(super) fn handoff(f: &Value) -> Value {
    let mut r = action("recorded");
    r["attachments"] = json!([{"id":f["id"],"digest":f["digest"],"reference":f["reference"]}]);
    r
}
fn decode(contents: &str) -> Vec<u8> {
    assert!(contents.starts_with("ISA*"));
    assert_eq!(&contents[102..106], "T*:~");
    let segments = contents
        .trim_end_matches('~')
        .split("~\r\n")
        .collect::<Vec<_>>();
    let st = segments
        .iter()
        .position(|s| s.starts_with("ST*275*"))
        .unwrap();
    let se = segments.iter().position(|s| s.starts_with("SE*")).unwrap();
    assert_eq!(segments[se], format!("SE*{}*0001", se - st + 1));
    assert_eq!(segments[se - 1].split('*').next().unwrap(), "BIN");
    let mut bin = segments[se - 1].splitn(3, '*').skip(1);
    let len = bin.next().unwrap().parse::<usize>().unwrap();
    let xml = bin.next().unwrap();
    assert_eq!(xml.len(), len);
    STANDARD
        .decode(
            xml.split_once("<FileData>")
                .unwrap()
                .1
                .split_once("</FileData>")
                .unwrap()
                .0,
        )
        .unwrap()
}
#[tokio::test]
async fn claim_275_admin_only_contents_exact_original_and_atomic_handoff() {
    let (a, t, _) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let read = demo_staff(&a, &t, "read_only").await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let (cl, input) = material(&a, &t, false).await;
    let baseline = state(&a, &t).await["ledger"].clone();
    for role in [&billing, &read, &doc] {
        call(&a, role, PAIR, input.clone(), 403).await;
    }
    for key in ["profile_id", "packet_digest", "digest"] {
        let mut wrong = input.clone();
        wrong[key] = json!(9000);
        call(&a, &t, PAIR, wrong, 409).await;
    }
    let linked = call(&a, &t, PAIR, input.clone(), 200).await;
    assert_eq!(linked, call(&a, &t, PAIR, input, 200).await);
    submit(&a, &billing, &cl, 409).await;
    let row = row_for(&a, &t, &cl).await;
    call(&a, &billing, EVENT, review(&row, "exempt", 17), 409).await;
    let (batch, f) = prepared(&a, &billing).await;
    assert_ne!(batch["control"], f["control"]);
    assert_eq!(f["format"], "PNG");
    assert_eq!(state(&a, &doc).await[FILE], json!([]));
    let url = route(&f);
    for user in [&billing, &read, &doc] {
        call(&a, user, &url, Value::Null, 403).await;
    }
    let status = change(&batch);
    call(&a, &billing, &status, handoff(&f), 409).await;
    assert_eq!(state(&a, &t).await["claim_files"][0]["status"], "prepared");
    call(&a, &t, UNPAIR, removal(&a, &t, &cl).await, 409).await;
    let result = call(&a, &t, &url, Value::Null, 200).await;
    let data = result["data"].as_str().unwrap();
    assert_eq!(result["digest"], sha256_hex(data));
    assert_eq!(result["digest"], f["digest"]);
    for part in [
        "ST*275*0001*005010X210~",
        "TRN*1*CASE-275-199~",
        "NM1*QC*1*Rivera*Alex****MI*EX-1~",
        "<FileTypeExtension>PNG</FileTypeExtension>",
    ] {
        assert!(data.contains(part));
    }
    assert!(data.contains(&format!("REF*EJ*ENAMEL-{}~", cl["id"])));
    assert_eq!(decode(data), b"\x89PNG\r\n\x1a\nfictional patient display");
    call(&a, &billing, &status, action("recorded"), 409).await;
    let mut wrong = handoff(&f);
    wrong["attachments"][0]["digest"] = json!("incorrect");
    call(&a, &billing, &status, wrong, 409).await;
    call(&a, &billing, &status, handoff(&f), 200).await;
    call(&a, &t, &url, Value::Null, 409).await;
    let after = state(&a, &t).await;
    assert_eq!(after[FILE][0]["status"], "recorded");
    assert_eq!(after["claims"][0]["status"], "submitted");
    assert_eq!(after["ledger"], baseline);
    assert_eq!(row_for(&a, &t, &cl).await["stage"], "external");
}
#[tokio::test]
async fn claim_275_mixed_rtf_preserves_approved_bytes_and_excludes_staff_fields() {
    let (a, t, _) = demo_with_admin().await;
    let (cl, batch, f) = fixture(&a, &t, true).await;
    let data = call(&a, &t, &route(&f), Value::Null, 200).await;
    assert_eq!(f["format"], "RTF");
    let rtf = String::from_utf8(decode(data["data"].as_str().unwrap())).unwrap();
    assert!(rtf.contains(r"Test \{\\b faux\} \u8211? r\u233?sum\u233?"));
    assert!(rtf.contains(r"{\pict\pngblip 89504e470d0a1a0a"));
    for excluded in [
        "Insurance treatment note",
        "Private chart",
        "Internal acquisition",
        "Outside handling note",
        "EX-1",
    ] {
        assert!(!rtf.contains(excluded));
    }
    call(&a, &t, &change(&batch), action("retired"), 200).await;
    call(&a, &t, &route(&f), Value::Null, 409).await;
    assert_eq!(state(&a, &t).await[FILE][0]["status"], "retired");
    let input = removal(&a, &t, &cl).await;
    let restored = call(&a, &t, UNPAIR, input.clone(), 200).await;
    assert_eq!(restored["status"], "approved");
    assert_eq!(restored["expires_at"], f["expires_at"]);
    assert_eq!(restored, call(&a, &t, UNPAIR, input, 200).await);
    submit(&a, &t, &cl, 409).await;
}
#[tokio::test]
async fn claim_275_changed_data_cancels_download_and_rolls_back_recording_but_allows_retirement() {
    let (a, t, db) = demo_with_admin().await;
    let (cl, batch, f) = fixture(&a, &t, false).await;
    call(&a, &t, &route(&f), Value::Null, 200).await;
    db.lock()
        .unwrap()
        .execute("UPDATE files SET content=?", [b"\x89PNG\r\n\x1a\naltered"])
        .unwrap();
    call(&a, &t, &route(&f), Value::Null, 409).await;
    call(&a, &t, &change(&batch), handoff(&f), 409).await;
    let view = state(&a, &t).await;
    assert_eq!(view["claims"][0]["status"], "ready");
    assert_eq!(view["claim_files"][0]["status"], "prepared");
    assert_eq!(view[FILE][0]["status"], "prepared");
    assert_eq!(row_for(&a, &t, &cl).await["stage"], "paired");
    call(&a, &t, &change(&batch), action("retired"), 200).await;
    call(&a, &t, UNPAIR, removal(&a, &t, &cl).await, 200).await;
}
#[tokio::test]
async fn claim_275_profile_or_expiry_requires_fresh_approval_check() {
    for expiry in [false, true] {
        let (a, t, db) = demo_with_admin().await;
        let (cl, batch, f) = fixture(&a, &t, false).await;
        call(&a, &t, &route(&f), Value::Null, 200).await;
        if expiry {
            db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.expires_at','2020-01-01T00:00:00Z') WHERE id=? AND kind='claim_attachment_events'",[f["event_id"].as_i64().unwrap()]).unwrap();
        } else {
            let mut p = profile(&json!({"id":cl["plan_id"]}));
            p["last_id"] = f["profile_id"].clone();
            p["values"]["receiver"] = json!("CHANGED");
            call(&a, &t, PROFILES, p, 200).await;
        }
        call(&a, &t, &route(&f), Value::Null, 409).await;
        call(&a, &t, &change(&batch), handoff(&f), 409).await;
        call(&a, &t, &change(&batch), action("retired"), 200).await;
        call(&a, &t, UNPAIR, removal(&a, &t, &cl).await, 200).await;
    }
}
