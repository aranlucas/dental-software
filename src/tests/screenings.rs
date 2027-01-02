use super::implants::state;
use super::ortho::{call, date_at};
use super::*;
const SIGN: &str = "/api/screenings/sign";
const KIND: &str = "sextant_screenings";
fn event(scheme: &str) -> Value {
    let scores = ["ur", "ua", "ul", "lr", "la", "ll"]
        .into_iter()
        .enumerate()
        .map(|(i, key)| json!({"area":key,"score":i%4,"bleeding":null,"star":false}))
        .collect::<Vec<_>>();
    json!({"patient_id":1,"identity":{"name":"Alex Rivera","dob":"1990-04-12"},"action":"screen","provider":"Dr. Demo","service_date":date_at(-4),"scheme":scheme,"scores":scores,"notes":"Fixture result","plan":"Patient review","owner_id":1,"next_date":date_at(13),"latest_id":null,"request_id":format!("screening-event-fixture-{scheme}"),"confirm":true})
}
fn revised(v: &Value, e: &Value) -> Value {
    let mut q = v.clone();
    q["request_id"] = json!(format!("update-screening-at-{}", e["id"]));
    q["reason"] = json!("Transcription check");
    q["supersedes_id"] = e["id"].clone();
    q["latest_id"] = e["id"].clone();
    q
}
#[tokio::test]
async fn screenings_separate_the_three_methods_keep_zero_and_exclude_gaps_in_wear_totals() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let before = state(&a, &doc).await;
    for scheme in ["PSR", "BPE"] {
        let mut v = event(scheme);
        v["scores"][0]["bleeding"] = json!(false);
        v["scores"][1]["star"] = json!(true);
        v["scores"][2]["score"] = json!(4);
        v["scores"][3]["score"] = json!("X");
        v["scores"][4]["score"] = Value::Null;
        let r = call(&a, &doc, SIGN, v.clone(), 200).await;
        assert_eq!(r, call(&a, &doc, SIGN, v.clone(), 200).await);
        assert_eq!(r["scores"], v["scores"]);
        assert_eq!(r["summary"]["highest"], 4);
        assert_eq!(r["summary"]["marked"], 1);
        assert_eq!(r["summary"]["excluded"], 1);
        assert_eq!(r["summary"]["recorded"], 4);
        assert!(
            r["description"]
                .as_str()
                .unwrap()
                .contains("Upper right · 0 · Bleeding no")
        );
        assert_eq!(r["owner"]["id"], 1);
        v["latest_id"] = r["id"].clone();
        v["request_id"] = json!(format!("duplicate-screen-{scheme}"));
        call(&a, &doc, SIGN, v, 409).await;
    }
    let mut wear = event("BEWE");
    wear["scores"][3]["score"] = Value::Null;
    let r = call(&a, &doc, SIGN, wear, 200).await;
    assert_eq!(r["summary"]["sum"], 4);
    assert_eq!(r["summary"]["maximum"], 15);
    let after = state(&a, &doc).await;
    assert_eq!(
        crate::screenings::open_reviews(after[KIND].as_array().unwrap()),
        3
    );
    for k in [
        "appointments",
        "procedures",
        "perio_exams",
        "ledger",
        "tooth_findings",
    ] {
        assert_eq!(before[k], after[k]);
    }
}
#[tokio::test]
async fn screenings_are_signed_corrected_and_retracted_without_in_place_edits_or_forks() {
    let (a, t, _) = demo_with_admin().await;
    let v = event("PSR");
    let first = call(&a, &t, SIGN, v.clone(), 200).await;
    let mut correction = revised(&v, &first);
    correction["scores"][1]["score"] = json!(4);
    let second = call(&a, &t, SIGN, correction.clone(), 200).await;
    assert_eq!(second["original_id"], first["id"]);
    correction["request_id"] = json!("stale-screening-correction");
    call(&a, &t, SIGN, correction, 409).await;
    let mut later = v.clone();
    later["service_date"] = date_at(0);
    later["owner_id"] = Value::Null;
    later["next_date"] = json!("");
    later["request_id"] = json!("next-psr-screening-later");
    call(&a, &t, SIGN, later.clone(), 409).await;
    later["latest_id"] = second["id"].clone();
    let third = call(&a, &t, SIGN, later, 200).await;
    let records = state(&a, &t).await;
    assert_eq!(
        crate::screenings::open_reviews(records[KIND].as_array().unwrap()),
        0
    );
    let retract = json!({"patient_id":1,"identity":v["identity"],"scheme":"PSR","action":"retract","latest_id":third["id"],"service_date":third["service_date"],"supersedes_id":third["id"],"reason":"Wrong date","request_id":"retract-psr-fixture01","confirm":true});
    let row = call(&a, &t, SIGN, retract, 200).await;
    assert_eq!(row["void"], true);
    let after = state(&a, &t).await;
    assert_eq!(after[KIND][0], first);
    assert_eq!(after[KIND][1], second);
    assert_eq!(
        crate::screenings::open_reviews(after[KIND].as_array().unwrap()),
        1
    );
    let printed = call(
        &a,
        &t,
        "/api/patients/1/clinical-history/print?kind=sextant_screenings",
        Value::Null,
        200,
    )
    .await;
    assert_eq!(printed["total"], 4);
    let display = printed.to_string();
    assert!(
        display.contains("superseded")
            && display.contains("Wrong date")
            && !display.contains("fingerprint")
    );
}
#[tokio::test]
async fn screenings_reject_invalid_codes_flags_owners_visit_claims_and_stale_patient_data() {
    let (a, t, _) = demo_with_admin().await;
    let v = event("BPE");
    for (path, value, status) in [
        ("/scores/3/score", json!(-1), 422),
        ("/scores/1/score", json!(5), 422),
        ("/scores/1/score", json!(2.5), 422),
        ("/scores/1/score", json!("0"), 422),
        ("/scores/1/area", json!("ur"), 422),
        ("/scores/2/bleeding", json!("no"), 422),
        ("/scores/5/star", json!(1), 422),
        ("/scores", json!([]), 422),
        ("/scheme", json!("bpe"), 422),
        ("/identity/name", json!("Stale"), 409),
        ("/service_date", date_at(1), 422),
        ("/next_date", date_at(-5), 422),
        ("/next_date", json!(""), 422),
        ("/owner_id", json!(999999), 422),
        ("/confirm", json!(false), 422),
    ] {
        let mut bad = v.clone();
        *bad.pointer_mut(path).unwrap() = value;
        call(&a, &t, SIGN, bad, status).await;
    }
    for (key, value, status) in [
        ("health_review_id", json!(2), 409),
        ("medical_snapshot", json!({"new":true}), 409),
        ("appointment_id", json!(5), 422),
        ("appointment_id", json!(2), 409),
        ("claim_id", json!(2), 422),
        ("recorded_by", json!("Other"), 422),
    ] {
        let mut bad = v.clone();
        bad[key] = value;
        call(&a, &t, SIGN, bad, status).await;
    }
    for (k, value) in [
        ("score", json!("X")),
        ("star", json!(true)),
        ("bleeding", json!(false)),
        ("score", json!(4)),
    ] {
        let mut bad = event("BEWE");
        bad["scores"][1][k] = value;
        call(&a, &t, SIGN, bad, 422).await;
    }
    let mut blank = v.clone();
    blank["scores"][1]["score"] = Value::Null;
    blank["notes"] = json!("");
    call(&a, &t, SIGN, blank.clone(), 422).await;
    blank["notes"] = json!("Review");
    blank["scores"][1]["star"] = json!(true);
    call(&a, &t, SIGN, blank, 422).await;
    let mut missed = v.clone();
    missed["scores"][2]["score"] = json!("X");
    missed["scores"][2]["bleeding"] = json!(false);
    call(&a, &t, SIGN, missed, 422).await;
    assert_eq!(state(&a, &t).await[KIND], json!([]));
}
#[tokio::test]
async fn screenings_protect_access_and_accept_only_a_current_same_day_final_chart() {
    let (a, t, _) = demo_with_admin().await;
    let mut v = event("PSR");
    let restricted = super::permissions::setup(&a, &t, "clinician", json!(["clinical"])).await;
    call(&a, &restricted, SIGN, v.clone(), 403).await;
    let sites=["MB","B","DB","ML","L","DL"].into_iter().map(|site|json!({"site":site,"probing_depth_mm":2,"gingival_margin_mm":0,"bleeding":false,"suppuration":null})).collect::<Vec<_>>();
    let exam=call(&a,&t,"/api/perio-exams/create",json!({"patient_id":1,"exam_date":v["service_date"],"provider":"Dr. Demo","teeth":[{"tooth":"1","missing":false,"mobility":null,"furcation":null,"sites":sites}]}),201).await;
    v["chart"] = json!({"id":exam["id"],"revision":exam["revision"]});
    call(&a, &t, SIGN, v.clone(), 409).await;
    let done = call(
        &a,
        &t,
        &format!("/api/perio-exams/{}/finalize", exam["id"]),
        json!({"patient_id":1,"revision":exam["revision"]}),
        200,
    )
    .await;
    v["chart"]["revision"] = done["revision"].clone();
    let mut bad = v.clone();
    bad["service_date"] = date_at(-2);
    call(&a, &t, SIGN, bad, 409).await;
    let r = call(&a, &t, SIGN, v.clone(), 200).await;
    assert_eq!(r["chart"]["id"], done["id"]);
    call(
        &a,
        &t,
        "/api/perio-exams/create",
        json!({"patient_id":1,"corrects_id":exam["id"],"correction_reason":"Reviewing chart"}),
        201,
    )
    .await;
    call(&a, &t, SIGN, revised(&v, &r), 409).await;
    for role in ["receptionist", "billing", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, SIGN, v.clone(), 403).await;
        let s = state(&a, &token).await;
        if role == "read_only" {
            assert_eq!(s[KIND][0], r)
        } else {
            assert!(s.get(KIND).is_none() || s[KIND] == json!([]));
        }
    }
}
