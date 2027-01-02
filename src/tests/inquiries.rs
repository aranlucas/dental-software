use super::exchange::recorded;
use super::ortho::{call, date_at};
use super::*;
const PREVIEW: &str = "/api/exchange/inquiries/preview";
const PREPARE: &str = "/api/exchange/inquiries/prepare";
fn path(q: &Value, s: &str) -> String {
    format!("/api/exchange/inquiries/{}{s}", q["id"])
}
fn selection(file: &Value, index: usize) -> Value {
    let packet = &file["items"][index]["source"]["packet"];
    let d = if index == 0 {
        json!({"given":"Alex","family":"Rivera","sex":"U","payer_control":"TEST-CASE"})
    } else {
        json!({"given":"Jamie","family":"Chen","subscriber_given":"Alex","subscriber_family":"Rivera","sex":"F"})
    };
    json!({"profile_id":file["profile"]["id"],"patient_id":packet["patient_id"],"claim_id":packet["claim_id"],"details":d})
}
fn prepared(v: &Value, p: &Value, key: &str) -> Value {
    json!({"selection":v,"date":p["request"]["date"],"time":p["request"]["time"],"digest":p["digest"],"request_id":format!("status-inquiry-test-{key}"),"confirm":true})
}
fn handoff(q: &Value) -> Value {
    json!({"revision":q["revision"],"patient_id":q["patient_id"],"target":"sent","follow_up":date_at(5),"note":"Test handoff","confirm":true})
}
async fn sent(a: &Router, t: &str, v: &Value, key: &str) -> Value {
    let p = call(a, t, PREVIEW, v.clone(), 200).await;
    let q = call(a, t, PREPARE, prepared(v, &p, key), 200).await;
    call(a, t, &path(&q, "/status"), handoff(&q), 200).await
}
fn body(q: &Value, stc: &str) -> String {
    let d = Local::now().date_naive().format("%Y%m%d").to_string();
    let request = &q["request"];
    let day = request["service_date"].as_str().unwrap().replace('-', "");
    let trace = request["trace"].as_str().unwrap();
    let patient = if q["patient_id"] == 1 {
        "HL*4*3*22*0~NM1*IL*1*RIVERA*ALEX****MI*EX-1~"
    } else {
        "HL*4*3*22*1~NM1*IL*1*RIVERA*ALEX****MI*EX-1~HL*5*4*23~NM1*QC*1*CHEN*JAMIE~"
    };
    format!(
        "ST*277*0001*005010X212~BHT*0010*08*TEST-RESP-1*{d}*1225*DG~HL*1**20*1~NM1*PR*2*Fictional Dental*****PI*DEMO300~HL*2*1*21*1~NM1*41*2*Example Demo Center*****46*FICTDEMO~HL*3*2*19*1~NM1*1P*2*Example Demo Center*****XX*0000000000~{patient}TRN*2*{trace}~STC*{stc}*{day}**85~REF*1K*TEST-CASE~REF*EJ*ENAMEL-{}~DTP*472*RD8*{day}-{day}~",
        q["claim_id"]
    )
}
fn reply(q: &Value, s: &str) -> Value {
    let raw = format!("{s}SE*{}*0001~", s.matches('~').count() + 1);
    json!({"revision":q["revision"],"patient_id":q["patient_id"],"content":raw})
}
fn save(v: &Value, p: &Value, kind: &str) -> Value {
    let mut u = v.clone();
    u["digest"] = p["digest"].clone();
    u["confirm"] = json!(true);
    u["note"] = json!("Reviewed reply");
    if !kind.is_empty() {
        u["kind"] = json!(kind);
        u["follow_up"] = date_at(2);
    }
    u
}
#[tokio::test]
async fn inquiries_use_a_unique_frozen_claim_and_dependent_control_no_payment() {
    let (a, t, _) = demo_with_admin().await;
    let f = recorded(&a, &t, 2).await;
    let b = demo_staff(&a, &t, "billing").await;
    let before = call(&a, &b, "/api/state", Value::Null, 200).await;
    let owner = selection(&f, 0);
    let child = selection(&f, 1);
    let p = call(&a, &b, PREVIEW, owner.clone(), 200).await;
    let data = p["data"].as_str().unwrap();
    assert_eq!(&data[102..106], "T*:~");
    for s in [
        "GS*HR*FICTDEMO*TESTRECEIVER*",
        "ST*276*0001*005010X212~",
        "BHT*0010*13*ENAMEL-Q-000000001*",
        "TRN*1*ENAMEL-Q-000000001~",
        "REF*1K*TEST-CASE~",
        "AMT*T3*85.00~",
        "DTP*472*RD8*",
        "NM1*IL*1*Rivera*Alex****MI*EX-1~",
    ] {
        assert!(data.contains(s), "{s} {data}");
    }
    assert!(!data.contains("SV3*") && !data.contains("Test Place") && !data.contains("NTE*"));
    let v = prepared(&owner, &p, "first");
    let other = call(&a, &b, PREVIEW, child.clone(), 200).await;
    let child_data = other["data"].as_str().unwrap();
    assert!(
        child_data.contains("HL*5*4*23*0~")
            && child_data.contains("NM1*QC*1*Chen*Jamie~")
            && !child_data.contains("REF*1K*")
    );
    let q = call(&a, &b, PREPARE, v.clone(), 200).await;
    assert_eq!(call(&a, &b, PREPARE, v, 200).await, q);
    assert_eq!(
        call(&a, &b, &path(&q, ""), Value::Null, 200).await["data"],
        data
    );
    call(&a, &b, PREVIEW, owner, 409).await;
    call(&a, &b, PREPARE, prepared(&child, &other, "child"), 409).await;
    let q = call(&a, &b, &path(&q, "/status"), handoff(&q), 200).await;
    let c = sent(&a, &b, &child, "child").await;
    assert_eq!(c["request"]["control"], 2);
    let s = call(&a, &b, "/api/state", Value::Null, 200).await;
    assert_eq!(s["claim_activities"][0]["kind"], "inquiry");
    assert_eq!(s["claim_activities"][0]["follow_up"], date_at(5));
    let day = c["request"]["service_date"]
        .as_str()
        .unwrap()
        .replace('-', "");
    let mut response = body(&c, "F1:65");
    response = response.replace("**85~", "**85*65~");
    response.push_str(&format!(
        "SVC*AD:D0000*85*65****1~STC*F1:65*{day}~REF*FJ*ENAMEL-6~DTP*472*D8*{day}~"
    ));
    let v = reply(&c, &response);
    let p = call(&a, &b, &path(&c, "/reply-preview"), v.clone(), 200).await;
    assert_eq!(p["result"]["states"][0]["reported_cents"], 6500);
    assert_eq!(p["result"]["lines"][0]["procedure_id"], 6);
    assert_eq!(p["result"]["lines"][0]["reported_cents"], 6500);
    assert_eq!(p["result"]["choices"], json!(["note"]));
    call(&a, &b, &path(&c, "/reply"), save(&v, &p, "denial"), 422).await;
    let out = call(&a, &b, &path(&c, "/reply"), save(&v, &p, "note"), 200).await;
    assert_eq!(out["status"], "answered");
    assert!(!out.to_string().contains("ST*277"));
    call(&a, &b, &path(&c, "/reply"), save(&v, &p, "note"), 409).await;
    let deny = reply(&q, &body(&q, "F2:88:QC"));
    let p = call(&a, &b, &path(&q, "/reply-preview"), deny.clone(), 200).await;
    call(&a, &b, &path(&q, "/reply"), save(&deny, &p, "denial"), 200).await;
    let after = call(&a, &b, "/api/state", Value::Null, 200).await;
    assert_eq!(after["claims"], before["claims"]);
    assert_eq!(after["ledger"], before["ledger"]);
    assert_eq!(after["claim_activities"][3]["open_issue"], "denial");
    assert_eq!(after["claim_activities"][3]["follow_up"], date_at(2));
    assert_eq!(
        after["claim_activities"][2]["prior_id"],
        after["claim_activities"][1]["id"]
    );
}
#[tokio::test]
async fn inquiries_prevent_misrouted_split_cross_version_or_unbalanced_replies() {
    let (a, t, _) = demo_with_admin().await;
    let f = recorded(&a, &t, 1).await;
    let q = sent(&a, &t, &selection(&f, 0), "one").await;
    let proper = body(&q, "P3:317");
    let preview = path(&q, "/reply-preview");
    let v = reply(&q, &proper);
    let p = call(&a, &t, &preview, v.clone(), 200).await;
    assert_eq!(
        p["result"]["states"][0]["status"],
        "pending provider information"
    );
    assert!(
        p["result"]["choices"]
            .as_array()
            .unwrap()
            .contains(&json!("more information"))
    );
    call(
        &a,
        &t,
        &format!("/api/acknowledge/{}/preview", f["id"]),
        json!({"content":v["content"]}),
        422,
    )
    .await;
    for (a1, b1) in [
        ("X212", "X214"),
        ("0010*08", "0085*08"),
        ("Fictional Dental", "Test"),
        ("DEMO300", "DEMO400"),
        ("FICTDEMO", "OTHER"),
        ("0000000000", "0000000001"),
        ("HL*3*2", "HL*3*1"),
        ("RIVERA", "CHEN"),
        ("EX-1", "XX-1"),
        ("ENAMEL-Q", "ENAMEL-Y"),
        ("P3:317", "FX:42"),
        ("P3:317", "P3"),
        ("**85", "**86"),
        ("**85", "**85*86"),
        ("TEST-CASE", "OTHER-CASE"),
        ("REF*EJ*ENAMEL-", "REF*EJ*ENAMEL-2"),
        ("DTP*472*RD8*", "DTP*472*RD8*20250101-"),
        ("TRN*2", "TRN*1"),
        ("DTP*472", "TRN*2*OTHER~DTP*472"),
        ("DTP*472", "REF*1K*TEST-CASE~DTP*472"),
        ("NM1*IL", "DMG*D8*20010203~NM1*IL"),
    ] {
        assert!(proper.contains(a1), "{a1}");
        call(&a, &t, &preview, reply(&q, &proper.replace(a1, b1)), 422).await;
    }
    let day = q["request"]["service_date"]
        .as_str()
        .unwrap()
        .replace('-', "");
    let line = format!("SVC*AD:D0000*85*0****1~STC*P3:317*{day}~REF*FJ*ENAMEL-3~DTP*472*D8*{day}~");
    for tail in [
        line.repeat(2),
        line.replace("D0000", "D1111"),
        line.replace("ENAMEL-3", "ENAMEL-6"),
        line.replace("*85*", "*86*"),
        line.replace("*0*", "*100*"),
    ] {
        call(&a, &t, &preview, reply(&q, &format!("{proper}{tail}")), 422).await;
    }
    let mut stale = save(&v, &p, "note");
    stale["digest"] = json!("other");
    call(&a, &t, &path(&q, "/reply"), stale, 409).await;
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(s["claim_activities"].as_array().unwrap().len(), 1);
    assert_eq!(s["status_inquiries"][0]["status"], "sent");
}
#[tokio::test]
async fn inquiries_late_response_cannot_reopen_a_paid_claim_or_overwrite_a_new_followup() {
    let (a, t, _) = demo_with_admin().await;
    let f = recorded(&a, &t, 1).await;
    let q = sent(&a, &t, &selection(&f, 0), "first").await;
    let v = reply(&q, &body(&q, "F2:88:QC"));
    let preview = path(&q, "/reply-preview");
    let apply = path(&q, "/reply");
    let p = call(&a, &t, &preview, v.clone(), 200).await;
    let id = &q["claim_id"];
    let activity = &q["events"][0]["activity_id"];
    call(&a,&t,&format!("/api/revenue/claims/{id}/activities"),json!({"expected_status":"submitted","last_activity_id":activity,"kind":"more information","patient_id":1,"note":"Awaiting documents","follow_up":date_at(1)}),201).await;
    call(&a, &t, &apply, save(&v, &p, "denial"), 409).await;
    let p = call(&a, &t, &preview, v.clone(), 200).await;
    call(
        &a,
        &t,
        &format!("/api/claims/{id}/receive"),
        json!({"amount_cents":6600}),
        200,
    )
    .await;
    call(&a, &t, &apply, save(&v, &p, "denial"), 409).await;
    let before = call(&a, &t, "/api/state", Value::Null, 200).await;
    let p = call(&a, &t, &preview, v.clone(), 200).await;
    assert_eq!(p["result"]["historical"], true);
    assert_eq!(p["result"]["choices"], json!([]));
    call(&a, &t, &apply, save(&v, &p, "denial"), 422).await;
    let final_q = call(&a, &t, &apply, save(&v, &p, ""), 200).await;
    assert_eq!(final_q["reply"]["historical"], true);
    let s = call(&a, &t, "/api/state", Value::Null, 200).await;
    for k in ["claims", "ledger", "claim_activities"] {
        assert_eq!(before[k], s[k], "{k}")
    }
    assert_eq!(s["claims"][0]["paid_cents"], 6600);
    call(&a, &t, PREVIEW, selection(&f, 0), 409).await;
}
#[tokio::test]
async fn inquiries_permission_stale_handoff_retirement_close_and_late_response() {
    let (a, t, _) = demo_with_admin().await;
    let f = recorded(&a, &t, 1).await;
    let v = selection(&f, 0);
    let p = call(&a, &t, PREVIEW, v.clone(), 200).await;
    let data = prepared(&v, &p, "1");
    let limited = super::permissions::setup(&a, &t, "billing", json!(["claims"])).await;
    call(&a, &limited, PREPARE, data.clone(), 403).await;
    let q = call(&a, &t, PREPARE, data, 200).await;
    let status = path(&q, "/status");
    for role in ["clinician", "receptionist", "read_only"] {
        let token = demo_staff(&a, &t, role).await;
        call(&a, &token, PREVIEW, v.clone(), 403).await;
        let allowed = role == "read_only";
        call(
            &a,
            &token,
            &path(&q, ""),
            Value::Null,
            if allowed { 200 } else { 403 },
        )
        .await;
        call(&a, &token, &status, handoff(&q), 403).await;
        let s = call(&a, &token, "/api/state", Value::Null, 200).await;
        assert_eq!(
            s["status_inquiries"].as_array().unwrap().len(),
            usize::from(allowed)
        );
    }
    let mut wrong = handoff(&q);
    wrong["patient_id"] = json!(4);
    call(&a, &t, &status, wrong, 422).await;
    call(&a, &limited, &status, handoff(&q), 403).await;
    let id = &q["claim_id"];
    call(&a,&t,&format!("/api/revenue/claims/{id}/activities"),json!({"expected_status":"submitted","last_activity_id":null,"kind":"denial","patient_id":1,"note":"Review first","follow_up":date_at(4)}),201).await;
    call(&a, &t, &status, handoff(&q), 409).await;
    let retire = json!({"patient_id":1,"revision":1,"target":"retired","note":"New payer activity","confirm":true});
    call(&a, &t, &status, retire.clone(), 200).await;
    call(&a, &t, &status, retire, 409).await;
    let q = sent(&a, &t, &v, "second").await;
    let before = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(before["claim_activities"][1]["open_issue"], "denial");
    let request = reply(&q, &body(&q, "A7:21"));
    let p = call(&a, &t, &path(&q, "/reply-preview"), request, 200).await;
    assert_eq!(p["result"]["choices"], json!(["note"]));
    let close = json!({"patient_id":1,"revision":2,"target":"closed","note":"Handled outside","confirm":true});
    let closed = call(&a, &t, &path(&q, "/status"), close, 200).await;
    sent(&a, &t, &v, "third").await;
    let previous = reply(&closed, &body(&q, "A7:21"));
    let old = call(&a, &t, &path(&q, "/reply-preview"), previous.clone(), 200).await;
    assert_eq!(old["result"]["historical"], true);
    call(&a, &t, &path(&q, "/reply"), save(&previous, &old, ""), 200).await;
    let after = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(after["claim_activities"].as_array().unwrap().len(), 3);
    assert_eq!(after["claim_activities"][2]["open_issue"], "denial");
}
#[tokio::test]
async fn inquiries_require_a_matching_test_envelope_and_bind_information_requests_to_the_claim() {
    let (a, t, _) = demo_with_admin().await;
    let f = recorded(&a, &t, 1).await;
    let q = sent(&a, &t, &selection(&f, 0), "first").await;
    let v = reply(&q, &body(&q, "P3:317"));
    let raw = v["content"].as_str().unwrap();
    let d = Local::now().date_naive().format("%Y%m%d").to_string();
    let wrapped = format!(
        "ISA*00*          *00*          *ZZ*{:<15}*ZZ*{:<15}*{}*0900*^*00501*000000012*0*T*:~GS*HN*TESTRECEIVER*FICTDEMO*{d}*0900*12*X*005010X212~{raw}GE*1*12~IEA*1*000000012~",
        "TESTRECEIVER",
        "FICTDEMO",
        &d[2..]
    );
    let preview = path(&q, "/reply-preview");
    for data in [
        wrapped.replace("*0*T*:", "*0*P*:"),
        wrapped.replace("TESTRECEIVER", "WRONGRECEIVE"),
        wrapped.replacen("005010X212", "005010X214", 1),
        wrapped.replace("GS*HN", "GS*HR"),
    ] {
        let mut wrong = v.clone();
        wrong["content"] = json!(data);
        call(&a, &t, &preview, wrong, 422).await;
    }
    let mut verified = v.clone();
    verified["content"] = json!(wrapped);
    let p = call(&a, &t, &preview, verified.clone(), 200).await;
    let saved = call(
        &a,
        &t,
        &path(&q, "/reply"),
        save(&verified, &p, "more information"),
        200,
    )
    .await;
    assert_eq!(
        saved["reply"]["states"][0]["status"],
        "pending provider information"
    );
    let state = call(&a, &t, "/api/state", Value::Null, 200).await;
    assert_eq!(
        state["claim_activities"][1]["open_issue"],
        "more information"
    );
    assert_eq!(state["claim_activities"][1]["status_inquiry_id"], q["id"]);
}
#[tokio::test]
async fn professional_responses_follow_the_recorded_service_and_its_original_units_without_posting()
{
    use super::professional as pro;
    let (a, t, _) = demo_with_admin().await;
    pro::setup(&a, &t).await;
    let f = pro::prepared(&a, &t).await;
    let v = selection(&f, 0);
    call(&a, &t, PREVIEW, v.clone(), 409).await;
    pro::record_file(&a, &t, &f).await;
    let b = demo_staff(&a, &t, "billing").await;
    let before = super::implants::state(&a, &t).await;
    let q = sent(&a, &b, &v, "professional").await;
    assert_eq!(q["request"]["format"], "837P");
    assert_eq!(
        q["request"]["lines"][0]["professional"],
        json!({"units":2,"modifiers":["Q1","Q2"]})
    );
    let d = q["request"]["service_date"]
        .as_str()
        .unwrap()
        .replace('-', "");
    let mut response = body(&q, "F1:65")
        .replace("Fictional Dental", "Fictional Medical")
        .replace("**85~", "**85*65~");
    response.push_str(&format!(
        "SVC*HC:X1234:Q1:Q2*85*65****2~STC*F1:65*{d}~REF*FJ*ENAMEL-3~DTP*472*D8*{d}~"
    ));
    let preview = path(&q, "/reply-preview");
    for broken in [
        response.replace("X1234", "Q1234"),
        response.replace("Q1:Q2", "Q2:Q1"),
        response.replace("Q1:Q2", "Q1"),
        response.replace("Q1:Q2", "Q1:Q1"),
        response.replace("****2~", "****1~"),
        response.replace("****2~", "~"),
        response.replace("****2~", "****2*3~"),
        response.replace("HC:X1234:Q1:Q2*85*65****2", "AD:D0000*85*65****1"),
        response.replace("ENAMEL-3~", "ENAMEL-4~"),
    ] {
        call(&a, &b, &preview, reply(&q, &broken), 422).await;
    }
    let v = reply(&q, &response);
    let p = call(&a, &b, &preview, v.clone(), 200).await;
    let line = &p["result"]["lines"][0];
    assert_eq!(line["code"], "X1234");
    assert_eq!(line["professional"]["units"], 2);
    assert_eq!(line["professional"]["modifiers"], json!(["Q1", "Q2"]));
    assert_eq!(line["reported_cents"], 6500);
    let answer = call(&a, &b, &path(&q, "/reply"), save(&v, &p, "note"), 200).await;
    assert_eq!(answer["status"], "answered");
    let after = super::implants::state(&a, &t).await;
    assert_eq!(after["claims"], before["claims"]);
    assert_eq!(after["ledger"], before["ledger"]);
}

