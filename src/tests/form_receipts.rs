use super::{
    ortho::call,
    portal::{act, enter},
    *,
};

async fn draft(a: &Router, admin: &str, patient: i64) -> Value {
    let t=call(a,admin,"/api/form-templates/create",json!({"title":format!("Personal preferences {patient}"),"kind":"intake","body":"Example body","fields":[{"key":"contact","label":"When to call","type":"text","required":true},{"key":"visit","label":"Best date","type":"date","required":false}]}),201).await;
    call(
        a,
        admin,
        "/api/patient-forms/create",
        json!({"patient_id":patient,"template_id":t["id"]}),
        201,
    )
    .await["id"]
        .clone()
}
async fn pass(a: &Router, admin: &str, ids: Value, print: bool) -> String {
    let issued = call(
        a,
        admin,
        "/api/portal/issue",
        json!({"patient_id":1,"form_ids":ids,"show_balance":false,"allow_form_print":print}),
        200,
    )
    .await;
    let (token, view) = enter(a, json!({"pass":issued["pass"]})).await;
    assert_eq!(view["signed_forms"], json!([]));
    token
}
fn submit(id: &Value) -> Value {
    json!({"action":"sign","id":id,"answers":{"contact":"Fictional answer"},"signer_name":"Jordan Example","signer_role":"guardian","guardian_relationship":"Parent","acknowledged":true,"signature_method":"drawn","strokes":[[{"x":0.1254,"y":0.0},{"x":1.0,"y":0.9207}]]})
}

#[tokio::test]
async fn signed_copies_are_scoped_to_the_submitting_pass_and_checked_again_at_print() {
    let (a, admin, _) = demo_with_admin().await;
    let id = draft(&a, &admin, 1).await;
    let other = draft(&a, &admin, 4).await;
    let t = pass(&a, &admin, json!([id]), true).await;
    let read = json!({"action":"open_form","id":id});
    let print = json!({"action":"print_form","id":id});
    act(&a, &t, read.clone(), 422).await;
    let mut malformed = submit(&id);
    malformed["strokes"] = json!([]);
    act(&a, &t, malformed, 422).await;
    act(&a, &t, print.clone(), 422).await;
    let view = act(&a, &t, submit(&id), 200).await;
    assert_eq!(view["signed_forms"][0]["id"], id);
    for needle in [
        "Fictional answer",
        "Jordan Example",
        "strokes",
        "captured_actor",
        "sha256",
    ] {
        assert!(!view.to_string().contains(needle), "{needle}");
    }
    act(&a, &t, json!({"action":"open_form","id":other}), 422).await;
    act(
        &a,
        &t,
        json!({"action":"print_form","id":id,"patient_id":1}),
        422,
    )
    .await;
    let copy = act(&a, &t, read.clone(), 200).await;
    assert_eq!(copy["allow_print"], true);
    assert_eq!(copy["signature"]["strokes"], submit(&id)["strokes"]);
    assert_eq!(copy["signature"]["guardian_relationship"], "Parent");
    assert_eq!(copy["patient"], "Alex Rivera");
    assert_eq!(
        copy["answers"][0],
        json!({"label":"When to call","value":"Fictional answer"})
    );
    assert!(copy["answers"][1]["value"].is_null());
    for key in [
        "captured_actor",
        "patient_snapshot",
        "patient_id",
        "template_id",
        "sha256",
        "dob",
        "correction",
        "answers_map",
    ] {
        assert!(copy.get(key).is_none())
    }
    assert_eq!(act(&a, &t, print.clone(), 200).await, copy);
    call(
        &a,
        &admin,
        &format!("/api/patient-forms/{id}/correct"),
        json!({"reason":"Private staff correction","revision":2}),
        201,
    )
    .await;
    act(&a, &t, read, 409).await;
    act(&a, &t, print, 409).await;
    assert_eq!(
        act(&a, &t, json!({"action":"refresh"}), 200).await["signed_forms"],
        json!([])
    );
}

#[tokio::test]
async fn print_is_opt_in_and_reissuing_a_pass_never_shares_old_copies() {
    let (a, admin, _) = demo_with_admin().await;
    let id = draft(&a, &admin, 1).await;
    for value in [json!(true), json!("true")] {
        call(
            &a,
            &admin,
            "/api/portal/issue",
            json!({"patient_id":1,"form_ids":[],"show_balance":false,"allow_form_print":value}),
            422,
        )
        .await;
    }
    let token = pass(&a, &admin, json!([id]), false).await;
    act(&a, &token, submit(&id), 200).await;
    let read = json!({"action":"open_form","id":id});
    assert_eq!(
        act(&a, &token, read.clone(), 200).await["allow_print"],
        false
    );
    act(&a, &token, json!({"action":"print_form","id":id}), 422).await;
    let new = pass(&a, &admin, json!([]), false).await;
    act(&a, &token, read.clone(), 401).await;
    act(&a, &new, read, 422).await;
}

#[tokio::test]
async fn a_pass_cannot_inspect_answers_signed_by_staff_or_a_changed_patient() {
    let (a, admin, db) = demo_with_admin().await;
    let first = draft(&a, &admin, 1).await;
    let t = pass(&a, &admin, json!([first]), true).await;
    let (s, _) = authenticated_request(
        &a,
        &admin,
        "PUT",
        &format!("/api/patient-forms/{first}"),
        json!({"revision":1,"answers":{"contact":"Staff entry"}}),
    )
    .await;
    assert_eq!(s, 200);
    call(&a,&admin,&format!("/api/patient-forms/{first}/finalize"),json!({"revision":2,"signer_name":"Jordan Example","signer_role":"patient","acknowledged":true,"signature_method":"typed","strokes":[]}),200).await;
    act(&a, &t, submit(&first), 409).await;
    act(&a, &t, json!({"action":"open_form","id":first}), 422).await;
    let v = act(&a, &t, json!({"action":"refresh"}), 200).await;
    assert_eq!(v["signed_forms"], json!([]));
    assert!(!v.to_string().contains("Staff entry"));
    let id = draft(&a, &admin, 1).await;
    let token = pass(&a, &admin, json!([id]), true).await;
    db.lock().unwrap().execute("UPDATE records SET data=json_set(data,'$.name','Different Example') WHERE kind='patients' AND id=1",[]).unwrap();
    act(&a, &token, submit(&id), 409).await;
    assert_eq!(
        act(&a, &token, json!({"action":"refresh"}), 200).await["forms"],
        json!([])
    );
}
