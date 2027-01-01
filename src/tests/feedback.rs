use super::implants::state;
use super::ortho::call;
use super::*;
pub(super) const EDITION: &str = "/api/feedback/edition";
pub(super) const WORK: &str = "/api/feedback/work";
pub(super) const ISSUE: &str = "/api/feedback/issue";
pub(super) const END: &str = "/api/feedback/end";
pub(super) const ENTER: &str = "/api/survey/enter";
pub(super) const ACT: &str = "/api/survey/action";
pub(super) fn template(mode: &str) -> Value {
    json!({"name":"How was your visit?","intro":"Your feedback is optional.","mode":mode,"status":"published","questions":[
 {"kind":"rating","prompt":"Visit rating","required":true},{"kind":"recommend","prompt":"Likelihood of recommending","required":false},
 {"kind":"multiple","prompt":"What worked well?","options":["Welcome","Clear estimates","Scheduling"],"required":false},
 {"kind":"yes_no","prompt":"Easy to find?","required":false}],"note":"Private setup note","request_id":format!("survey-edition-{mode}"),"confirm":true})
}
pub(super) async fn attended(a: &Router, t: &str) -> Value {
    super::departures::seat(a, t).await;
    super::departures::step(a, t, "complete").await;
    state(a, t).await["appointments"][0].clone()
}
pub(super) fn linked(f: &Value, visit: &Value) -> Value {
    json!({"edition_id":f["id"],"patient_id":1,"appointment_id":visit["id"],"start":visit["start"],"name":"Alex Rivera","confirm":true})
}
pub(super) fn unlinked(f: &Value) -> Value {
    json!({"edition_id":f["id"],"confirm":true})
}
pub(super) async fn start(a: &Router, t: &str, v: Value) -> (String, Value, Value) {
    let issued = call(a, t, ISSUE, v, 200).await;
    let entry = json!({"pass":issued["pass"]});
    let (status, s) = request(a, "POST", ENTER, entry.clone()).await;
    assert_eq!(status, 200);
    assert_eq!(request(a, "POST", ENTER, entry).await.0, 401);
    for secret in [
        "Alex",
        "Morgan",
        "Rivera",
        "Dr.",
        "Private setup",
        "staff",
        "appointment_id",
        "patient_id",
        "edition_id",
        "reference",
        "recorded_by",
    ] {
        assert!(!s.to_string().contains(secret), "{secret}: {s}");
    }
    (
        s["token"].as_str().unwrap().to_string(),
        s["view"].clone(),
        issued,
    )
}
pub(super) fn answers() -> Value {
    json!({"action":"submit","answers":[4,0,[2,0],null],"confirm":true})
}

