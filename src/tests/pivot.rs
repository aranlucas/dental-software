use super::migration::state;
use super::*;
fn view(source: &str) -> Value {
    json!({"name":"Daily visits","shared":false,"layout":{"source":source,"period":"quarter","rows":["day"],"column":"patient","metrics":["count","people"],"filters":[{"field":"patient","op":"contains","value":"example"}],"order":"descending","display":"both"}})
}
async fn save(app: &Router, t: &str, v: Value, code: u16) -> Value {
    let (s, r) = authenticated_request(app, t, "POST", "/api/analysis/save", v).await;
    assert_eq!(s, code, "{r}");
    r
}
async fn remove(app: &Router, t: &str, v: &Value, code: u16) {
    let (s, r) = authenticated_request(
        app,
        t,
        "POST",
        "/api/analysis/archive",
        json!({"id":v["id"],"revision":v["revision"]}),
    )
    .await;
    assert_eq!(s, code, "{r}");
}
#[tokio::test]
async fn pivot_sources_and_shared_reports_are_filtered_by_current_roles() {
    let (a, t, _) = demo_with_admin().await;
    let billing = demo_staff(&a, &t, "billing").await;
    let doctor = demo_staff(&a, &t, "clinician").await;
    let reception = demo_staff(&a, &t, "receptionist").await;
    let reader = demo_staff(&a, &t, "read_only").await;
    let mut public = view("ledger");
    public["shared"] = json!(true);
    public["name"] = json!("Net charges");
    public["layout"]["metrics"] = json!(["charges"]);
    let posted = save(&a, &t, public.clone(), 201).await;
    save(&a, &billing, public.clone(), 403).await;
    save(&a, &doctor, view("ledger"), 403).await;
    save(&a, &billing, view("procedures"), 403).await;
    save(&a, &reception, view("claims"), 403).await;
    save(&a, &reader, view("recalls"), 403).await;
    for token in [&reception, &doctor] {
        let v = state(&a, token).await;
        assert!(v["analysis_sources"]["ledger"].is_null());
        assert!(v["analysis_sources"]["claims"].is_null());
        assert!(v["analysis_sources"]["appointments"].is_object());
        assert_eq!(v["analysis_views"], json!([]));
    }
    for token in [&t, &billing, &reader] {
        let v = state(&a, token).await;
        assert_eq!(v["analysis_views"], json!([posted]));
    }
    let own = save(&a, &doctor, view("procedures"), 201).await;
    assert_eq!(state(&a, &doctor).await["analysis_views"], json!([own]));
    assert_eq!(state(&a, &t).await["analysis_views"], json!([posted]));
    remove(&a, &billing, &posted, 403).await;
    remove(&a, &t, &own, 403).await;
    remove(&a, &doctor, &own, 200).await;
    remove(&a, &doctor, &own, 409).await;
    remove(&a, &t, &posted, 200).await;
    assert_eq!(state(&a, &billing).await["analysis_views"], json!([]));
}
#[tokio::test]
async fn pivot_layout_requires_valid_dimensions_measures_relative_dates_and_filters() {
    let (a, t, _) = demo_with_admin().await;
    let v = view("appointments");
    for (k, invalid) in [
        ("column", json!("day")),
        ("rows", json!(["day", "day"])),
        ("rows", json!(["age"])),
        ("rows", json!([])),
        ("metrics", json!(["production"])),
        ("metrics", json!(["count", "count"])),
        ("metrics", json!([])),
        ("period", json!("custom")),
        ("from", json!("2024-01-01")),
        ("order", json!("bad")),
        (
            "filters",
            json!([{"field":"address","op":"contains","value":"street"}]),
        ),
        (
            "filters",
            json!([{"field":"patient","op":"not","value":"Demo"}]),
        ),
        ("patient", json!(42)),
    ] {
        let mut edit = v.clone();
        edit["layout"][k] = invalid;
        save(&a, &t, edit, 422).await;
    }
    let mut edit = v.clone();
    edit["layout"]["period"] = json!("custom");
    edit["layout"]["from"] = json!("2024-01-01");
    edit["layout"]["to"] = json!("2025-01-01");
    save(&a, &t, edit.clone(), 422).await;
    edit["layout"]["to"] = json!("2024-12-31");
    save(&a, &t, edit, 201).await;
    save(&a, &t, v, 409).await;
}
