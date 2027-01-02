use super::exchange::{record_ready, recorded};
use super::*;

async fn post(app: &Router, t: &str, f: &Value, op: &str, v: Value, status: u16) -> Value {
    let path = format!("/api/acknowledge/{}/{op}", f["id"]);
    let (s, result) = authenticated_request(app, t, "POST", &path, v).await;
    assert_eq!(s, status, "{result}");
    result
}
async fn get(app: &Router, t: &str, path: &str) -> Value {
    let (s, res) = authenticated_request(app, t, "GET", path, Value::Null).await;
    assert_eq!(s, 200, "{res}");
    res
}
fn transaction(kind: &str, id: &str, body: &str) -> String {
    let code = if kind == "999" {
        "005010X231A1"
    } else {
        "005010X214"
    };
    format!(
        "ST*{kind}*{id}*{code}~{body}SE*{}*{id}~",
        body.matches('~').count() + 2
    )
}
fn ca(f: &Value, status: &str) -> String {
    let claim = &f["items"][0]["source"]["packet"];
    let date = claim["service_date"].as_str().unwrap().replace('-', "");
    let number = f["control"].as_i64().unwrap();
    let id = &claim["claim_id"];
    transaction(
        "277",
        "TRN23",
        &format!(
            "BHT*0085*08*ACK*{date}*1000*TH~HL*1**20*1~NM1*PR*2*Fictional Dental*****PI*DEMO300~TRN*1*TRACE~DTP*050*D8*{date}~HL*2*1*21*1~NM1*41*2*OFFICE*****46*FICTDEMO~TRN*2*{number:09}0001~HL*3*2*19*1~NM1*85*2*TEST*****XX*0000000000~HL*4*3*PT~NM1*QC*1*RIVERA*ALEX****MI*EX-1~TRN*2*ENAMEL-{id}~STC*{status}*{date}*{}*85.00~REF*1K*TEST-CASE~DTP*472*D8*{date}~",
            if status == "A7:21" { "U" } else { "WQ" }
        ),
    )
}
async fn apply(app: &Router, t: &str, file: &Value, raw: &str) -> Value {
    let preview = post(app, t, file, "preview", json!({"content":raw}), 200).await;
    post(
        app,
        t,
        file,
        "record",
        json!({"content":raw,"confirm":true,"preview":preview}),
        200,
    )
    .await
}
#[tokio::test]
async fn mixed_file_response_requeues_only_rejected_service_and_preserves_history_on_resubmit() {
    let (app, t, _) = demo_with_admin().await;
    let f = recorded(&app, &t, 2).await;
    let billing = demo_staff(&app, &t, "billing").await;
    let original = get(&app, &t, "/api/state").await;
    let id = &f["items"][1]["source"]["packet"]["claim_id"];
    let data = transaction(
        "999",
        "RESPONSE1",
        &format!(
            "AK1*HC*1~AK2*837*0001~IK5*A~AK2*837*0002~IK3*CLM*20**8~CTX*CLM01:ENAMEL-{id}~IK4*2*782*1~IK5*R*5~AK9*P*2*2*1~"
        ),
    );
    let result = apply(&app, &billing, &f, &data).await;
    assert_eq!(result["results"][1]["result"], "rejected");
    post(&app, &billing, &f, "preview", json!({"content":data}), 409).await;
    let after = get(&app, &t, "/api/state").await;
    assert_eq!(after["claims"], original["claims"]);
    assert_eq!(after["ledger"], original["ledger"]);
    assert_eq!(after["claim_activities"][1]["open_issue"], "rejected");
    let queue = get(&app, &billing, "/api/exchange/queue").await;
    assert_eq!(queue.as_array().unwrap().len(), 1);
    assert_eq!(queue[0]["claim_id"], *id);
    assert_eq!(queue[0]["source"]["resubmission_of"], f["id"]);
    let fixed = record_ready(&app, &billing, 2).await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["claim_files"].as_array().unwrap().len(), 2);
    assert_eq!(s["claims"][1]["exchange_file_id"], fixed["id"]);
    assert_eq!(s["claim_activities"][2]["kind"], "resubmitted");
    assert_eq!(s["ledger"], original["ledger"]);
}
#[tokio::test]
async fn payer_rejection_correction_acceptance_and_late_responses_preserve_receipts() {
    let (app, t, _) = demo_with_admin().await;
    let f = recorded(&app, &t, 1).await;
    let rejected = ca(&f, "A7:21");
    let r = apply(&app, &t, &f, &rejected).await;
    assert_eq!(
        r["results"][0]["date"],
        f["items"][0]["source"]["packet"]["service_date"]
    );
    let fixed = record_ready(&app, &t, 2).await;
    let old = transaction("999", "OLD", "AK1*HC*1~AK9*R*1*1*0~");
    let old_result = apply(&app, &t, &f, &old).await;
    assert_eq!(old_result["results"][0]["historical"], true);
    let a = ca(&fixed, "A1:19").replace("TRN23", "RECEIPT");
    apply(&app, &t, &fixed, &a).await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["claim_activities"][2]["open_issue"], "resubmitted");
    apply(&app, &t, &fixed, &ca(&fixed, "A2:20")).await;
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["claim_activities"][3]["kind"], "resolved");
    assert_eq!(s["claims"][0]["status"], "submitted");
    let id = &s["claims"][0]["id"];
    let (code, _) = authenticated_request(
        &app,
        &t,
        "POST",
        &format!("/api/claims/{id}/receive"),
        json!({"amount_cents":5000}),
    )
    .await;
    assert_eq!(code, 200);
    let late = transaction("999", "LATE", "AK1*HC*2~AK9*R*1*1*0~");
    let r = apply(&app, &t, &fixed, &late).await;
    assert_eq!(r["results"][0]["historical"], true);
    let s = get(&app, &t, "/api/state").await;
    assert_eq!(s["claim_activities"].as_array().unwrap().len(), 4);
    assert_eq!(s["claims"][0]["status"], "received");
    assert_eq!(s["ledger"].as_array().unwrap().len(), 2);
}
#[tokio::test]
async fn stale_or_unmatched_responses_conflicting_dispositions_and_unknown_controls_are_refused() {
    let (app, t, _) = demo_with_admin().await;
    let f = recorded(&app, &t, 1).await;
    let viewer = demo_staff(&app, &t, "read_only").await;
    let desk = demo_staff(&app, &t, "receptionist").await;
    let a = ca(&f, "A2:20");
    let pre = get(&app, &t, "/api/state").await;
    for user in [&desk, &viewer] {
        post(&app, user, &f, "preview", json!({"content":a}), 403).await;
    }
    for raw in [
        a.replace("RIVERA", "SMITH"),
        a.replace("EX-1", "WRONG"),
        a.replace("A2:20", "A9:22"),
        a.replace("85.00", "82.00"),
        a.replace("0000000010001", "0000000020001"),
        a.replace("DEMO300", "EXAMPLE"),
        a.replace("FICTDEMO", "DIFF"),
        a.replace("ENAMEL-", "OTHER-"),
        transaction("999", "41", "AK1*HC*2~AK9*A*1*1*1~"),
        transaction("999", "42", "AK1*HC*1~AK2*837*0001~IK5*R~AK9*A*1*1*1~"),
        transaction(
            "999",
            "43",
            "AK1*HC*1~AK2*837*0001~IK5*A~AK2*837*0001~IK5*A~AK9*A*1*1*1~",
        ),
        transaction("999", "44", "AK1*HC*1~AK2*837*0002~IK5*A~AK9*A*1*1*1~"),
    ] {
        post(&app, &t, &f, "preview", json!({"content":raw}), 422).await;
    }
    let preview = post(&app, &t, &f, "preview", json!({"content":a}), 200).await;
    let mut after = get(&app, &t, "/api/state").await;
    // Only the two forbidden requests leave audit entries. Valid and invalid
    // previews still have no side effects on records or history.
    let denied: Vec<_> = after["audit"].as_array_mut().unwrap().drain(..2).collect();
    for (event, name) in denied.iter().zip(["read_only", "receptionist"]) {
        assert_eq!(event["entity"], "access_denied");
        assert_eq!(event["action"], "denied_post");
        assert_eq!(event["actor_name"], name);
    }
    assert_eq!(pre, after);
    let denial = transaction("999", "41", "AK1*HC*1~AK9*R*1*1*0~");
    apply(&app, &t, &f, &denial).await;
    post(
        &app,
        &t,
        &f,
        "record",
        json!({"content":a,"preview":preview,"confirm":true}),
        409,
    )
    .await;
    assert_eq!(
        get(&app, &desk, "/api/state").await["claim_acknowledgments"],
        json!([])
    );
}
#[tokio::test]
async fn professional_responses_match_277ca_and_stop_payment_during_a_correction() {
    use super::professional as pro;
    let (app, t, _) = demo_with_admin().await;
    let (claim, _, _) = pro::setup(&app, &t).await;
    let f = pro::prepared(&app, &t).await;
    pro::record_file(&app, &t, &f).await;
    let id = &claim["id"];
    let d = claim["service_date"].as_str().unwrap().replace('-', "");
    let raw = format!(
        "ST*835*0001~BPR*I*85*C*CHK************{d}~TRN*1*PAID-X~N1*PR*Fictional Medical*PI*DEMO300~N1*PE*Example Demo Center*XX*0000000000~CLP*ENAMEL-{id}*1*85*85*0*12*TEST~SVC*HC:X1234:Q1:Q2*85*85**2~DTM*472*{d}~REF*6R*ENAMEL-3~SE*10*0001~"
    );
    let item = super::ortho::call(
        &app,
        &t,
        "/api/era/import",
        json!({"content":raw,"confirm":true}),
        200,
    )
    .await;
    let path = format!("/api/era/{}/matches", item["id"]);
    assert_eq!(
        get(&app, &t, &path).await["rows"][0]["candidates"][0]["certain"],
        true
    );
    let a = ca(&f, "A7:21").replace("Fictional Dental", "Fictional Medical");
    post(
        &app,
        &t,
        &f,
        "preview",
        json!({"content":a.replace("DEMO300","WRONG")}),
        422,
    )
    .await;
    assert_eq!(
        apply(&app, &t, &f, &a).await["results"][0]["result"],
        "rejected"
    );
    assert_eq!(
        get(&app, &t, &path).await["rows"][0]["candidates"],
        json!([])
    );
    let row = pro::row(&app, &t).await;
    assert_eq!(row["source"]["resubmission_of"], f["id"]);
    assert_eq!(
        get(&app, &t, "/api/state").await["ledger"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
