use super::claim_275::{change, fixture, handoff, route};
use super::implants::state;
use super::ortho::call;
use super::*;

pub(super) fn advice(f: &Value, rejected: bool) -> String {
    let control = f["control"].as_i64().unwrap();
    let d = f["date"].as_str().unwrap();
    let t = f["time"].as_str().unwrap();
    let (action, status, errors, lines) = if rejected {
        (
            "U",
            "TR",
            "TED*024~RED*NA**94**IBP*E066~RED*NA**94**IBP*E066~TED*024~RED*NA**94**IBP*E054~",
            11,
        )
    } else {
        ("WQ", "TA", "", 6)
    };
    format!(
        "ST*824*0001*005010X186~BGN*11*EXAMPLE-{control}*{d}*164700**{control:09}**{action}~N1*41*Private Message*PI*DEMO300~N1*40**46*FICTDEMO~OTI*{status}*TN*NA***{d}*{t}*{control}*0001*275*005010X210~{errors}SE*{lines}*0001~"
    )
}
fn wrapped(raw: &str) -> String {
    format!(
        "ISA*00*          *00*          *ZZ*{:<15}*ZZ*{:<15}*270101*1647*^*00501*000000266*0*T*:~GS*AG*TESTRECEIVER*FICTDEMO*20270101*164700*56*X*005010X186~{raw}GE*1*56~IEA*1*000000266~",
        "TESTRECEIVER", "FICTDEMO"
    )
}
pub(super) async fn recorded(a: &Router, t: &str) -> (Value, Value, Value) {
    let (cl, b, f) = fixture(a, t, false).await;
    call(a, t, &route(&f), Value::Null, 200).await;
    call(a, t, &change(&b), handoff(&f), 200).await;
    (cl, b, f)
}
pub(super) async fn record_response(a: &Router, t: &str, f: &Value, rejected: bool) -> Value {
    let url = route(f);
    let raw = wrapped(&advice(f, rejected));
    let preview = call(a, t, &format!("{url}/preview"), json!({"content":raw}), 200).await;
    let data = json!({"content":raw,"preview":preview,"request_id":format!("receipt-for-test-{}",f["id"]),"confirm":true});
    let r = call(a, t, &format!("{url}/advice"), data.clone(), 200).await;
    assert_eq!(r, call(a, t, &format!("{url}/advice"), data, 200).await);
    r
}
#[tokio::test]
async fn attachment_advice_reports_repeated_edits_separately_without_marking_a_claim_rejected() {
    let (a, t, _) = demo_with_admin().await;
    let bill = demo_staff(&a, &t, "billing").await;
    let (_, _, f) = recorded(&a, &t).await;
    let before = state(&a, &t).await;
    let r = record_response(&a, &bill, &f, true).await;
    assert_eq!(r["result"], "rejected");
    assert_eq!(r["errors"].as_array().unwrap().len(), 3);
    assert_eq!(r["errors"][2], json!({"code":"024","industry":"E054"}));
    assert_eq!(r["historical"], false);
    let after = state(&a, &t).await;
    for kind in [
        "claims",
        "claim_activities",
        "claim_files",
        "claim_attachment_files",
        "ledger",
    ] {
        assert_eq!(before[kind], after[kind]);
    }
    assert!(!r.to_string().contains("Private Message"));
    assert!(!r.to_string().contains("ST*824"));
    assert_eq!(after["claim_attachment_responses"], json!([r]));
    for rejected in [true, false] {
        call(
            &a,
            &t,
            &format!("{}/preview", route(&f)),
            json!({"content":advice(&f,rejected)}),
            409,
        )
        .await;
    }
}
#[tokio::test]
async fn attachment_advice_rejects_production_unknown_parties_conflicting_dispositions_and_incomplete_edits()
 {
    let (a, t, _) = demo_with_admin().await;
    let (_, _, f) = recorded(&a, &t).await;
    let raw = wrapped(&advice(&f, true));
    let path = format!("{}/preview", route(&f));
    for (s, new) in [
        ("*T*:~", "*P*:~"),
        ("GS*AG", "GS*FA"),
        ("GS*AG*TESTRECEIVER", "GS*AG*OTHER"),
        ("005010X186", "005010X214"),
        ("DEMO300", "DEMO001"),
        ("N1*40**46*FICTDEMO", "N1*40**46*OTHERX"),
        ("**000000002**U", "**000000003**U"),
        ("**U~", "**WQ~"),
        ("OTI*TR", "OTI*TA"),
        ("*2*0001*275", "*3*0001*275"),
        ("*0001*275", "*0002*275"),
        ("275*005010X210", "837*005010X224A2"),
        ("RED*NA**94**IBP*E054", "TED*024"),
        ("IBP*E054", "IBP*"),
        ("RED*NA**94", "MSG*NA**94"),
        ("SE*11", "SE*10"),
        ("*164700**", "*306600**"),
    ] {
        assert!(raw.contains(s), "{s}");
        call(&a, &t, &path, json!({"content":raw.replacen(s,new,1)}), 422).await;
    }
    let standalone = advice(&f, false);
    let p = call(&a, &t, &path, json!({"content":standalone}), 200).await;
    assert_eq!(p["result"], "accepted");
    assert_eq!(p["errors"], json!([]));
    assert_eq!(state(&a, &t).await["claim_attachment_responses"], json!([]));
}
#[tokio::test]
async fn attachment_advice_rechecks_unchanged_preview_and_requires_a_financial_role_and_recorded_275()
 {
    let (a, t, _) = demo_with_admin().await;
    let (_, b, f) = fixture(&a, &t, false).await;
    let url = route(&f);
    let p = format!("{url}/preview");
    let save = format!("{url}/advice");
    let raw = advice(&f, false);
    for role in ["read_only", "clinician", "receptionist"] {
        let user = demo_staff(&a, &t, role).await;
        for path in [&p, &save] {
            call(&a, &user, path, json!({"content":raw}), 403).await;
        }
    }
    call(&a, &t, &p, json!({"content":raw}), 409).await;
    call(&a, &t, &route(&f), Value::Null, 200).await;
    call(&a, &t, &change(&b), handoff(&f), 200).await;
    let preview = call(&a, &t, &p, json!({"content":raw}), 200).await;
    let mut req = json!({"content":advice(&f,true),"preview":preview,"request_id":"advice-changed-0001","confirm":true});
    call(&a, &t, &save, req.clone(), 409).await;
    req["content"] = json!(raw);
    req["confirm"] = json!(false);
    call(&a, &t, &save, req.clone(), 422).await;
    req["confirm"] = json!(true);
    let r = call(&a, &t, &save, req, 200).await;
    assert_eq!(r["result"], "accepted");
    assert_eq!(r["file_id"], f["id"]);
}
