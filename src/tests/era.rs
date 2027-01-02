use super::*;
const IMPORT: &str = "/api/era/import";
async fn post(app: &Router, t: &str, path: &str, input: Value, expected: u16) -> Value {
    let (s, res) = authenticated_request(app, t, "POST", path, input).await;
    assert_eq!(s, expected, "{path} {res}");
    res
}
async fn state(app: &Router, t: &str) -> Value {
    authenticated_request(app, t, "GET", "/api/state", json!(null))
        .await
        .1
}
fn date_text() -> String {
    Local::now().date_naive().format("%Y%m%d").to_string()
}
fn file(trace: &str, claims: &str, amount: &str) -> String {
    let body = format!(
        "ST*835*0001~BPR*I*{amount}*C*CHK************{}~TRN*1*{trace}~N1*PR*Example Dental~N1*PE*Northstar Dental~{claims}",
        date_text()
    );
    format!("{body}SE*{}*0001~", body.matches('~').count() + 1)
}
fn advice(id: i64) -> String {
    file(
        "DEMO-001",
        &format!(
            "CLP*ENAMEL-{id}*1*85*50*25*12*PAYER1~NM1*QC*1*RIVERA*ALEX****MI*EX-1~SVC*AD:DEMO-EXAM*85*50~DTM*472*{}~CAS*PR*1*5**2*20~CAS*CO*45*10~REF*6R*ENAMEL-3~LQ*HE*TEST~",
            date_text()
        ),
        "50.00",
    )
}
fn wrapper(s: &str) -> String {
    let isa = "ISA*00*          *00*          *ZZ*FICTIONAL      *ZZ*DEVELOPMENT    *260101*1200*^*00501*000000001*0*T*:~";
    assert_eq!(isa.len(), 106);
    format!("{isa}GS*HP*FICTIONAL*ENAMEL*20260101*1200*1*X*005010X221A1~{s}GE*1*1~IEA*1*000000001~")
}
async fn submitted(app: &Router, t: &str, patient: i64, ids: &[i64]) -> Value {
    let p = post(
        app,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Example Dental","plan_name":"Local"}),
        201,
    )
    .await;
    let enrollment=post(app,t,"/api/enrollments",json!({"patient_id":patient,"plan_id":p["id"],"subscriber_name":"Member","subscriber_id":format!("EX-{patient}"),"effective_date":"2020-01-01"}),201).await;
    for id in ids {
        post(
            app,
            t,
            &format!("/api/procedures/{id}/complete"),
            json!({}),
            200,
        )
        .await;
    }
    let c = post(
        app,
        t,
        "/api/claims/create",
        json!({"patient_id":patient,"enrollment_id":enrollment["id"],"procedure_ids":ids}),
        201,
    )
    .await;
    for target in ["ready", "submitted"] {
        let (status, v) = authenticated_request(
            app,
            t,
            "PUT",
            &format!("/api/claims/{}/status", c["id"]),
            json!({"status":target}),
        )
        .await;
        assert_eq!(status, 200, "{v}");
    }
    c
}
fn input(content: &str) -> Value {
    json!({"content":content,"confirm":true})
}
fn path(era: &Value, action: &str) -> String {
    format!("/api/era/{}/{action}", era["id"])
}
async fn choices(app: &Router, t: &str, era: &Value) -> Value {
    let (s, out) = authenticated_request(app, t, "GET", &path(era, "matches"), Value::Null).await;
    assert_eq!(s, 200, "{out}");
    out
}
fn assignment(id: i64, pid: i64, services: &[i64]) -> Value {
    json!({"claim_id":id,"control":format!("ENAMEL-{id}"),"patient_id":pid,"procedure_ids":services,"manual_review":false})
}
fn plan(id: i64) -> Value {
    json!({"revision":1,"assignments":[assignment(id,1,&[3])],"post_writeoffs":true})
}
#[tokio::test]
async fn test_envelope_reconciles_service_adjustments_and_never_stores_banking_fields() {
    let (app, t, _) = demo_with_admin().await;
    let bill = demo_staff(&app, &t, "billing").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let readonly = demo_staff(&app, &t, "read_only").await;
    let c = submitted(&app, &t, 1, &[3]).await;
    let id = c["id"].as_i64().unwrap();
    let raw = wrapper(&advice(id).replace(
        "CHK************",
        "ACH*CCP*01*123456789*DA*987654321*******",
    ));
    post(&app, &desk, IMPORT, input(&raw), 403).await;
    post(&app, &readonly, IMPORT, input(&raw), 403).await;
    let era = post(&app, &bill, IMPORT, input(&raw), 200).await;
    assert!(!era.to_string().contains("987654321"));
    assert_eq!(era["advice"]["method"], "eft");
    post(&app, &bill, IMPORT, input(&raw), 409).await;
    post(&app, &bill, IMPORT, input(&advice(id)), 409).await;
    assert_eq!(state(&app, &desk).await["electronic_advice"], json!([]));
    let matches = choices(&app, &readonly, &era).await;
    assert_eq!(matches["rows"][0]["candidates"][0]["certain"], true);
    let start = state(&app, &t).await;
    let q = plan(id);
    let review = post(&app, &bill, &path(&era, "preview"), q.clone(), 200).await;
    assert_eq!(review["claims"][0]["balance_after_cents"], 2500);
    assert_eq!(review["claims"][0]["lines"][0]["deductible_cents"], 500);
    assert_eq!(review["allocated_cents"], 5000);
    assert_eq!(review["adjustment_cents"], 1000);
    assert_eq!(state(&app, &t).await, start);
    let mut data = json!({"confirm":true,"plan":q,"review":review});
    data["review"]["deposit_cents"] = json!(123);
    post(&app, &bill, &path(&era, "post"), data.clone(), 409).await;
    assert_eq!(state(&app, &t).await, start);
    data["review"] = review;
    let posted = post(&app, &bill, &path(&era, "post"), data.clone(), 200).await;
    assert_eq!(
        post(&app, &bill, &path(&era, "post"), data, 200).await,
        posted
    );
    let after = state(&app, &t).await;
    assert_eq!(after["remittances"][0]["advice_id"], era["id"]);
    assert_eq!(after["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(after["ledger"][1]["amount_cents"], -5000);
    assert_eq!(after["ledger"][2]["amount_cents"], -1000);
    assert_eq!(after["allocations"].as_array().unwrap().len(), 2);
    assert_eq!(
        after["claim_outcomes"][0]["lines"][0]["writeoff_cents"],
        1000
    );
    assert_eq!(after["electronic_advice"][0]["status"], "posted");
    post(
        &app,
        &t,
        &path(&era, "dismiss"),
        json!({"revision":2,"note":"Should fail"}),
        409,
    )
    .await;
}
#[tokio::test]
async fn ambiguous_lines_require_staff_selection_and_recheck_duplicates() {
    let (app, t, _) = demo_with_admin().await;
    let other=post(&app,&t,"/api/procedures",json!({"patient_id":1,"code":"DEMO-EXAM","description":"Additional service","fee_cents":8500}),201).await;
    let pid = other["id"].as_i64().unwrap();
    let c = submitted(&app, &t, 1, &[3, pid]).await;
    let id = c["id"].as_i64().unwrap();
    let raw = file(
        "SPLIT",
        &format!(
            "CLP*ENAMEL-{id}*1*170*150*20*12*CB~DTM*232*{}~SVC*AD:DEMO-EXAM*85*65~CAS*PR*3*20~SVC*AD:DEMO-EXAM*85*85~",
            date_text()
        ),
        "150",
    );
    let era = post(&app, &t, IMPORT, input(&raw), 200).await;
    let m = choices(&app, &t, &era).await;
    assert_eq!(m["rows"][0]["candidates"][0]["certain"], false);
    assert_eq!(
        m["rows"][0]["candidates"][0]["options"][0]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let mut q = plan(id);
    q["assignments"][0]["procedure_ids"] = json!([3, pid]);
    let path = path(&era, "preview");
    post(&app, &t, &path, q.clone(), 422).await;
    q["assignments"][0]["manual_review"] = json!(true);
    q["assignments"][0]["procedure_ids"] = json!([3, 3]);
    post(&app, &t, &path, q.clone(), 422).await;
    q["assignments"][0]["procedure_ids"] = json!([pid, 3]);
    let summary = post(&app, &t, &path, q, 200).await;
    assert_eq!(summary["claims"][0]["lines"][0]["procedure_id"], pid);
    assert_eq!(summary["reported_writeoff_cents"], 0);
}
#[tokio::test]
async fn unsupported_imbalanced_or_invalid_files_never_create_payment_or_import() {
    let (app, t, _) = demo_with_admin().await;
    let raw = advice(22);
    let original = state(&app, &t).await;
    for data in [
        raw.replace("50.00", "50.01"),
        raw.replace("45*10", "45*0"),
        raw.replace("*1*85*50", "*22*85*50"),
        raw.replace("85*50*25", "85*50*22"),
        raw.replace("472*", "472*222"),
        raw.replace("85*50~", "85*-1~"),
        raw.replace("SVC*AD:", "SVC*HC:"),
        raw.replace("SE*", "SE*000*"),
        raw.replace("TRN*1", "PLB*1"),
        raw.replace("SE*", "ST*835*02~SE*"),
        raw.replace("CHK*", "BOP*"),
        wrapper(&raw).replace("*T*:~", "*P*:~"),
        wrapper(&raw).replace("GE*1*1", "GE*1*2"),
        raw.replace("50.00", "50.000"),
        "ST*835*123~".into(),
    ] {
        post(&app, &t, IMPORT, input(&data), 422).await;
    }
    assert_eq!(state(&app, &t).await, original);
}
#[tokio::test]
async fn mismatched_patient_is_excluded_and_a_denial_opens_follow_up_without_a_receipt() {
    let (app, t, _) = demo_with_admin().await;
    let c = submitted(&app, &t, 1, &[3]).await;
    let id = c["id"].as_i64().unwrap();
    let bad = post(
        &app,
        &t,
        IMPORT,
        input(&advice(id).replace("RIVERA", "OTHER")),
        200,
    )
    .await;
    assert_eq!(
        choices(&app, &t, &bad).await["rows"][0]["candidates"],
        json!([])
    );
    post(&app, &t, &path(&bad, "preview"), plan(id), 409).await;
    post(
        &app,
        &t,
        &path(&bad, "dismiss"),
        json!({"revision":1,"note":"Incorrect member"}),
        200,
    )
    .await;
    let denial = file(
        "DEMO-001",
        &format!(
            "CLP*ENAMEL-{id}*4*85*0*0*12*CB~SVC*AD:DEMO-EXAM*85*0~DTM*472*{}~CAS*CO*97*85~",
            date_text()
        ),
        "0",
    );
    let era = post(&app, &t, IMPORT, input(&denial), 200).await;
    let review = post(&app, &t, &path(&era, "preview"), plan(id), 200).await;
    post(
        &app,
        &t,
        &path(&era, "post"),
        json!({"plan":plan(id),"review":review,"confirm":true}),
        200,
    )
    .await;
    let s = state(&app, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(s["claims"][0]["paid_cents"], 0);
    assert_eq!(s["claim_activities"][0]["open_issue"], "denial");
}
#[tokio::test]
async fn multiple_claims_with_external_controls_require_identity_review_and_post_as_one_check() {
    let (app, t, _) = demo_with_admin().await;
    let c1 = submitted(&app, &t, 1, &[3]).await;
    let c2 = submitted(&app, &t, 4, &[6]).await;
    let i1 = c1["id"].as_i64().unwrap();
    let i2 = c2["id"].as_i64().unwrap();
    let day = date_text();
    let group = format!(
        "CLP*OLD-ONE*1*85*40*45*12*A~NM1*QC*1*RIVERA*ALEX****MI*EX-1~SVC*AD:DEMO-EXAM*85*40~DTM*472*{day}~CAS*PR*2*45~CLP*ENAMEL-{i2}*1*85*50*35*12*B~SVC*AD:DEMO-EXAM*85*50~DTM*472*{day}~CAS*PR*2*35~"
    );
    let missing = post(
        &app,
        &t,
        IMPORT,
        input(&file(
            "NO-ID",
            &group.replace("NM1*QC*1*RIVERA*ALEX****MI*EX-1~", ""),
            "90",
        )),
        200,
    )
    .await;
    assert_eq!(
        choices(&app, &t, &missing).await["rows"][0]["candidates"],
        json!([])
    );
    let era = post(&app, &t, IMPORT, input(&file("GROUP", &group, "90")), 200).await;
    let mut p = plan(i1);
    p["assignments"][0]["control"] = json!("OLD-ONE");
    p["assignments"]
        .as_array_mut()
        .unwrap()
        .push(assignment(i2, 4, &[6]));
    post(&app, &t, &path(&era, "preview"), p.clone(), 422).await;
    p["assignments"][0]["manual_review"] = json!(true);
    let summary = post(&app, &t, &path(&era, "preview"), p.clone(), 200).await;
    assert_eq!(summary["deposit_cents"], 9000);
    assert_eq!(summary["claims"][1]["balance_after_cents"], 3500);
    let mut bad_plan = p.clone();
    bad_plan["assignments"][1]["procedure_ids"] = json!([3]);
    let before = state(&app, &t).await;
    post(
        &app,
        &t,
        &path(&era, "post"),
        json!({"confirm":true,"review":summary,"plan":bad_plan}),
        422,
    )
    .await;
    assert_eq!(state(&app, &t).await, before);
    post(
        &app,
        &t,
        &path(&era, "post"),
        json!({"confirm":true,"review":summary,"plan":p}),
        200,
    )
    .await;
    let after = state(&app, &t).await;
    assert_eq!(
        after["remittances"][0]["links"].as_array().unwrap().len(),
        2
    );
    assert_eq!(after["ledger"].as_array().unwrap().len(), 4);
}
fn professional_advice(id: i64) -> String {
    advice(id)
        .replace("Example Dental", "Fictional Medical*PI*DEMO300")
        .replace("Northstar Dental", "Example Demo Center*XX*0000000000")
        .replace("SVC*AD:DEMO-EXAM*85*50~", "SVC*HC:X1234:Q1:Q2*85*50**2~")
}
#[tokio::test]
async fn professional_responses_reconcile_professional_services_to_the_existing_ledger_once() {
    use super::professional as pro;
    let (a, t, _) = demo_with_admin().await;
    let (claim, _, _) = pro::setup(&a, &t).await;
    let id = claim["id"].as_i64().unwrap();
    let f = pro::prepared(&a, &t).await;
    let billing = demo_staff(&a, &t, "billing").await;
    let raw = wrapper(&professional_advice(id));
    let era = post(&a, &billing, IMPORT, input(&raw), 200).await;
    assert_eq!(
        choices(&a, &billing, &era).await["rows"][0]["candidates"],
        json!([])
    );
    pro::record_file(&a, &t, &f).await;
    let options = choices(&a, &billing, &era).await;
    let match_row = &options["rows"][0]["candidates"][0];
    assert_eq!(match_row["certain"], true);
    assert_eq!(match_row["options"][0][0]["procedure_id"], 3);
    assert_eq!(
        era["advice"]["claims"][0]["lines"][0]["professional"],
        json!({"modifiers":["Q1","Q2"],"units":2})
    );
    assert_eq!(era["advice"]["payer_id"], "DEMO300");
    assert_eq!(era["advice"]["payee_npi"], "0000000000");
    let before = state(&a, &t).await;
    let review = post(&a, &billing, &path(&era, "preview"), plan(id), 200).await;
    assert_eq!(review["claims"][0]["balance_after_cents"], 2500);
    let mut changed = json!({"plan":plan(id),"review":review,"confirm":true});
    changed["review"]["allocated_cents"] = json!(5400);
    post(&a, &billing, &path(&era, "post"), changed, 409).await;
    assert_eq!(state(&a, &t).await, before);
    let request = json!({"plan":plan(id),"review":review,"confirm":true});
    let result = post(&a, &billing, &path(&era, "post"), request.clone(), 200).await;
    assert_eq!(
        post(&a, &billing, &path(&era, "post"), request, 200).await,
        result
    );
    let after = state(&a, &t).await;
    assert_eq!(after["procedures"], before["procedures"]);
    assert_eq!(after["ledger"][0], before["ledger"][0]);
    assert_eq!(after["ledger"].as_array().unwrap().len(), 3);
    assert_eq!(after["ledger"][1]["amount_cents"], -5000);
    assert_eq!(after["ledger"][2]["amount_cents"], -1000);
    assert_eq!(after["claims"][0]["status"], "received");
    assert_eq!(after["remittances"].as_array().unwrap().len(), 1);
    post(&a, &billing, IMPORT, input(&raw), 409).await;
}
#[tokio::test]
async fn professional_responses_block_changed_units_modifiers_qualifier_and_billing_provider() {
    use super::professional as pro;
    let (a, t, _) = demo_with_admin().await;
    let (claim, _, _) = pro::setup(&a, &t).await;
    let id = claim["id"].as_i64().unwrap();
    let f = pro::prepared(&a, &t).await;
    pro::record_file(&a, &t, &f).await;
    let raw = professional_advice(id);
    for broken in [
        raw.replace("X1234:Q1:Q2", "X1234:Q1:Q1"),
        raw.replace("X1234:Q1:Q2", "X1234:Q1:Q3:Q4:Q5:Q6"),
        raw.replace("X1234:Q1:Q2", "X1234:Q"),
        raw.replace("X1234", "Z-123"),
        raw.replace("**2~", "**0~"),
        raw.replace("**2~", "**1000~"),
        raw.replace("**2~", "**1**2~"),
        raw.replace("**2~", "**2*HC:Q9911*2~"),
        raw.replace("**2~", "**2.5~"),
        raw.replace("ENAMEL-3~", "REKEYED~"),
        raw.replace(&format!("CLP*ENAMEL-{id}"), "CLP*OTHER"),
        raw.replace("*PI*DEMO300", ""),
        raw.replace("*XX*0000000000", ""),
        raw.replace("*MI*EX-1", "*ZZ*EX-1"),
        raw.replace("**2~", "**2**2*EXTRA~"),
    ] {
        post(&a, &t, IMPORT, input(&broken), 422).await;
    }
    assert_eq!(state(&a, &t).await["electronic_advice"], json!([]));
    for (i, broken) in [
        raw.replace("X1234", "Z1234"),
        raw.replace("Q1:Q2", "Q2:Q1"),
        raw.replace("Q1:Q2", "Q1"),
        raw.replace("50**2~", "50**1~"),
        raw.replace("HC:X1234:Q1:Q2*85*50**2", "AD:X1234*85*50"),
        raw.replace("HC:X1234:Q1:Q2*85*50**2", "AD:DEMO-EXAM*85*50"),
        raw.replace("ENAMEL-3~", "ENAMEL-6~"),
        raw.replace("PI*DEMO300", "PI*OTHER"),
        raw.replace("XX*0000000000", "XX*0000000001"),
        raw.replace("Example Demo Center", "Another Center"),
        raw.replace("EX-1~", "OTHER~"),
    ]
    .iter()
    .enumerate()
    {
        let item = post(
            &a,
            &t,
            IMPORT,
            input(&broken.replace("DEMO-001", &format!("MIS-{i}"))),
            200,
        )
        .await;
        assert_eq!(
            choices(&a, &t, &item).await["rows"][0]["candidates"],
            json!([]),
            "{i}"
        );
        post(&a, &t, &path(&item, "preview"), plan(id), 409).await;
    }
    assert_eq!(state(&a, &t).await["ledger"].as_array().unwrap().len(), 1);
}
#[tokio::test]
async fn professional_responses_explicit_zero_paid_units_require_original_billed_units_on_denials()
{
    use super::professional as pro;
    let (a, t, _) = demo_with_admin().await;
    let (claim, _, _) = pro::setup(&a, &t).await;
    let id = claim["id"].as_i64().unwrap();
    let f = pro::prepared(&a, &t).await;
    pro::record_file(&a, &t, &f).await;
    let raw=file("PRO-DENY",&format!("CLP*ENAMEL-{id}*4*85*0*0*12*TEST-2~SVC*HC:X1234:Q1:Q2*85*0**0**2~DTM*472*{}~CAS*CO*97*85~REF*6R*ENAMEL-3~",date_text()),"0.00")
        .replace("Example Dental","Fictional Medical*PI*DEMO300").replace("Northstar Dental","Example Demo Center*XX*0000000000");
    post(&a, &t, IMPORT, input(&raw.replace("**0**2~", "**0~")), 422).await;
    let item = post(&a, &t, IMPORT, input(&raw), 200).await;
    let review = post(&a, &t, &path(&item, "preview"), plan(id), 200).await;
    post(
        &a,
        &t,
        &path(&item, "post"),
        json!({"plan":plan(id),"review":review,"confirm":true}),
        200,
    )
    .await;
    let s = state(&a, &t).await;
    assert_eq!(s["ledger"].as_array().unwrap().len(), 1);
    assert_eq!(
        s["claim_activities"].as_array().unwrap().last().unwrap()["open_issue"],
        "denial"
    );
}
