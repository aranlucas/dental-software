use super::exchange::profile;
use super::*;
pub(super) async fn post(app: &Router, t: &str, path: &str, v: Value, expected: u16) -> Value {
    let (s, r) = authenticated_request(app, t, "POST", path, v).await;
    assert_eq!(s, expected, "{path} {r}");
    r
}
pub(super) async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (s, r) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, 200, "{r}");
    r
}
pub(super) fn today() -> NaiveDate {
    Local::now().date_naive()
}
fn queue(day: NaiveDate, pid: i64) -> String {
    format!("/api/eligibility/queue?date_from={day}&date_to={day}&patient_id={pid}")
}
pub(super) async fn setup(app: &Router, t: &str, pid: i64) -> Value {
    let p = post(
        app,
        t,
        "/api/insurance_plans",
        json!({"carrier":"Fictional Example","plan_name":"Test PPO"}),
        201,
    )
    .await;
    post(app, t, "/api/exchange/profiles", profile(&p), 200).await;
    post(app,t,"/api/enrollments",json!({"patient_id":pid,"plan_id":p["id"],"relationship":if pid==1{"self"}else{"child"},"subscriber_name":"Alex Rivera","subscriber_id":"FAMILY1","effective_date":"2021-01-01"}),201).await
}
fn prepare(data: &Value) -> Value {
    let mut input = json!({"confirm":true,"request_id":format!("INQUIRY-DEMO-{}-{}",data["enrollment_id"],data["service_date"].as_str().unwrap()),"given":"Alex","family":"Rivera"});
    if data["patient_id"] == 4 {
        input["given"] = json!("Jamie");
        input["family"] = json!("Chen")
    }
    for k in [
        "patient_id",
        "enrollment_id",
        "profile_id",
        "service_date",
        "snapshot_digest",
        "last_review_id",
    ] {
        input[k] = data[k].clone();
    }
    input
}
pub(super) async fn open(app: &Router, t: &str, day: NaiveDate, pid: i64) -> Value {
    let items = get(app, t, &queue(day, pid)).await;
    let input = prepare(&items[0]);
    let q = post(app, t, "/api/eligibility/prepare", input.clone(), 200).await;
    assert_eq!(
        post(app, t, "/api/eligibility/prepare", input, 200).await,
        q
    );
    q
}
pub(super) fn reply(q: &Value, benefits: &str) -> String {
    let name = if q["patient_id"] == 1 {
        format!(
            "TRN*2*{}~NM1*IL*1*Rivera*Alex****MI*FAMILY1~",
            q["trace"].as_str().unwrap()
        )
    } else {
        format!(
            "NM1*IL*1*Rivera*Alex****MI*FAMILY1~HL*4*3*23*0~TRN*2*{}~NM1*03*1*Chen*Jamie~",
            q["trace"].as_str().unwrap()
        )
    };
    let tx = format!(
        "ST*271*0001*005010X279A1~BHT*0022*11*T1*{}*1100~HL*1**20*1~NM1*PR*2*Fictional Example*****PI*DEMO300~HL*2*1*21*1~NM1*1P*2*Demo*****XX*0000000000~HL*3*2*22*0~{name}DMG*D8*{}~{benefits}",
        today().format("%Y%m%d"),
        q["dob"].as_str().unwrap().replace('-', "")
    );
    format!("{tx}SE*{}*0001~", tx.matches('~').count() + 1)
}
pub(super) fn path(q: &Value, op: &str) -> String {
    format!("/api/eligibility/{}/{op}", q["id"])
}
pub(super) fn body(raw: &str) -> Value {
    json!({"content":raw,"confirm":true,"revision":1})
}
pub(super) fn decision(r: &Value, status: &str) -> Value {
    json!({"response_id":r["id"],"revision":2,"confirm":true,"status":status,"note":"Reviewed test benefit response"})
}
#[tokio::test]
async fn appointment_inquiry_uses_test_controls_and_review_is_date_specific() {
    let (app, t, _) = demo_with_admin().await;
    let e = setup(&app, &t, 1).await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let b = demo_staff(&app, &t, "billing").await;
    let q = open(&app, &desk, today(), 1).await;
    let next = today().succ_opt().unwrap();
    let tomorrow = open(&app, &b, next, 1).await;
    let data = q["content"].as_str().unwrap();
    assert_eq!(&data[102..106], "T*:~");
    assert!(data.contains("EQ*35~"));
    assert!(data.contains("SE*13*0001~"));
    assert!(data.contains("NM1*IL*1*Rivera*Alex****MI*FAMILY1~"));
    let original = get(&app, &t, "/api/state").await;
    let response = reply(
        &q,
        "EB*1**30^35**Demo~EB*C*IND*35***29*45*****Y~EB*A*IND*35*****0.25****Y~MSG*Review exclusions~",
    );
    let r = post(&app, &desk, &path(&q, "import"), body(&response), 200).await;
    assert_eq!(r["indication"], "active");
    assert_eq!(r["benefits"][1]["amount_cents"], 4500);
    assert_eq!(r["benefits"][2]["rate_basis_points"], 2500);
    assert_eq!(
        get(&app, &t, "/api/state").await["insurance_verifications"],
        json!([])
    );
    post(
        &app,
        &desk,
        &path(&q, "review"),
        decision(&r, "not_eligible"),
        422,
    )
    .await;
    let review = post(
        &app,
        &desk,
        &path(&q, "review"),
        decision(&r, "verified"),
        200,
    )
    .await;
    assert_eq!(review["electronic_response"], true);
    assert_eq!(review["target_id"], e["id"]);
    assert_eq!(
        get(&app, &t, &queue(today(), 1)).await[0]["status"],
        "verified"
    );
    assert_eq!(get(&app, &t, &queue(next, 1)).await[0]["status"], "pending");
    let r = post(
        &app,
        &b,
        &path(&tomorrow, "import"),
        body(&reply(&tomorrow, "EB*6**35~")),
        200,
    )
    .await;
    assert_eq!(r["indication"], "inactive");
    post(
        &app,
        &b,
        &path(&tomorrow, "review"),
        decision(&r, "not_eligible"),
        200,
    )
    .await;
    let appts = get(
        &app,
        &t,
        &format!(
            "/api/insurance-verification/queue?date_from={0}&date_to={0}&status=all",
            today()
        ),
    )
    .await;
    let appointment = appts["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["scope"] == "eligibility")
        .unwrap();
    assert_eq!(appointment["statuses"], json!(["verified"]));
    assert_eq!(
        get(&app, &desk, &queue(next, 1)).await[0]["status"],
        "not_eligible"
    );
    let after = get(&app, &t, "/api/state").await;
    for k in [
        "insurance_plans",
        "enrollments",
        "insurance_benefit_versions",
        "ledger",
        "patients",
    ] {
        assert_eq!(after[k], original[k]);
    }
}
#[tokio::test]
async fn dependent_response_cannot_change_the_subscriber_or_bypass_manual_followup() {
    let (app, t, _) = demo_with_admin().await;
    setup(&app, &t, 4).await;
    let q = open(&app, &t, today(), 4).await;
    let data = q["content"].as_str().unwrap();
    assert!(data.contains("HL*4*3*23*0~"));
    assert!(data.contains("SE*15*0001~"));
    let raw = reply(&q, "EB*1**35~EB*6**35~");
    let path_import = path(&q, "import");
    for changed in [
        raw.replace("DENT-", "WRONG-"),
        raw.replace("FAMILY1", "FAMILY2"),
        raw.replace("DEMO300", "WRONG"),
        raw.replace("Jamie", "Other"),
        raw.replace("0000000000", "0000000001"),
        raw.replace("HL*4*3*23", "HL*4*3*22"),
        raw.replace("DMG*D8*", "DMG*D8*999"),
    ] {
        post(&app, &t, &path_import, body(&changed), 422).await;
    }
    let r = post(&app, &t, &path_import, body(&raw), 200).await;
    assert_eq!(r["indication"], "review");
    post(&app, &t, &path(&q, "review"), decision(&r, "verified"), 422).await;
    post(
        &app,
        &t,
        &path(&q, "review"),
        decision(&r, "needs_follow_up"),
        200,
    )
    .await;
    assert_eq!(
        get(&app, &t, &queue(today(), 4)).await[0]["status"],
        "needs_follow_up"
    );
}
#[tokio::test]
async fn stale_patient_data_blocks_a_review_and_retirement_does_not_mark_coverage() {
    let (app, t, _) = demo_with_admin().await;
    setup(&app, &t, 1).await;
    let q = open(&app, &t, today(), 1).await;
    let r = post(
        &app,
        &t,
        &path(&q, "import"),
        body(&reply(&q, "EB*1**35~")),
        200,
    )
    .await;
    let (s, x) = authenticated_request(
        &app,
        &t,
        "PUT",
        "/api/patients/1",
        json!({"dob":"1990-05-10"}),
    )
    .await;
    assert_eq!(s, 200, "{x}");
    post(&app, &t, &path(&q, "review"), decision(&r, "verified"), 409).await;
    post(
        &app,
        &t,
        &path(&q, "retire"),
        json!({"revision":2,"note":"Request replaced after correction"}),
        200,
    )
    .await;
    let after = get(&app, &t, "/api/state").await;
    assert_eq!(after["insurance_verifications"], json!([]));
    assert_eq!(after["eligibility_inquiries"][0]["status"], "retired");
}
#[tokio::test]
async fn unconfirmed_or_insufficient_coverage_information_and_role_restrictions() {
    let (app, t, _) = demo_with_admin().await;
    setup(&app, &t, 1).await;
    let viewer = demo_staff(&app, &t, "read_only").await;
    let clinician = demo_staff(&app, &t, "clinician").await;
    let url = queue(today(), 1);
    let x = get(&app, &viewer, &url).await;
    post(
        &app,
        &viewer,
        "/api/eligibility/prepare",
        prepare(&x[0]),
        403,
    )
    .await;
    assert_eq!(
        authenticated_request(&app, &clinician, "GET", &url, Value::Null)
            .await
            .0,
        403
    );
    let mut wrong = prepare(&x[0]);
    wrong["patient_id"] = json!(4);
    post(&app, &t, "/api/eligibility/prepare", wrong, 409).await;
    let mut date = today();
    for issue in [
        "EB*1**30~",
        "AAA*N**71*C~",
        "DTP*347*D8*20200101~EB*1**35~",
        "EB*I**35~",
        "EB*1**35~AAA*N**67*C~",
    ] {
        let q = open(&app, &t, date, 1).await;
        let r = post(&app, &t, &path(&q, "import"), body(&reply(&q, issue)), 200).await;
        assert_eq!(r["indication"], "review", "{issue}");
        post(&app, &t, &path(&q, "review"), decision(&r, "verified"), 422).await;
        date = date.succ_opt().unwrap();
    }
    assert_eq!(
        get(&app, &clinician, "/api/state").await["eligibility_inquiries"],
        json!([])
    );
}
