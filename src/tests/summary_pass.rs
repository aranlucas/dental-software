use super::implants::state;
use super::ortho::call;
use super::portal::act;
use super::portal_accounts::{ISSUE, open};
use super::summaries::{LOG, encounter, event, plan, sign};
use super::*;
pub(super) fn grant(s: &Value, allow: bool) -> Value {
    json!({"patient_id":s["patient_id"],"form_ids":[],"show_balance":false,"summary":{"id":s["id"],"source_digest":s["source_digest"],"verified":true,"allow_print":allow}})
}
#[tokio::test]
async fn summary_pass_discloses_one_copy_only_on_request_and_requires_open_before_print_and_receipt()
 {
    let (a, t, _) = demo_with_admin().await;
    let v = encounter(&a, &t).await;
    let s = sign(&a, &t, v).await;
    let mut different = plan();
    different["query"]["title"] = json!("Other private summary");
    sign(&a, &t, different).await;
    let (u, first) = open(
        &a,
        &t,
        json!({"patient_id":1,"form_ids":[],"show_balance":false}),
    )
    .await;
    assert_eq!(first["summary"], Value::Null);
    let get = json!({"action":"open_summary"});
    let print = json!({"action":"print_summary"});
    let ack = json!({"action":"acknowledge_summary","received":true});
    for cmd in [&get, &print, &ack] {
        act(&a, &u, cmd.clone(), 409).await;
    }
    let (u, initial) = open(&a, &t, grant(&s, false)).await;
    let preview = &initial["summary"];
    assert_eq!(preview["title"], s["title"]);
    assert_eq!(preview["allow_print"], false);
    assert_eq!(initial["instructions"], json!([]));
    assert!(initial["billing"].is_null());
    for word in [
        "Other private",
        "A fictional handout",
        "DEMO-EXAM",
        "summary_id",
        "source_digest",
        "appointment_id",
    ] {
        assert!(!preview.to_string().contains(word), "{word}")
    }
    act(&a, &u, print.clone(), 409).await;
    act(&a, &u, ack.clone(), 409).await;
    act(
        &a,
        &u,
        json!({"action":"open_summary","summary_id":s["id"]}),
        422,
    )
    .await;
    let data = act(&a, &u, get.clone(), 200).await;
    assert_eq!(data["document"], s["document"]);
    assert_eq!(data, act(&a, &u, get.clone(), 200).await);
    for word in [
        "Other private",
        "source_digest",
        "patient_id",
        "request_id",
        "events",
        "grant_id",
        "instructions_id",
        "patient_actions",
        "fee_cents",
        "fingerprint",
        "recorded_by",
    ] {
        assert!(!data.to_string().contains(word), "{word}")
    }
    act(&a, &u, print.clone(), 409).await;
    act(
        &a,
        &u,
        json!({"action":"acknowledge_summary","received":false}),
        422,
    )
    .await;
    let received = act(&a, &u, ack.clone(), 200).await;
    assert!(received["summary"]["received_at"].is_string());
    let again = act(&a, &u, ack, 200).await;
    assert_eq!(received["summary"], again["summary"]);
    let (next, view) = open(&a, &t, grant(&s, true)).await;
    assert_eq!(
        view["summary"]["received_at"],
        received["summary"]["received_at"]
    );
    act(&a, &next, print.clone(), 409).await;
    act(&a, &next, get, 200).await;
    assert_eq!(data, act(&a, &next, print, 200).await);
    let db = state(&a, &t).await;
    let actions = db["summary_actions"].as_array().unwrap();
    let counts = |op: &str| actions.iter().filter(|r| r["action"] == op).count();
    assert_eq!(counts("portal_release"), 2);
    assert_eq!(counts("portal_open"), 2);
    assert_eq!(counts("portal_print"), 1);
    assert_eq!(counts("portal_receipt"), 1);
    assert_eq!(actions[2]["recorded_by"]["role"], "patient_portal");
}
#[tokio::test]
async fn summary_pass_replaces_no_copies_implicitly_and_failed_issuance_retains_the_previous_grant()
{
    let (a, t, _) = demo_with_admin().await;
    let s = sign(&a, &t, plan()).await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let (token, _) = open(&a, &doc, grant(&s, true)).await;
    let mut wrong = grant(&s, true);
    wrong["patient_id"] = json!(4);
    call(&a, &t, ISSUE, wrong, 422).await;
    for (k, v, status) in [
        ("verified", json!(false), 422),
        ("allow_print", Value::Null, 422),
        ("source_digest", json!("unknown"), 409),
        ("resources", json!([]), 422),
    ] {
        let mut q = grant(&s, true);
        q["summary"][k] = v;
        call(&a, &t, ISSUE, q, status).await;
    }
    let first = act(&a, &token, json!({"action":"open_summary"}), 200).await;
    assert_eq!(first["document"], s["document"]);
    let mut other = plan();
    other["query"]["title"] = json!("Updated summary");
    other["previous_id"] = s["id"].clone();
    other["reason"] = json!("Amended text");
    let new = sign(&a, &doc, other).await;
    let refreshed = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert!(refreshed["summary"].is_null());
    for action in ["open_summary", "print_summary"] {
        act(&a, &token, json!({"action":action}), 409).await;
    }
    act(
        &a,
        &token,
        json!({"action":"acknowledge_summary","received":true}),
        409,
    )
    .await;
    call(&a, &doc, ISSUE, grant(&s, true), 409).await;
    let (u, v) = open(&a, &doc, grant(&new, true)).await;
    assert_eq!(v["summary"]["title"], "Updated summary");
    call(&a, &doc, LOG, event(&new, "withdraw"), 200).await;
    act(&a, &u, json!({"action":"open_summary"}), 409).await;
}
#[tokio::test]
async fn summary_pass_requires_portal_clinical_and_document_permissions_and_current_chart_sources()
{
    for key in ["portal", "clinical", "documents"] {
        let (a, t, _) = demo_with_admin().await;
        let staff = super::permissions::setup(&a, &t, "clinician", json!([key])).await;
        let s = sign(&a, &t, plan()).await;
        call(&a, &staff, ISSUE, grant(&s, true), 403).await;
    }
    let (a, t, _) = demo_with_admin().await;
    let s = sign(&a, &t, plan()).await;
    for role in ["read_only", "billing", "receptionist"] {
        let other = demo_staff(&a, &t, role).await;
        call(&a, &other, ISSUE, grant(&s, false), 403).await;
    }
    let (token, _) = open(&a, &t, grant(&s, true)).await;
    call(&a, &t, super::vitals::SUBMIT, super::vitals::example(), 200).await;
    let shown = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert!(shown["summary"].is_null());
    act(&a, &token, json!({"action":"open_summary"}), 409).await;
    call(&a, &t, ISSUE, grant(&s, true), 409).await;
}
#[tokio::test]
async fn summary_pass_reviewing_staff_permissions_changes_existing_portal_access() {
    let (a, t, _) = demo_with_admin().await;
    let doc = demo_staff(&a, &t, "clinician").await;
    let s = sign(&a, &doc, plan()).await;
    let (token, _) = open(&a, &doc, grant(&s, true)).await;
    act(&a, &token, json!({"action":"open_summary"}), 200).await;
    let g=call(&a,&t,"/api/access/groups",json!({"name":"No outside copies","role":"clinician","reason":"Rights updated","blocked":["documents"],"archive":false,"confirm":true}),200).await;
    call(&a,&t,"/api/access/assign",json!({"role":"clinician","group_id":g["group"]["id"],"revision":g["group"]["revision"],"staff":[{"id":s["recorded_by"]["id"],"assignment_id":0,"active":true}],"reason":"Updated","confirm":true}),200).await;
    act(&a, &token, json!({"action":"print_summary"}), 409).await;
    act(
        &a,
        &token,
        json!({"action":"acknowledge_summary","received":true}),
        409,
    )
    .await;
    let view = act(&a, &token, json!({"action":"refresh"}), 200).await;
    assert!(view["summary"].is_null());
    assert_eq!(
        state(&a, &t).await["summary_actions"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
