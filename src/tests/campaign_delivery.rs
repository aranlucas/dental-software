use super::campaigns::{grant, read};
use super::cycles::edit;
use super::implants::state;
use super::ortho::call;
use super::*;
pub(super) const DRAFT: &str = "/api/campaigns/draft";
pub(super) const PREVIEW: &str = "/api/campaigns/preview";
pub(super) const PREPARE: &str = "/api/campaigns/prepare";
pub(super) const REVIEW: &str = "/api/campaigns/review";
pub(super) const DISPATCH: &str = "/api/campaigns/dispatch";
pub(super) const SHEET: &str = "/api/campaigns/worksheet";
pub(super) const REPORT: &str = "/api/campaigns/outcome";
pub(super) fn first() -> Value {
    json!({"archive":false,"prior_id":null,"message":{"title":"Practice update","purpose":"announcement","subject":"New hours","body":"Hello {greeting}, call to learn more.","sms":"Our office has new hours.","channels":["portal","email","text"],"prefer":false,"starts_at":"","open_days":7,"cooldown_days":14,"scope":{"columns":["name"],"sort":"name","descending":false,"filters":{}},"selected":[]},
 "request_id":"campaign-draft-for-audience","reason":"Internal review","confirm":true})
}
pub(super) async fn preview(a: &Router, t: &str, d: &Value) -> Value {
    call(a, t, PREVIEW, json!({"draft_id":d["id"]}), 200).await
}
pub(super) fn approval(prev: &Value, ids: Value) -> Value {
    json!({"draft_id":prev["draft_id"],"digest":prev["digest"],"selected":ids,"request_id":format!("campaign-prepare-review-{}",prev["draft_id"]),"confirm":true})
}
pub(super) async fn review(a: &Router, t: &str, d: &Value) -> Value {
    call(a, t, REVIEW, json!({"run_id":d["id"]}), 200).await
}
pub(super) fn dispatch(v: &Value, action: &str, ids: Value) -> Value {
    json!({"run_id":v["run_id"],"digest":v["digest"],"selected":ids,"action":action,"note":"Staff review","confirm":true,"request_id":format!("campaign-action-{action}-{}",v["run_id"])})
}
pub(super) async fn prepare(a: &Router, t: &str, ids: Value) -> Value {
    let d = call(a, t, DRAFT, first(), 200).await;
    let prev = preview(a, t, &d).await;
    call(a, t, PREPARE, approval(&prev, ids), 200).await
}

