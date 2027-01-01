use super::estimate_files::{handoff, preview, start};
use super::ortho::{call, date_at};
use super::predet::{quote, status};
use super::*;

fn route(r: &Value, part: &str) -> String {
    format!("/api/predet/{}/pricing{part}", r["id"])
}
fn complete(body: &str) -> String {
    format!("{body}SE*{}*0001~", body.matches('~').count() + 1)
}
fn file(r: &Value) -> String {
    let body = format!(
        "ST*835*0001~BPR*H*0*C*NON************{}~TRN*1*SIM-PR-1~N1*PR*Fictional Dental*PI*DEMO300~N1*PE*Example Demo Center*XX*0000000000~N3*Unused address~CLP*ENAMEL-EST-{}*25*85*0*25*12*PAYER22~NM1*QC*1*RIVERA*ALEX****MI*XX-1~REF*G3*EST-22~SVC*AD:D0000*85*0~DTM*472*19000101~CAS*OA*101*52~CAS*PR*1*12**2*13~CAS*CO*45*8~REF*6R*ENAMEL-EST-3~",
        Local::now().date_naive().format("%Y%m%d"),
        r["id"]
    );
    complete(&body)
}
fn changed(data: &Value, before: &str, after: &str) -> Value {
    let mut v = data.clone();
    let s = v["content"].as_str().unwrap().split_once("SE*").unwrap().0;
    assert!(s.contains(before));
    v["content"] = json!(complete(&s.replace(before, after)));
    v
}
async fn sent(a: &Router, t: &str) -> (Value, Value) {
    let (r, _) = start(a, t).await;
    let (_, v) = preview(a, t, &r).await;
    let f = call(
        a,
        t,
        &format!("/api/exchange/estimates/{}/prepare", r["id"]),
        v,
        200,
    )
    .await;
    call(
        a,
        t,
        &format!("/api/exchange/estimate-files/{}/status", f["id"]),
        handoff(&f),
        200,
    )
    .await;
    let data = json!({"patient_id":1,"revision":2,"file_id":f["id"],"received_on":date_at(0),"effective":date_at(0),"expires":date_at(120),"note":"Fictional review","content":file(&r)});
    (r, data)
}
async fn confirmed(a: &Router, t: &str, r: &Value, mut data: Value) -> Value {
    let p = call(a, t, &route(r, "-preview"), data.clone(), 200).await;
    data["digest"] = p["digest"].clone();
    data["request_id"] = json!("pricing-only-835-demo");
    data["confirm"] = json!(true);
    data
}
#[tokio::test]
async fn pricing_anticipates_benefits_and_keeps_them_out_of_the_ledger() {
    let (a, t, _) = demo_with_admin().await;
    let (r, data) = sent(&a, &t).await;
    let b = demo_staff(&a, &t, "billing").await;
    let v = confirmed(&a, &b, &r, data).await;
    let snap = call(&a, &b, "/api/state", Value::Null, 200).await;
    assert_eq!(snap["predeterminations"][0]["status"], "sent");
    assert_eq!(snap["estimate_pricing"], json!([]));
    let path = route(&r, "");
    let wrong = changed(&v, "*101*52~", "*101*50~").to_owned();
    let wrong = changed(&wrong, "*45*8~", "*45*10~");
    call(&a, &b, &path, wrong, 409).await;
    let saved = call(&a, &b, &path, v.clone(), 200).await;
    assert_eq!(saved["estimate"]["reference"], "EST-22");
    assert_eq!(saved["estimate"]["benefit_cents"], 5200);
    assert_eq!(saved["estimate"]["patient_cents"], 2500);
    assert_eq!(saved["estimate"]["reduction_cents"], 800);
    assert_eq!(saved["estimate"]["deductible_cents"], 1200);
    assert_eq!(saved["advice"]["claims"][0]["payer_reference"], "PAYER22");
    for secret in ["N3*", "Unused address", "ST*835", "BPR*"] {
        assert!(!saved.to_string().contains(secret))
    }
    assert_eq!(saved, call(&a, &b, &path, v.clone(), 200).await);
    call(&a, &t, &path, v, 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    for k in [
        "ledger",
        "claims",
        "remittances",
        "electronic_advice",
        "preauthorizations",
        "claim_files",
    ] {
        assert_eq!(s[k], json!([]), "{k}")
    }
    assert_eq!(s["procedures"][0]["status"], "planned");
    let q = &s["predeterminations"][0];
    assert_eq!(q["status"], "quoted");
    assert_eq!(q["estimate"], saved["estimate"]);
    assert_eq!(q["events"][1]["pricing_id"], saved["id"]);
    let next = call(&a, &t, &status(q), quote(q), 200).await;
    assert_eq!(next["events"][1]["estimate"], saved["estimate"]);
    assert_eq!(next["estimate"]["reference"], "EST-17");
}
#[tokio::test]
async fn pricing_supports_a_fully_excluded_service_without_oa_and_manual_reference_when_missing() {
    let (a, t, _) = demo_with_admin().await;
    let (r, v) = sent(&a, &t).await;
    let mut v = changed(
        &v,
        "CAS*OA*101*52~CAS*PR*1*12**2*13~CAS*CO*45*8~",
        "CAS*PR*204*85*1~",
    );
    v = changed(&v, "*25*85*0*25*12", "*25*85*0*85*12");
    v = changed(&v, "REF*G3*EST-22~", "");
    call(&a, &t, &route(&r, "-preview"), v.clone(), 422).await;
    v["reference"] = json!("MANUAL-23");
    let payload = confirmed(&a, &t, &r, v).await;
    let q = call(&a, &t, &route(&r, ""), payload, 200).await;
    assert_eq!(q["estimate"]["lines"][0]["decision"], "excluded");
    assert_eq!(q["estimate"]["benefit_cents"], 0);
    assert_eq!(q["estimate"]["patient_cents"], 8500);
    assert_eq!(q["estimate"]["reference"], "MANUAL-23");
}
#[tokio::test]
async fn pricing_checks_all_parties_control_amount_dates_and_nonpayment_intent() {
    let (a, t, _) = demo_with_admin().await;
    let (r, v) = sent(&a, &t).await;
    let route = route(&r, "-preview");
    for (a1, b1) in [
        ("*H*0*C*NON", "*I*1*C*CHK"),
        ("*H*0*C*NON", "*H*0*C*ACH"),
        ("*25*85", "*1*85"),
        ("*25*85*0", "*25*85*1"),
        ("Fictional Dental", "Wrong payer"),
        ("DEMO300", "DEMO200"),
        ("Example Demo Center", "Another demo"),
        ("*0000000000", "*0000000001"),
        ("RIVERA", "TAYLOR"),
        ("XX-1", "XX-2"),
        (
            "REF*G3*EST-22",
            "NM1*IL*1*OTHER*ALEX****MI*XX-1~REF*G3*EST-22",
        ),
        ("*PI*DEMO300", "**DEMO300"),
        ("*XX*0000000000", "**0000000000"),
        ("CLP*ENAMEL-EST-", "CLP*ENAMEL-"),
        ("REF*6R*ENAMEL-EST-3~", "REF*6R*ENAMEL-EST-4~"),
        ("REF*6R*ENAMEL-EST-3~", ""),
        ("D0000", "D0001"),
        ("*0*25*12", "*0*24*12"),
        ("19000101", "20230202"),
        ("OA*101*52", "OA*101*53"),
        ("OA*101*52", "OA*22*52"),
        ("OA*101*52", "OA*101*0**101*52"),
        ("CAS*PR*1*12", "CAS*PR*96*12"),
        ("CAS*CO*45*8", "CAS*CO*42*8"),
        ("SVC*AD:D0000*85*0", "SVC*AD:D0000*85*1"),
        ("DTM*472", "REF*G3*EST-91~DTM*472"),
        ("N3*Unused address", "PLB*DEMO*1234"),
        ("N3*Unused address", "CLP*OTHER*1*85*85*0*12*DEMO"),
    ] {
        call(&a, &t, &route, changed(&v, a1, b1), 422).await;
    }
    let mut changed_id = v.clone();
    changed_id["patient_id"] = json!(4);
    call(&a, &t, &route, changed_id, 422).await;
    let mut other = v.clone();
    other["reference"] = json!("conflicting");
    call(&a, &t, &route, other, 422).await;
    let msg = call(
        &a,
        &t,
        "/api/era/import",
        json!({"content":v["content"],"confirm":true}),
        422,
    )
    .await;
    assert!(msg["error"].as_str().unwrap().contains("pricing-only"));
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["electronic_advice"], json!([]));
    assert_eq!(s["estimate_pricing"], json!([]));
    assert_eq!(s["predeterminations"][0]["status"], "sent");
}
#[tokio::test]
async fn pricing_enforces_claim_rights_and_optimistic_concurrency() {
    let (a, t, _) = demo_with_admin().await;
    let (r, v) = sent(&a, &t).await;
    let payload = confirmed(&a, &t, &r, v.clone()).await;
    let path = route(&r, "");
    let limited = super::permissions::setup(&a, &t, "billing", json!(["claims"])).await;
    call(&a, &limited, &path, payload.clone(), 403).await;
    for role in ["clinician", "receptionist", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, &path, payload.clone(), 403).await;
        call(&a, &token, &route(&r, "-preview"), v.clone(), 403).await;
    }
    call(&a,&t,&status(&r),json!({"patient_id":1,"revision":2,"status":"information","follow_up":date_at(1),"note":"Clarification","confirm":true}),200).await;
    call(&a, &t, &path, payload, 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["estimate_pricing"], json!([]));
    assert_eq!(s["predeterminations"][0]["status"], "information");
}
#[tokio::test]
async fn pricing_does_not_let_status_or_enamel_control_changes_disguise_future_benefits() {
    let (a, t, _) = demo_with_admin().await;
    let d = Local::now().date_naive().format("%Y%m%d").to_string();
    let body = format!(
        "ST*835*0001~BPR*H*0*C*NON************{d}~TRN*1*PRICE-MIX~N1*PR*Fictional Dental~N1*PE*Practice~CLP*OTHER*1*85*0*25*12*PAYER22~NM1*QC*1*RIVERA*ALEX****MI*XX-1~SVC*AD:D0000*85*0~DTM*472*{d}~CAS*OA*101*60~CAS*PR*3*25~"
    );
    let other = body.replace("OA*101*60", "OA*42*10**101*50");
    for content in [complete(&body), complete(&other)] {
        let msg = call(
            &a,
            &t,
            "/api/era/import",
            json!({"content":content,"confirm":true}),
            422,
        )
        .await;
        assert!(msg["error"].as_str().unwrap().contains("Anticipated"));
    }
}