#[tokio::test]
async fn feedback_unlinked_responses_only_accumulate_counts_and_reject_identifiers_and_free_text() {
    let (a, t, _) = demo_with_admin().await;
    let mut bad = template("unlinked");
    bad["questions"][0]["kind"] = json!("comment");
    call(&a, &t, EDITION, bad, 422).await;
    let form = call(&a, &t, EDITION, template("unlinked"), 200).await;
    let mut q = unlinked(&form);
    q["patient_id"] = json!(1);
    call(&a, &t, ISSUE, q, 422).await;
    for n in 0..2 {
        let (u, v, _) = start(&a, &t, unlinked(&form)).await;
        assert_eq!(v["mode"], "unlinked");
        call(
            &a,
            &u,
            "/api/portal/action",
            json!({"action":"refresh"}),
            401,
        )
        .await;
        for (k, val) in [
            ("followup", json!(true)),
            ("patient_id", json!(4)),
            ("answers", json!([0, 1, [1], 1])),
            ("answers", json!([1, 2, [1, 1], 1])),
            ("answers", json!([3, 10, null, true])),
            ("answers", json!([null, 1, null, null])),
        ] {
            let mut wrong = answers();
            wrong[k] = val;
            call(&a, &u, ACT, wrong, 422).await;
        }
        let mut post = answers();
        if n == 1 {
            post["answers"] = json!([5, 10, null, 0]);
        }
        assert_eq!(
            call(&a, &u, ACT, post.clone(), 200).await,
            json!({"received":true})
        );
        call(&a, &u, ACT, post, 401).await;
    }
    let s = state(&a, &t).await;
    assert_eq!(s["visit_feedback"], json!([]));
    let tally = &s["unlinked_feedback"][0];
    assert_eq!(tally["total"], 2);
    assert!(tally.get("patient_id").is_none() && tally.get("answers").is_none());
    assert_eq!(tally["questions"][0]["counts"], json!([0, 0, 0, 1, 1]));
    assert_eq!(tally["questions"][2]["counts"], json!([1, 0, 1]));
    assert_eq!(tally["questions"][3]["answered"], 1);
}
#[tokio::test]
async fn feedback_visit_requires_completion_and_limits_each_survey_to_one_response_across_versions()
{
    let (a, t, _) = demo_with_admin().await;
    let mut draft = template("visit");
    draft["questions"][3]["kind"] = json!("comment");
    let f = call(&a, &t, EDITION, draft.clone(), 200).await;
    let first = state(&a, &t).await["appointments"][0].clone();
    call(&a, &t, ISSUE, linked(&f, &first), 409).await;
    let visit = attended(&a, &t).await;
    let desk = demo_staff(&a, &t, "receptionist").await;
    let mut bad = linked(&f, &visit);
    bad["patient_id"] = json!(4);
    call(&a, &desk, ISSUE, bad, 409).await;
    let (u, v, _) = start(&a, &desk, linked(&f, &visit)).await;
    assert_eq!(v["mode"], "visit");
    call(&a, &desk, ISSUE, linked(&f, &visit), 409).await;
    let mut post = answers();
    post["followup"] = json!(true);
    post["answers"][3] = json!("Private visit feedback");
    call(&a, &u, ACT, post, 200).await;
    let s = state(&a, &t).await;
    assert_eq!(s["visit_feedback"][0]["patient_id"], 1);
    assert_eq!(
        s["visit_feedback"][0]["answers"][3],
        "Private visit feedback"
    );
    draft["last_id"] = f["id"].clone();
    draft["request_id"] = json!("survey-edition-next-version");
    let new = call(&a, &t, EDITION, draft, 200).await;
    call(&a, &desk, ISSUE, linked(&new, &visit), 409).await;
    let safe = call(&a, &desk, WORK, Value::Null, 200).await;
    assert_eq!(safe["answered"].as_array().unwrap().len(), 1);
    assert!(!safe.to_string().contains("Private visit"));
    for role in ["read_only", "clinician", "billing"] {
        let user = demo_staff(&a, &t, role).await;
        call(&a, &user, WORK, Value::Null, 403).await;
        call(&a, &user, ISSUE, linked(&new, &visit), 403).await;
        assert_eq!(state(&a, &user).await["visit_feedback"], json!([]));
    }
    assert_eq!(state(&a, &desk).await["visit_feedback"], json!([]));
    call(&a, &desk, EDITION, template("visit"), 403).await;
}
#[tokio::test]
async fn feedback_pass_ends_on_issuer_revocation_survey_change_or_permission_restriction() {
    let (a, t, _) = demo_with_admin().await;
    let original = template("unlinked");
    let f = call(&a, &t, EDITION, original.clone(), 200).await;
    let limited = super::permissions::setup(&a, &t, "receptionist", json!(["portal"])).await;
    call(&a, &limited, ISSUE, unlinked(&f), 403).await;
    let (u, _, p) = start(&a, &t, unlinked(&f)).await;
    let close = json!({"reference":p["reference"],"confirm":true});
    call(&a, &limited, END, close.clone(), 403).await;
    call(&a, &t, END, close, 200).await;
    call(&a, &u, ACT, answers(), 401).await;
    let (u, _, _) = start(&a, &t, unlinked(&f)).await;
    let mut q = original;
    q["last_id"] = f["id"].clone();
    q["request_id"] = json!("feedback-retire-current");
    q["status"] = json!("retired");
    call(&a, &t, EDITION, q, 200).await;
    call(&a, &u, ACT, answers(), 401).await;
    call(&a, &t, ISSUE, unlinked(&f), 409).await;
}
#[tokio::test]
async fn feedback_templates_validate_choice_wording_versions_and_pass_termination() {
    let (a, t, _) = demo_with_admin().await;
    let mut d = template("visit");
    d["status"] = json!("draft");
    for (k, v) in [
        ("kind", json!("recommend")),
        ("prompt", json!("visit rating")),
        ("options", json!(["same", "Same"])),
        ("required", json!("false")),
    ] {
        let mut invalid = d.clone();
        invalid["questions"][2][k] = v;
        call(&a, &t, EDITION, invalid, 422).await;
    }
    let first = call(&a, &t, EDITION, d.clone(), 200).await;
    assert_eq!(call(&a, &t, EDITION, d.clone(), 200).await, first);
    call(&a, &t, ISSUE, unlinked(&first), 409).await;
    d["last_id"] = first["id"].clone();
    d["status"] = json!("published");
    call(&a, &t, EDITION, d.clone(), 409).await;
    d["request_id"] = json!("feedback-publish-review");
    let second = call(&a, &t, EDITION, d.clone(), 200).await;
    assert_eq!(second["survey_id"], first["id"]);
    d["request_id"] = json!("feedback-branch-invalid");
    call(&a, &t, EDITION, d.clone(), 409).await;
    let visit = attended(&a, &t).await;
    let (u, _, _) = start(&a, &t, linked(&second, &visit)).await;
    d["last_id"] = second["id"].clone();
    d["mode"] = json!("unlinked");
    call(&a, &t, EDITION, d.clone(), 422).await;
    d["mode"] = json!("visit");
    d["intro"] = json!("Next version");
    let third = call(&a, &t, EDITION, d, 200).await;
    call(&a, &u, ACT, json!({"action":"refresh"}), 401).await;
    let (u, _, _) = start(&a, &t, linked(&third, &visit)).await;
    call(&a, &u, ACT, json!({"action":"exit"}), 200).await;
    call(&a, &u, ACT, json!({"action":"refresh"}), 401).await;
    assert_eq!(state(&a, &t).await["visit_feedback"], json!([]));
}
