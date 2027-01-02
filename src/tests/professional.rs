use super::{
    diagnosis as dx, exchange as ex,
    implants::state,
    ortho::{call, date_at},
    *,
};
pub(super) const PROFILE: &str = "/api/exchange/profiles";
pub(super) const QUEUE: &str = "/api/exchange/queue";
pub(super) const DETAILS: &str = "/api/exchange/details";
pub(super) const PREVIEW: &str = "/api/exchange/preview";
pub(super) const PREPARE: &str = "/api/exchange/prepare";

pub(super) async fn plan(a: &Router, t: &str) -> Value {
    call(
        a,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Medical","plan_name":"Local test","is_medical":true}),
        201,
    )
    .await
}
pub(super) async fn service(a: &Router, t: &str, code: &str) -> Value {
    let (s, out) = authenticated_request(
        a,
        t,
        "PUT",
        "/api/procedures/3",
        json!({"medical_code":code}),
    )
    .await;
    assert_eq!(s, 200, "{out}");
    out
}
pub(super) fn profile(p: &Value) -> Value {
    let mut v = ex::profile(p);
    v["format"] = json!("837P");
    v
}
pub(super) async fn setup(a: &Router, t: &str) -> (Value, Value, Value) {
    let plan = plan(a, t).await;
    service(a, t, "X1234").await;
    let claim = ex::create(a, t, &plan, 1, "self").await;
    let current = state(a, t).await["procedures"][0].clone();
    let signed = call(a, t, dx::REVIEW, dx::input(&current), 200).await;
    let profile = call(a, t, PROFILE, profile(&plan), 200).await;
    (claim, signed, profile)
}
pub(super) async fn row(a: &Router, t: &str) -> Value {
    call(a, t, QUEUE, Value::Null, 200).await[0].clone()
}
pub(super) fn details(r: &Value) -> Value {
    let mut d = ex::reviewed(r);
    d["values"]["codes"] = json!([{"procedure_id":3,"code":"X1234","modifiers":["Q1","Q2"],"units":2,"reason":"Local example"}]);
    d["values"]["professional"] = json!({"place":"24","onset":date_at(-3),
       "referring":{"given":"Terry","family":"Fictional","npi":"0000000020"},
       "facility":{"name":"Test Surgery Center","npi":"0000000030","street":"12 Test Street","city":"Example","region":"OR","zip":"970000000"}});
    d["values"]["diagnoses"] = json!(["X99.001", "Z77.777"]);
    d
}
pub(super) async fn ready(a: &Router, t: &str) -> Value {
    let r = row(a, t).await;
    call(a, t, DETAILS, details(&r), 200).await;
    let r = row(a, t).await;
    assert_eq!(r["issues"], json!([]));
    json!({"items":[ex::selection(&r)]})
}
pub(super) async fn prepared(a: &Router, t: &str) -> Value {
    let r = ready(a, t).await;
    let p = call(a, t, PREVIEW, r.clone(), 200).await;
    call(a, t, PREPARE, ex::prepare(&r, &p), 200).await
}
pub(super) async fn record_file(a: &Router, t: &str, f: &Value) -> Value {
    call(
        a,
        t,
        &(ex::path(f) + "/status"),
        ex::action("recorded"),
        200,
    )
    .await
}
#[tokio::test]
async fn professional_file_maps_the_completed_service_without_creating_another_charge() {
    let (a, t, _) = demo_with_admin().await;
    let (claim, _, profile) = setup(&a, &t).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let before = state(&a, &t).await;
    assert_eq!(profile["format"], "837P");
    let source = row(&a, &billing).await;
    assert_eq!(
        source["source"]["packet"]["lines"][0]["medical_code"],
        "X1234"
    );
    assert_eq!(source["source"]["packet"]["professional"], true);
    assert!(!source.to_string().contains("Private fictional review"));
    let items = ready(&a, &billing).await;
    let p = call(&a, &billing, PREVIEW, items.clone(), 200).await;
    assert!(!p.to_string().contains("Local example"));
    assert_eq!(
        row(&a, &billing).await["values"]["codes"][0]["reason"],
        "Local example"
    );
    let raw = p["data"].as_str().unwrap();
    let day = claim["service_date"].as_str().unwrap().replace('-', "");
    assert_eq!(&raw[102..106], "T*:~");
    assert_eq!(raw.matches("005010X222A1").count(), 2);
    for s in [
        "*85.00***24:B:1*Y*A*Y*I~",
        "NM1*DN*1*Fictional*Terry****XX*0000000020~",
        "NM1*77*2*Test Surgery Center*****XX*0000000030~",
        "HI*ABK:X99001*ABF:Z77777~",
        "SV1*HC:X1234:Q1:Q2*85.00*UN*2***1:2~",
        "DTP*431*D8*",
        "REF*6R*ENAMEL-3~",
    ] {
        assert!(raw.contains(s), "{s}");
    }
    assert_eq!(raw.matches(&format!("DTP*472*D8*{day}~")).count(), 1);
    for excluded in [
        "X224",
        "SV3*",
        "TOO*",
        "DN1*",
        "DN2*",
        "DEMO-EXAM",
        "Private fictional review",
        "Local example",
    ] {
        assert!(!raw.contains(excluded), "{excluded}");
    }
    let segments: Vec<_> = raw.trim_end_matches('~').split("~\r\n").collect();
    let se = segments.iter().position(|s| s.starts_with("SE*")).unwrap();
    assert_eq!(segments[se], format!("SE*{}*0001", se - 1));
    let input = ex::prepare(&items, &p);
    let file = call(&a, &billing, PREPARE, input.clone(), 200).await;
    assert_eq!(file, call(&a, &billing, PREPARE, input, 200).await);
    assert_eq!(
        call(&a, &billing, &ex::path(&file), Value::Null, 200).await["data"],
        raw
    );
    call(
        &a,
        &billing,
        DETAILS,
        details(&row(&a, &billing).await),
        409,
    )
    .await;
    record_file(&a, &billing, &file).await;
    let after = state(&a, &t).await;
    assert_eq!(after["ledger"], before["ledger"]);
    assert_eq!(after["procedures"], before["procedures"]);
    let cl = &after["claims"][0];
    assert_eq!(cl["status"], "submitted");
    assert_eq!(cl["export_codes"][0]["code"], "X1234");
    assert!(cl["export_codes"][0].get("reason").is_none());
    assert!(!file.to_string().contains("Local example"));
    assert_eq!(cl["lines"][0]["code"], "DEMO-EXAM");
}
#[tokio::test]
async fn professional_file_enforces_signed_coding_units_scope_and_reviewed_external_locations() {
    let (a, t, _) = demo_with_admin().await;
    let plan = plan(&a, &t).await;
    let billing = demo_staff(&a, &t, "billing").await;
    call(&a, &t, PROFILE, ex::profile(&plan), 422).await;
    call(&a, &billing, PROFILE, profile(&plan), 403).await;
    call(&a, &t, PROFILE, profile(&plan), 200).await;
    ex::create(&a, &t, &plan, 1, "self").await;
    let first = row(&a, &t).await;
    call(&a, &t, DETAILS, details(&first), 422).await;
    let service = &state(&a, &t).await["procedures"][0];
    call(&a, &t, dx::REVIEW, dx::input(service), 200).await;
    call(&a, &t, DETAILS, details(&first), 409).await;
    let r = row(&a, &t).await;
    let valid = details(&r);
    for (path, value) in [
        ("/codes/0/code", json!("X1*34")),
        ("/codes/0/reason", json!(" ")),
        ("/codes/0/procedure_id", json!(6)),
        ("/codes/0/modifiers", json!(["AA", "AA"])),
        ("/codes/0/modifiers", json!(["AA", "BB", "CC", "DD", "EE"])),
        ("/codes/0/modifiers", json!(["Q*"])),
        ("/codes/0/units", json!(0)),
        ("/codes/0/units", json!(1000)),
        ("/codes/0/units", json!(1.2)),
        ("/diagnoses", json!([])),
        ("/diagnoses", json!(["Z77.777", "X99.001"])),
        ("/diagnoses", json!(["X99.001", "Z87.777"])),
        ("/professional/facility", Value::Null),
        ("/professional/onset", date_at(1)),
        ("/professional/onset", json!(" 2022-01-01")),
        ("/professional/onset", json!("1970-01-01")),
        ("/professional/onset", json!("   ")),
        ("/professional/referring/family", json!("Bad~REF")),
        ("/professional/facility/npi", json!("123456789*")),
        ("/professional/place", json!("24*")),
        ("/professional/place", json!("00")),
        ("/professional/facility/zip", json!("ABC")),
    ] {
        let mut v = valid.clone();
        *v["values"].pointer_mut(path).unwrap() = value;
        call(&a, &t, DETAILS, v, 422).await;
    }
    let mut v = valid.clone();
    v["values"]["codes"][0]["tooth"] = json!("8");
    call(&a, &t, DETAILS, v, 422).await;
    let mut v = valid.clone();
    v["values"]["tooth_status_ids"] = json!([]);
    call(&a, &t, DETAILS, v, 422).await;
    let mut v = valid;
    v["values"]["professional"] = json!({"place":"11"});
    call(&a, &billing, DETAILS, v, 200).await;
    let r = row(&a, &billing).await;
    let p = call(
        &a,
        &billing,
        PREVIEW,
        json!({"items":[ex::selection(&r)]}),
        200,
    )
    .await;
    let data = p["data"].as_str().unwrap();
    assert!(!data.contains("NM1*77") && !data.contains("NM1*DN") && !data.contains("DTP*431"));
    assert!(data.contains("11:B:1"));
}
#[tokio::test]
async fn professional_file_binds_the_latest_clinical_review_before_preparing_and_recording() {
    let (a, t, _) = demo_with_admin().await;
    let (_, initial, _) = setup(&a, &t).await;
    let items = ready(&a, &t).await;
    let preview = call(&a, &t, PREVIEW, items.clone(), 200).await;
    let procedure = &state(&a, &t).await["procedures"][0];
    let mut correction = dx::input(procedure);
    correction["request_id"] = json!("review-corrected-301");
    correction["services"][0]["previous_id"] = initial["id"].clone();
    correction["reason"] = json!("Document a replacement review.");
    let corrected = call(&a, &t, dx::REVIEW, correction.clone(), 200).await;
    call(&a, &t, PREPARE, ex::prepare(&items, &preview), 409).await;
    let f = prepared(&a, &t).await;
    correction["request_id"] = json!("review-corrected-302");
    correction["services"][0]["previous_id"] = corrected["id"].clone();
    correction["codes"] = json!([{"code":"Z77.777"}]);
    call(&a, &t, dx::REVIEW, correction, 200).await;
    let uri = ex::path(&f) + "/status";
    call(&a, &t, &uri, ex::action("recorded"), 409).await;
    assert_eq!(state(&a, &t).await["claims"][0]["status"], "ready");
    call(&a, &t, &uri, ex::action("retired"), 200).await;
    assert_eq!(row(&a, &t).await["issues"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn professional_file_limits_signed_diagnoses_in_claim_order_and_preserves_line_order() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    call(&a, &t, PROFILE, profile(&p), 200).await;
    let e=call(&a,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":"DEMO-1","relationship":"self","effective_date":"2000-01-01"}),201).await;
    let mut ids = vec![];
    let mut codes = vec![];
    let mut diagnoses = vec![];
    for i in 0..3 {
        let code = format!("Q010{i}");
        let service=call(&a,&t,"/api/procedures",json!({"patient_id":1,"code":"LOCAL","medical_code":code,"description":"Fictional service","fee_cents":10000}),201).await;
        let mut v = dx::input(&service);
        v["request_id"] = json!(format!("professional-claim-coding-{i}"));
        let signed: Vec<_> = (0..4)
            .map(|j| json!({"code":format!("X9{i}.00{j}")}))
            .collect();
        diagnoses.extend(signed.iter().map(|s| s["code"].clone()));
        v["codes"] = json!(signed);
        call(&a, &t, dx::REVIEW, v, 200).await;
        call(
            &a,
            &t,
            &format!("/api/procedures/{}/complete", service["id"]),
            json!({}),
            200,
        )
        .await;
        ids.push(service["id"].clone());
        codes.push(json!({"code":code,"procedure_id":service["id"],"modifiers":[],"units":1}));
    }
    let claim = call(
        &a,
        &t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":ids}),
        201,
    )
    .await;
    let (s, v) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/claims/{}/status", claim["id"]),
        json!({"status":"ready"}),
    )
    .await;
    assert_eq!(s, 200, "{v}");
    let mut d = details(&row(&a, &t).await);
    d["values"]["codes"] = json!(codes);
    diagnoses.rotate_right(4);
    d["values"]["diagnoses"] = json!(diagnoses);
    let mut over = d.clone();
    over["values"]["diagnoses"]
        .as_array_mut()
        .unwrap()
        .push(json!("Z90.012"));
    call(&a, &t, DETAILS, over, 422).await;
    call(&a, &t, DETAILS, d, 200).await;
    let items = json!({"items":[ex::selection(&row(&a,&t).await)]});
    let preview = call(&a, &t, PREVIEW, items, 200).await;
    let text = preview["data"].as_str().unwrap();
    assert!(
        text.contains("HI*ABK:X92000*ABF:X92001")
            && text.contains("SV1*HC:Q0100*100.00*UN*1***5:6:7:8~")
    );
    assert!(text.contains("SV1*HC:Q0101*100.00*UN*1***9:10:11:12~"));
    assert!(text.contains("SV1*HC:Q0102*100.00*UN*1***1:2:3:4~"));
}
#[tokio::test]
async fn professional_file_acknowledgement_matches_claim_and_implementation_version() {
    let (a, t, _) = demo_with_admin().await;
    setup(&a, &t).await;
    let f = prepared(&a, &t).await;
    record_file(&a, &t, &f).await;
    let path = format!("/api/acknowledge/{}/preview", f["id"]);
    for (group, item, expected) in [
        ("005010X222A1", "005010X222A1", 200),
        ("005010X224A2", "005010X224A2", 422),
        ("005010X222A1", "005010X224A2", 422),
        ("005010X224A2", "005010X222A1", 422),
    ] {
        let content = format!(
            "ST*999*PROF01*005010X231A1~AK1*HC*1*{group}~AK2*837*0001*{item}~IK5*A~AK9*A*1*1*1~SE*6*PROF01~"
        );
        call(&a, &t, &path, json!({"content":content}), expected).await;
    }
}
