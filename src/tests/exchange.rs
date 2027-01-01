use super::*;
const QUEUE: &str = "/api/exchange/queue";
const PROFILE: &str = "/api/exchange/profiles";
const DETAILS: &str = "/api/exchange/details";
const PREVIEW: &str = "/api/exchange/preview";
const PREPARE: &str = "/api/exchange/prepare";
async fn post(app: &Router, t: &str, path: &str, body: Value, expected: u16) -> Value {
    let (status, result) = authenticated_request(app, t, "POST", path, body).await;
    assert_eq!(status, expected, "{path} {result}");
    result
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (status, result) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(status, 200, "{path} {result}");
    result
}
pub(super) fn profile(plan: &Value) -> Value {
    json!({"plan_id":plan["id"],"last_id":null,"confirm":true,"values":{"sender":"FICTDEMO","receiver":"TESTRECEIVER","receiver_name":"Example Clearing","payer_id":"DEMO300","organization":"Example Demo Center","tax_id":"000000000","billing_npi":"0000000000","phone":"2095550146","street":"11 Test Place","city":"Exampleston","region":"CA","zip":"900009999","dentist_given":"Toby","dentist_family":"Example","dentist_npi":"0000000010","taxonomy":"000000000X"}})
}
async fn plan(app: &Router, t: &str) -> Value {
    post(
        app,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Dental","plan_name":"PPO"}),
        201,
    )
    .await
}
async fn create(app: &Router, t: &str, p: &Value, id: i64, relationship: &str) -> Value {
    let e=post(app,t,"/api/enrollments",json!({"patient_id":id,"plan_id":p["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-1","relationship":relationship,"effective_date":"2020-01-01"}),201).await;
    let procedure = id + 2;
    post(
        app,
        t,
        &format!("/api/procedures/{procedure}/complete"),
        json!({}),
        200,
    )
    .await;
    let claim = post(
        app,
        t,
        "/api/claims/create",
        json!({"patient_id":id,"enrollment_id":e["id"],"procedure_ids":[procedure]}),
        201,
    )
    .await;
    let (status, result) = authenticated_request(
        app,
        t,
        "PUT",
        &format!("/api/claims/{}/status", claim["id"]),
        json!({"status":"ready"}),
    )
    .await;
    assert_eq!(status, 200, "{result}");
    result
}
fn selection(r: &Value) -> Value {
    json!({"claim_id":r["claim_id"],"source_digest":r["source_digest"],"last_id":r["last_id"],"profile_id":r["profile_id"]})
}
fn reviewed(r: &Value) -> Value {
    let mut v = json!({"claim_id":r["claim_id"],"patient_id":r["patient_id"],"source_digest":r["source_digest"],"last_id":r["last_id"],"confirm":true,"values":{"given":"Alex","family":"Rivera","subscriber_given":"Alex","subscriber_family":"Rivera","street":"123 Fictional St","city":"Conifer","region":"OR","zip":"97000","sex":"U","group":"TEST1","assignment":"Y","release":"I","authorization":"","attachment_ref":"","codes":[{"procedure_id":r["source"]["packet"]["lines"][0]["procedure_id"],"code":"D0000"}],"prior":[]}});
    if r["patient_id"] == 4 {
        v["values"]["given"] = json!("Jamie");
        v["values"]["family"] = json!("Chen")
    }
    v
}
pub(super) async fn ready(app: &Router, t: &str) -> Value {
    let rows = get(app, t, QUEUE).await;
    for row in rows.as_array().unwrap() {
        post(app, t, DETAILS, reviewed(row), 200).await;
    }
    let rows = get(app, t, QUEUE).await;
    json!({"items":rows.as_array().unwrap().iter().map(selection).collect::<Vec<_>>()})
}
fn prepare(v: &Value, p: &Value) -> Value {
    json!({"items":v["items"],"request_id":"EXAMPLE-REQUEST-001","digest":p["digest"],"date":p["batch"]["date"],"time":p["batch"]["time"],"confirm":true})
}
fn path(f: &Value) -> String {
    format!("/api/exchange/files/{}", f["id"])
}
fn action(target: &str) -> Value {
    json!({"target":target,"note":"MANUAL-100","revision":1,"confirm":true})
}
#[tokio::test]
async fn atomic_file_is_repeatable_tracks_dependents_and_posts_no_money() {
    let (app, t, _) = demo_with_admin().await;
    let p = plan(&app, &t).await;
    let cl = create(&app, &t, &p, 1, "self").await;
    create(&app, &t, &p, 4, "child").await;
    post(&app, &t, PROFILE, profile(&p), 200).await;
    let billing = demo_staff(&app, &t, "billing").await;
    let v = ready(&app, &billing).await;
    let before = get(&app, &t, "/api/state").await;
    let preview = post(&app, &billing, PREVIEW, v.clone(), 200).await;
    assert_eq!(before, get(&app, &t, "/api/state").await);
    let payload = preview["data"].as_str().unwrap();
    assert_eq!(&payload[102..106], "T*:~");
    assert_eq!(payload.matches("ST*837*").count(), 2);
    assert!(payload.contains("GE*2*1~"));
    assert!(payload.contains("IEA*1*000000001~"));
    assert!(payload.contains("NM1*QC*1*Chen*Jamie~"));
    assert!(payload.contains("PAT*19~"));
    assert!(payload.contains("SV3*AD:D0000*85.00~"));
    assert!(payload.contains("REF*6R*ENAMEL-3~"));
    for tx in payload.split("ST*837*").skip(1) {
        let (body, trailer) = tx.split_once("SE*").unwrap();
        let count = trailer.split('*').next().unwrap().parse::<usize>().unwrap();
        assert_eq!(count, body.matches('~').count() + 1);
    }
    let input = prepare(&v, &preview);
    let mut forged = input.clone();
    forged["digest"] = json!("incorrect");
    post(&app, &t, PREPARE, forged, 409).await;
    let file = post(&app, &billing, PREPARE, input.clone(), 200).await;
    assert_eq!(file, post(&app, &billing, PREPARE, input, 200).await);
    post(&app, &t, PREVIEW, v, 409).await;
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        &format!("/api/claims/{}/status", cl["id"]),
        json!({"status":"submitted"}),
    )
    .await;
    assert_eq!(s, 409);
    let a = get(&app, &t, "/api/state").await;
    assert_eq!(before["claims"], a["claims"]);
    assert_eq!(a["ledger"], before["ledger"]);
    assert_eq!(get(&app, &billing, &path(&file)).await["data"], payload);
    post(
        &app,
        &billing,
        &(path(&file) + "/status"),
        action("recorded"),
        200,
    )
    .await;
    let a = get(&app, &t, "/api/state").await;
    assert_eq!(a["claims"][1]["status"], "submitted");
    assert_eq!(a["claims"][0]["exchange_file_id"], file["id"]);
    assert_eq!(a["claim_batches"][0]["count"], 2);
    assert_eq!(a["ledger"], before["ledger"]);
    let day = cl["service_date"].as_str().unwrap().replace('-', "");
    let raw = format!(
        "ST*835*01~BPR*I*85*C*CHK************{day}~TRN*1*TEST-A~N1*PR*Fictional Dental~CLP*ENAMEL-{}*1*85*85*0~SVC*AD:D0000*85*85~DTM*472*{day}~REF*6R*ENAMEL-3~SE*9*01~",
        cl["id"]
    );
    let advice = post(
        &app,
        &billing,
        "/api/era/import",
        json!({"content":raw,"confirm":true}),
        200,
    )
    .await;
    let matches = get(
        &app,
        &billing,
        &format!("/api/era/{}/matches", advice["id"]),
    )
    .await;
    assert_eq!(matches["rows"][0]["candidates"][0]["claim_id"], cl["id"]);
}
#[tokio::test]
async fn revisions_and_conflicting_file_profiles_force_recheck_and_allow_retirement() {
    let (app, t, _) = demo_with_admin().await;
    let p = plan(&app, &t).await;
    create(&app, &t, &p, 1, "self").await;
    let old = post(&app, &t, PROFILE, profile(&p), 200).await;
    let v = ready(&app, &t).await;
    let preview = post(&app, &t, PREVIEW, v.clone(), 200).await;
    let f = post(&app, &t, PREPARE, prepare(&v, &preview), 200).await;
    let mut next = profile(&p);
    next["values"]["payer_id"] = json!("DEMO400");
    post(&app, &t, PROFILE, next.clone(), 409).await;
    next["last_id"] = old["id"].clone();
    post(&app, &t, PROFILE, next, 200).await;
    let path = path(&f);
    let status = path.clone() + "/status";
    post(&app, &t, &status, action("recorded"), 409).await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["claim_files"][0]["status"], "prepared");
    assert_eq!(s["claims"][0]["status"], "ready");
    post(&app, &t, &status, action("retired"), 200).await;
    assert_eq!(get(&app, &t, &path).await["data"], preview["data"]);
    post(&app, &t, PREVIEW, v, 409).await;
    let current = get(&app, &t, QUEUE).await;
    let preview = post(
        &app,
        &t,
        PREVIEW,
        json!({"items":[selection(&current[0])]}),
        200,
    )
    .await;
    assert!(preview["data"].as_str().unwrap().contains("DEMO400~"));
    assert_eq!(preview["batch"]["control"], 2);
}
#[tokio::test]
async fn validation_rejects_mixed_profiles_delimiters_unauthorized_and_stale_edits() {
    let (app, t, _) = demo_with_admin().await;
    let billing = demo_staff(&app, &t, "billing").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let read = demo_staff(&app, &t, "read_only").await;
    let p = plan(&app, &t).await;
    let q = plan(&app, &t).await;
    create(&app, &t, &p, 1, "self").await;
    create(&app, &t, &q, 4, "child").await;
    post(&app, &billing, PROFILE, profile(&p), 403).await;
    let mut bad = profile(&p);
    bad["values"]["receiver"] = json!("BAD~NAME");
    post(&app, &t, PROFILE, bad, 422).await;
    let (s, _) = authenticated_request(&app, &desk, "GET", QUEUE, Value::Null).await;
    assert_eq!(s, 403);
    let first = get(&app, &read, QUEUE).await;
    let a = reviewed(&first[0]);
    post(&app, &read, DETAILS, a.clone(), 403).await;
    let mut bad = a.clone();
    bad["values"]["street"] = json!("HERE*D4");
    post(&app, &t, DETAILS, bad, 422).await;
    let mut bad = a.clone();
    bad["values"]["codes"][0]["procedure_id"] = json!(6);
    post(&app, &t, DETAILS, bad, 422).await;
    post(&app, &t, PROFILE, profile(&p), 200).await;
    post(&app, &t, PROFILE, profile(&q), 200).await;
    let v = ready(&app, &t).await;
    post(&app, &t, DETAILS, a, 409).await;
    post(&app, &t, PREVIEW, v, 422).await;
    let s = get(&app, &desk, "/api/state").await;
    assert_eq!(s["exchange_profiles"], json!([]));
    assert_eq!(s["claim_file_details"], json!([]));
}
#[tokio::test]
async fn secondary_file_uses_reviewed_prior_reimbursement_and_balanced_reason_codes() {
    let (app, t, _) = demo_with_admin().await;
    let primary = plan(&app, &t).await;
    let second = post(
        &app,
        &t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Secondary","plan_name":"Dental"}),
        201,
    )
    .await;
    let p = create(&app, &t, &primary, 1, "self").await;
    let id = &p["id"];
    let (s, _) = authenticated_request(
        &app,
        &t,
        "PUT",
        &format!("/api/claims/{id}/status"),
        json!({"status":"submitted"}),
    )
    .await;
    assert_eq!(s, 200);
    let payment = post(
        &app,
        &t,
        &format!("/api/claims/{id}/receive"),
        json!({"amount_cents":5000}),
        200,
    )
    .await;
    post(&app,&t,&format!("/api/claims/{id}/outcomes"),json!({"expected":payment,"revision":0,"lines":[{"procedure_id":3,"payment_cents":5000,"writeoff_cents":0,"deductible_cents":0}],"note":"Test payment"}),200).await;
    let e=post(&app,&t,"/api/enrollments",json!({"patient_id":1,"plan_id":second["id"],"subscriber_name":"Alex Rivera","subscriber_id":"EX-22","priority":2,"effective_date":"2020-01-01"}),201).await;
    let c = post(
        &app,
        &t,
        "/api/claims/create",
        json!({"patient_id":1,"enrollment_id":e["id"],"procedure_ids":[3]}),
        201,
    )
    .await;
    let coordination = get(&app, &t, "/api/cob/queue").await;
    let q = coordination["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["claim_id"] == c["id"])
        .unwrap();
    post(&app,&t,"/api/cob/review",json!({"patient_id":1,"claim_id":c["id"],"expected":q["assessment"],"prior_id":null,"note":"Prior reviewed","confirm":true,"request_id":"review-of-prior-results"}),200).await;
    post(&app, &t, PROFILE, profile(&second), 200).await;
    let data = get(&app, &t, QUEUE).await;
    assert_eq!(data[0]["source"]["prior"][0]["paid_cents"], 5000);
    let mut request = reviewed(&data[0]);
    request["values"]["prior"] = json!([{"enrollment_id":p["enrollment_id"],"payer_id":"EXTERNAL1","given":"Alex","family":"Rivera","response_date":p["service_date"],"adjustments":[{"group":"PR","reason":"2","amount_cents":3499}]}]);
    post(&app, &t, DETAILS, request.clone(), 422).await;
    request["values"]["prior"][0]["adjustments"][0]["amount_cents"] = json!(3500);
    post(&app, &t, DETAILS, request, 200).await;
    let q = get(&app, &t, QUEUE).await;
    let prepared = post(&app, &t, PREVIEW, json!({"items":[selection(&q[0])]}), 200).await;
    let data = prepared["data"].as_str().unwrap();
    for check in [
        "SBR*S*18*",
        "CAS*PR*2*35.00~",
        "AMT*D*50.00~",
        "Fictional Dental*****PI*EXTERNAL1~",
    ] {
        assert!(data.contains(check), "{check}")
    }
}
pub(super) async fn recorded(app: &Router, t: &str, count: usize) -> Value {
    let p = plan(app, t).await;
    create(app, t, &p, 1, "self").await;
    if count == 2 {
        create(app, t, &p, 4, "child").await;
    }
    post(app, t, PROFILE, profile(&p), 200).await;
    record_ready(app, t, 1).await
}
pub(super) async fn record_ready(app: &Router, t: &str, seq: i64) -> Value {
    let v = ready(app, t).await;
    let preview = post(app, t, PREVIEW, v.clone(), 200).await;
    let mut input = prepare(&v, &preview);
    input["request_id"] = json!(format!("EXAMPLE-TRANSFER-{seq}"));
    let file = post(app, t, PREPARE, input, 200).await;
    let mut recorded = action("recorded");
    recorded["note"] = json!(format!("SEPARATE-HANDOFF-{seq}"));
    post(app, t, &(path(&file) + "/status"), recorded, 200).await
}
fn services(row: &Value, values: Value) -> Value {
    let mut v = reviewed(row);
    v["values"]["codes"][0]
        .as_object_mut()
        .unwrap()
        .extend(values.as_object().unwrap().clone());
    v
}
async fn preview_service(app: &Router, t: &str) -> (Value, Value) {
    let q = get(app, t, QUEUE).await;
    let batch = json!({"items":[selection(&q[0])]});
    let preview = post(app, t, PREVIEW, batch.clone(), 200).await;
    (batch, preview)
}
#[tokio::test]
async fn exchange_charted_surface_is_fixed_and_single_occurrence_has_no_count() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    let (status, msg) = authenticated_request(
        &a,
        &t,
        "PUT",
        "/api/procedures/3",
        json!({"tooth":"3","surfaces":"MO"}),
    )
    .await;
    assert_eq!(status, 200, "{msg}");
    create(&a, &t, &p, 1, "self").await;
    post(&a, &t, PROFILE, profile(&p), 200).await;
    let q = get(&a, &t, QUEUE).await;
    for entry in [
        json!({"area":"20"}),
        json!({"area":"02"}),
        json!({"area":"not real"}),
        json!({"sites":["3"]}),
        json!({"sites":["1","3"]}),
        json!({"surfaces":"M"}),
        json!({"count":1}),
        json!({"placement":"skip"}),
    ] {
        post(&a, &t, DETAILS, services(&q[0], entry), 422).await;
    }
    post(
        &a,
        &t,
        DETAILS,
        services(&q[0], json!({"area":"10","placement":"I"})),
        200,
    )
    .await;
    let (_, preview) = preview_service(&a, &t).await;
    let out = preview["data"].as_str().unwrap().replace("\r\n", "");
    assert!(
        out.contains("SV3*AD:D0000*85.00**10*I~TOO*JP*3*M:O~REF*6R*ENAMEL-3~"),
        "{out}"
    );
}
#[tokio::test]
async fn exchange_multi_tooth_line_preserves_identifiers_and_uses_estimated_date() {
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    create(&a, &t, &p, 1, "self").await;
    post(&a, &t, PROFILE, profile(&p), 200).await;
    let q = get(&a, &t, QUEUE).await;
    for bad in [
        json!({"sites":["1","1"]}),
        json!({"sites":["1~SV3"]}),
        json!({"sites":["01"]}),
        json!({"sites":["1",3]}),
        json!({"sites":[1]}),
        json!({"sites":null}),
        json!({"sites":"12"}),
        json!({"area":"40","sites":["K"]}),
        json!({"area":"10","sites":["59"]}),
        json!({"area":"02","sites":["JS"]}),
        json!({"placement":"R"}),
        json!({"placement":"R","prior_date":"2000-02-31","date_kind":"actual"}),
        json!({"placement":"R","prior_date":"1900-01-01","date_kind":"estimated"}),
        json!({"placement":"R","prior_date":"2099-01-01","date_kind":"actual"}),
        json!({"placement":"R","prior_date":"2000-02-01","date_kind":" estimated"}),
        json!({"placement":"I","prior_date":"2000-01-05","date_kind":"actual"}),
        json!({"placement":"I*3"}),
        json!({"registration_id":0}),
        json!({"area":"00*"}),
    ] {
        post(&a, &t, DETAILS, services(&q[0], bad), 422).await;
    }
    let line = json!({"sites":["31","30","21","19","18","K","82","TS"],"area":"02","placement":"R","prior_date":"2011-05-23","date_kind":"estimated"});
    post(&a, &t, DETAILS, services(&q[0], line), 200).await;
    let (_, preview) = preview_service(&a, &t).await;
    let out = preview["data"].as_str().unwrap().replace("\r\n", "");
    assert!(out.contains("SV3*AD:D0000*85.00**02*R~TOO*JP*31~TOO*JP*30~TOO*JP*21~TOO*JP*19~TOO*JP*18~TOO*JP*K~TOO*JP*82~TOO*JP*TS~DTP*139*D8*20110523~REF*6R*ENAMEL-3~"));
    assert_eq!(out.matches("SV3*").count(), 1);
    assert_eq!(preview["batch"]["total_cents"], 8500);
}
#[tokio::test]
async fn exchange_linked_registration_requires_review_and_changes_invalidate_prepared_file() {
    use super::prostheses::{PATH, correct, registration};
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    create(&a, &t, &p, 1, "self").await;
    post(&a, &t, PROFILE, profile(&p), 200).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let old = get(&a, &billing, QUEUE).await;
    let mut v = registration();
    v["details"]["placement"] = json!("replacement");
    v["details"]["replacement_reason"] = json!("Private notes");
    v["details"]["prior_date"] = json!("2019-03-20");
    let device = post(&a, &t, PATH, v, 200).await;
    post(&a, &billing, DETAILS, reviewed(&old[0]), 409).await;
    let q = get(&a, &billing, QUEUE).await;
    let projection = &q[0]["source"]["packet"]["lines"][0]["prosthesis"];
    assert_eq!(projection["registration_id"], device["id"]);
    assert_eq!(projection["prior_date"], "2019-03-20");
    for field in [
        "notes",
        "serial",
        "provider",
        "replacement_reason",
        "material",
        "fixture_details",
        "laboratory",
        "implant_ids",
        "request_id",
    ] {
        assert!(projection.get(field).is_none());
    }
    assert_eq!(
        get(&a, &billing, "/api/state").await["prostheses"],
        json!([])
    );
    let good = json!({"sites":["8","9","10"],"area":"01","registration_id":device["id"],"placement":"R","prior_date":"2019-03-20","date_kind":"actual"});
    for (k, v) in [
        ("placement", json!("I")),
        ("registration_id", json!(0)),
        ("sites", json!(["7"])),
        ("area", json!("02")),
        ("date_kind", json!("estimated")),
        ("prior_date", json!("2018-08-20")),
    ] {
        let mut bad = good.clone();
        bad[k] = v;
        post(&a, &billing, DETAILS, services(&q[0], bad), 422).await;
    }
    post(&a, &billing, DETAILS, reviewed(&q[0]), 422).await;
    post(&a, &billing, DETAILS, services(&q[0], good), 200).await;
    let (batch, preview) = preview_service(&a, &billing).await;
    assert!(
        preview["data"]
            .as_str()
            .unwrap()
            .contains("DTP*441*D8*20190320~")
    );
    let f = post(&a, &billing, PREPARE, prepare(&batch, &preview), 200).await;
    post(&a, &t, PATH, correct(&device, 1, true), 200).await;
    post(
        &a,
        &billing,
        &(path(&f) + "/status"),
        action("recorded"),
        409,
    )
    .await;
    post(
        &a,
        &billing,
        &(path(&f) + "/status"),
        action("retired"),
        200,
    )
    .await;
    post(&a, &billing, PREVIEW, batch, 409).await;
    let s = get(&a, &t, "/api/state").await;
    assert_eq!(s["claims"][0]["status"], "ready");
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(get(&a, &billing, &path(&f)).await["data"], preview["data"]);
}
#[tokio::test]
async fn exchange_allows_a_reviewed_nonplacement_service_on_a_linked_registration() {
    use super::prostheses::{PATH, registration};
    let (a, t, _) = demo_with_admin().await;
    let p = plan(&a, &t).await;
    create(&a, &t, &p, 1, "self").await;
    post(&a, &t, PROFILE, profile(&p), 200).await;
    let device = post(&a, &t, PATH, registration(), 200).await;
    let q = get(&a, &t, QUEUE).await;
    post(
        &a,
        &t,
        DETAILS,
        services(
            &q[0],
            json!({"registration_id":device["id"],"placement":"skip"}),
        ),
        200,
    )
    .await;
    let (_, preview) = preview_service(&a, &t).await;
    assert!(
        preview["data"]
            .as_str()
            .unwrap()
            .replace("\r\n", "")
            .contains("SV3*AD:D0000*85.00~REF*6R*ENAMEL-3~")
    );
}