#[tokio::test]
async fn professional_responses_block_changed_payer_routes_and_non_file_claims() {
    use super::professional as pro;
    let (a, t, _) = demo_with_admin().await;
    let (_, _, profile) = pro::setup(&a, &t).await;
    let f = pro::prepared(&a, &t).await;
    let mut v = selection(&f, 0);
    pro::record_file(&a, &t, &f).await;
    let mut changed = json!({"plan_id":profile["plan_id"],"format":"837P","values":profile["values"],"last_id":profile["id"],"confirm":true});
    changed["values"]["payer_id"] = json!("OTHER");
    let updated = call(&a, &t, pro::PROFILE, changed, 200).await;
    call(&a, &t, PREVIEW, v.clone(), 409).await;
    v["profile_id"] = updated["id"].clone();
    call(&a, &t, PREVIEW, v, 409).await;

    let (a, t, _) = demo_with_admin().await;
    let (claim, _, profile) = pro::setup(&a, &t).await;
    let (s, _) = authenticated_request(
        &a,
        &t,
        "PUT",
        &format!("/api/claims/{}/status", claim["id"]),
        json!({"status":"submitted"}),
    )
    .await;
    assert_eq!(s, 200);
    let v = json!({"patient_id":1,"profile_id":profile["id"],"claim_id":claim["id"],"details":{"given":"Alex","family":"Rivera","sex":"U"}});
    call(&a, &t, PREVIEW, v, 422).await;
}