#[tokio::test]
async fn campaign_delivery_only_admin_can_prepare_checked_lists_and_current_previews() {
    let (a, t, _) = demo_with_admin().await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    call(&a, &desk, DRAFT, first(), 403).await;
    for (k, value) in [
        ("body", json!("Your recall is {recall_date}")),
        ("subject", json!("Hello\nthere")),
        ("channels", json!(["email", "email"])),
        ("selected", json!([1, 1])),
        ("starts_at", json!("invalid")),
    ] {
        let mut q = first();
        q["message"][k] = value;
        call(&a, &t, DRAFT, q, 422).await;
    }
    let d = call(&a, &t, DRAFT, first(), 200).await;
    let empty = preview(&a, &t, &d).await;
    assert!(
        empty["rows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|r| r["hold"].is_string())
    );
    grant(&a, &t, 1, json!(["portal"])).await;
    call(&a, &t, PREPARE, approval(&empty, json!([1])), 409).await;
    let current = preview(&a, &t, &d).await;
    assert!(
        current["rows"][0]["body"]
            .as_str()
            .unwrap()
            .starts_with("Hello Alex")
    );
    call(&a, &t, PREPARE, approval(&current, json!([1, 4])), 409).await;
    let mut revised = first();
    revised["prior_id"] = d["id"].clone();
    revised["request_id"] = json!("campaign-revised-version");
    revised["message"]["selected"] = json!([1]);
    let version = call(&a, &t, DRAFT, revised, 200).await;
    call(&a, &t, PREPARE, approval(&current, json!([1])), 409).await;
    assert_eq!(
        preview(&a, &t, &version).await["rows"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    for r in ["billing", "receptionist", "clinician", "read_only"] {
        let user = if r == "receptionist" {
            desk.clone()
        } else {
            demo_staff(&a, &t, r).await
        };
        call(&a, &user, PREVIEW, json!({"draft_id":version["id"]}), 403).await;
        assert_eq!(state(&a, &user).await["campaign_drafts"], json!([]));
    }
}
#[tokio::test]
async fn campaign_delivery_rechecks_contact_and_blocks_redirects_and_double_posting() {
    let (a, t, _) = demo_with_admin().await;
    edit(&a, &t, 4, json!({"email":"jc@example.test"})).await;
    grant(&a, &t, 1, json!(["portal"])).await;
    grant(&a, &t, 4, json!(["email", "portal"])).await;
    let run = prepare(&a, &t, json!([1, 4])).await;
    let view = review(&a, &t, &run).await;
    assert_eq!(view["rows"][1]["channel"], "portal");
    let post = dispatch(&view, "post", json!([1, 4]));
    grant(&a, &t, 4, json!(["email"])).await;
    call(&a, &t, DISPATCH, post, 409).await;
    let view = review(&a, &t, &run).await;
    assert_eq!(view["rows"][1]["stage"], "held");
    assert!(view["rows"][1]["destination"].is_null());
    call(
        &a,
        &t,
        DISPATCH,
        dispatch(&view, "post", json!([1, 4])),
        409,
    )
    .await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    let q = dispatch(&view, "post", json!([1]));
    let posted = call(&a, &t, DISPATCH, q.clone(), 200).await;
    assert_eq!(posted, call(&a, &t, DISPATCH, q, 200).await);
    let after = review(&a, &t, &run).await;
    assert_eq!(after["rows"][0]["stage"], "posted");
    call(
        &a,
        &t,
        DISPATCH,
        dispatch(&after, "cancel", json!([4])),
        200,
    )
    .await;
    let snapshot = state(&a, &t).await;
    assert_eq!(snapshot["communications"].as_array().unwrap().len(), 1);
    assert_eq!(snapshot["communications"][0]["patient_id"], 1);
    assert!(
        !snapshot["communications"][0]
            .to_string()
            .contains("Staff review")
    );
    let mut copy = first();
    copy["request_id"] = json!("campaign-another-one");
    let other = call(&a, &t, DRAFT, copy, 200).await;
    assert!(
        preview(&a, &t, &other).await["rows"][0]["hold"]
            .as_str()
            .unwrap()
            .contains("minimum interval")
    );
}
#[tokio::test]
async fn campaign_delivery_handoffs_check_permission_again_and_reconcile_only_released_references()
{
    let (a, t, _) = demo_with_admin().await;
    for pid in [1, 4] {
        edit(
            &a,
            &t,
            pid,
            json!({"email":format!("person{pid}@example.test")}),
        )
        .await;
        grant(&a, &t, pid, json!(["email"])).await;
    }
    let run = prepare(&a, &t, json!([1, 4])).await;
    let view = review(&a, &t, &run).await;
    let q = dispatch(&view, "handoff", json!([1, 4]));
    let batch = call(&a, &t, DISPATCH, q.clone(), 200).await;
    assert_eq!(batch, call(&a, &t, DISPATCH, q, 200).await);
    let view = review(&a, &t, &run).await;
    let r = &view["rows"][0]["reference"];
    let other = &view["rows"][1]["reference"];
    let mut record = json!({"run_id":run["id"],"results":[{"reference":r,"stage":"delivered"}],"note":"Outside receipt","confirm":true,"request_id":"campaign-outcome-first"});
    call(&a, &t, REPORT, record.clone(), 409).await;
    grant(&a, &t, 4, json!([])).await;
    let download = json!({"run_id":run["id"],"batch_id":batch["id"],"confirm":true});
    let sheet = call(&a, &t, SHEET, download.clone(), 200).await;
    assert_eq!(sheet["withheld"], 1);
    assert_eq!(sheet["rows"][0]["reference"], *r);
    assert!(!sheet.to_string().contains("person4") && !sheet.to_string().contains("patient_id"));
    for reference in [r.clone(), json!("missing"), other.clone()] {
        let mut bad = record.clone();
        bad["results"]
            .as_array_mut()
            .unwrap()
            .push(json!({"reference":reference,"stage":"delivered"}));
        call(&a, &t, REPORT, bad, 409).await;
        assert_eq!(
            state(&a, &t).await["campaign_deliveries"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }
    record["results"]
        .as_array_mut()
        .unwrap()
        .push(json!({"reference":other,"stage":"not_sent"}));
    call(&a, &t, REPORT, record, 200).await;
    call(&a, &t, SHEET, download, 409).await;
    assert_eq!(state(&a, &t).await["communications"], json!([]));
    assert_eq!(read(&a, &t, 4).await["history"][0]["channels"], json!([]));
}
#[tokio::test]
async fn campaign_delivery_respects_embargo_and_cancel_before_scheduled_start() {
    let (a, t, _) = demo_with_admin().await;
    grant(&a, &t, 1, json!(["portal"])).await;
    let mut q = first();
    q["message"]["starts_at"] = json!(format!(
        "{}T12:00",
        super::ortho::date_at(1).as_str().unwrap()
    ));
    let d = call(&a, &t, DRAFT, q, 200).await;
    let prev = preview(&a, &t, &d).await;
    let run = call(&a, &t, PREPARE, approval(&prev, json!([1])), 200).await;
    let view = review(&a, &t, &run).await;
    assert_eq!(view["rows"][0]["stage"], "scheduled");
    call(&a, &t, DISPATCH, dispatch(&view, "post", json!([1])), 409).await;
    call(&a, &t, DISPATCH, dispatch(&view, "cancel", json!([1])), 200).await;
    assert_eq!(review(&a, &t, &run).await["rows"][0]["stage"], "cancelled");
}
