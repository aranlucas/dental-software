//! Audited billed-price selection and explicit refresh of unposted planned treatment.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    scope: String,
    target_id: i64,
    expected_assignment_id: Option<i64>,
    version_id: Option<i64>,
    #[serde(default = "ordinary_rule")]
    pricing_rule: String,
    #[serde(default)]
    use_ucr_for_exclusions: bool,
    #[serde(default)]
    exclusion_policy: Option<String>,
    reason: String,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Inputs {
    patient_id: i64,
    procedure_ids: Vec<i64>,
    provider_id: i64,
    clinic_id: Option<i64>,
    fee_date: String,
    #[serde(default)]
    use_medical_fees: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Apply {
    inputs: Inputs,
    expected: Value,
    selected_ids: Vec<i64>,
    reason: String,
    request_id: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PlanClassification {
    plan_id: i64,
    expected: Value,
    is_medical: bool,
    reason: String,
}
pub(super) async fn classify_plan(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<PlanClassification>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    note(&q.reason)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let before = record(&tx, "insurance_plans", q.plan_id)?;
    if before != q.expected {
        return Err(conflict("Plan changed; reopen classification"));
    }
    if before["is_medical"].as_bool().unwrap_or(false) == q.is_medical {
        return Err(conflict("No plan classification change"));
    }
    let mut after = before.clone();
    after["is_medical"] = json!(q.is_medical);
    after["updated_at"] = json!(Utc::now().to_rfc3339());
    save(&tx, "insurance_plans", q.plan_id, &after)?;
    let event = insert(
        &tx,
        "insurance_plan_classifications",
        json!({"plan_id":q.plan_id,"before":before,"after":after,"reason":q.reason.trim(),"actor":auth::current_actor().map(|a|json!({"id":a.id,"name":a.name,"role":a.role}))}),
    )?;
    audit(
        &tx,
        "plan_classified",
        "insurance_plan_classifications",
        integer(&event, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(event))
}
fn ordinary_rule() -> String {
    "ordinary".into()
}
fn note(s: &str) -> ApiResult<()> {
    if s.trim().is_empty() || s.len() > 2000 {
        return Err(bad("Reason required, up to 2000 bytes"));
    }
    Ok(())
}
fn current<'a>(events: &'a [Value], scope: &str, id: i64) -> Option<&'a Value> {
    events
        .iter()
        .filter(|e| e["scope"] == scope && e["target_id"] == id)
        .max_by_key(|e| e["id"].as_i64().unwrap_or(0))
}
fn target(c: &Connection, scope: &str, id: i64) -> ApiResult<Value> {
    if scope == "practice" && id == 0 {
        return Ok(json!({"id":0,"name":"Practice default"}));
    }
    let kind = match scope {
        "patient" => "patients",
        "provider" => "providers",
        "plan" => "insurance_plans",
        _ => {
            return Err(bad(
                "Billed assignment scope must be practice, patient, provider or plan",
            ));
        }
    };
    let v = record(c, kind, id)?;
    Ok(json!({"id":id,"name":v["name"],"carrier":v["carrier"],"plan_name":v["plan_name"]}))
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value) -> ApiResult<()> {
    if k == "billed_fee_assignments" {
        target(c, text(v, "scope")?, integer(v, "target_id")?)?;
    } else {
        reference(c, v, "patient_id", "patients")?;
    }
    Ok(())
}
pub(super) async fn assign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Assignment>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    note(&q.reason)?;
    if !["ordinary", "ppo_higher_ucr", "ppo_always_ucr"].contains(&q.pricing_rule.as_str())
        || (q.pricing_rule != "ordinary" && (q.scope != "plan" || q.version_id.is_none()))
    {
        return Err(bad(
            "PPO pricing rules require a plan with a billed schedule version",
        ));
    }
    let policy = q
        .exclusion_policy
        .as_deref()
        .unwrap_or(if q.use_ucr_for_exclusions {
            "use_ucr"
        } else {
            "keep"
        });
    if !["keep", "use_ucr", "practice_default"].contains(&policy)
        || (policy != "keep" && !["plan", "practice"].contains(&q.scope.as_str()))
        || (policy == "practice_default" && q.scope != "plan")
        || (q.use_ucr_for_exclusions && policy != "use_ucr")
    {
        return Err(bad(
            "Exclusion policy must be keep/use_ucr for practice or keep/use_ucr/practice_default for a plan",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let target = target(&tx, &q.scope, q.target_id)?;
    let events = list(&tx, "billed_fee_assignments")?;
    let prior = current(&events, &q.scope, q.target_id);
    if prior.and_then(|p| p["id"].as_i64()) != q.expected_assignment_id {
        return Err(conflict("Billed fee assignment changed; reopen the form"));
    }
    if let Some(id) = q.version_id {
        let v = record(&tx, "fee_schedule_versions", id)?;
        if v["purpose"] != "billed" {
            return Err(bad("Billed assignments require a billed schedule version"));
        }
    }
    if prior.and_then(|p| p["version_id"].as_i64()) == q.version_id
        && prior
            .and_then(|p| p["pricing_rule"].as_str())
            .unwrap_or("ordinary")
            == q.pricing_rule
        && prior.map(exclusion_mode).unwrap_or("keep") == policy
    {
        return Err(conflict("No billed assignment change"));
    }
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let event = insert(
        &tx,
        "billed_fee_assignments",
        json!({"scope":q.scope,"target_id":q.target_id,"target_snapshot":target,"previous_id":q.expected_assignment_id,"previous_version_id":prior.and_then(|p|p["version_id"].as_i64()),"version_id":q.version_id,"pricing_rule":q.pricing_rule,"use_ucr_for_exclusions":policy=="use_ucr","exclusion_policy":policy,"reason":q.reason.trim(),"actor":actor}),
    )?;
    audit(
        &tx,
        "billed_fee_assigned",
        "billed_fee_assignments",
        integer(&event, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(event))
}
fn exclusion_mode(assignment: &Value) -> &str {
    assignment["exclusion_policy"].as_str().unwrap_or(
        if assignment["use_ucr_for_exclusions"] == true {
            "use_ucr"
        } else {
            "keep"
        },
    )
}
fn financial(p: &Value) -> Value {
    let mut v = json!({});
    for key in [
        "id",
        "patient_id",
        "code",
        "medical_code",
        "description",
        "status",
        "fee_cents",
        "provider",
        "billed_fee_source",
    ] {
        v[key] = p[key].clone();
    }
    v
}
fn entry(
    version: &Value,
    code: &str,
    day: &str,
    provider: i64,
    clinic: Option<i64>,
) -> ApiResult<Value> {
    let fees = version["fees"]
        .as_array()
        .ok_or_else(|| bad("Invalid billed fee version"))?;
    let mut tiers = vec![];
    if version["is_global"] != true {
        if let Some(clinic) = clinic {
            tiers.push((Some(clinic), Some(provider), "clinic_provider"));
        }
        tiers.push((None, Some(provider), "provider"));
        if let Some(clinic) = clinic {
            tiers.push((Some(clinic), None, "clinic"));
        }
    }
    tiers.push((None, None, "default"));
    for (clinic, provider, tier) in tiers {
        if let Some(f) = fees.iter().find(|f| {
            f["code"] == code.trim().to_ascii_uppercase()
                && f["clinic_id"].as_i64() == clinic
                && f["provider_id"].as_i64() == provider
                && f["effective_from"].as_str().is_some_and(|d| d <= day)
                && f["effective_through"]
                    .as_str()
                    .is_some_and(|d| d.is_empty() || d >= day)
        }) {
            return Ok(json!({"tier":tier,"entry":f,"fee_cents":f["cents"],"missing":false}));
        }
    }
    Ok(json!({"missing":true,"fee_cents":null,"tier":null,"entry":null}))
}
fn quote(c: &Connection, q: &Inputs) -> ApiResult<Value> {
    quote_with_draft(c, q, None)
}
fn quote_with_draft(c: &Connection, q: &Inputs, draft: Option<&Value>) -> ApiResult<Value> {
    record(c, "patients", q.patient_id)?;
    let provider = record(c, "providers", q.provider_id)?;
    let clinic = if let Some(id) = q.clinic_id {
        record(c, "clinics", id)?
    } else {
        Value::Null
    };
    let day = date(&json!({"date":q.fee_date}), "date")?;
    if day.to_string() != q.fee_date {
        return Err(bad("Use canonical YYYY-MM-DD fee date"));
    }
    let ids: HashSet<_> = q.procedure_ids.iter().copied().collect();
    if ids.is_empty() || ids.len() > 100 || ids.len() != q.procedure_ids.len() {
        return Err(bad("Select 1–100 distinct procedures"));
    }
    let mut coverages = vec![];
    for e in list(c, "enrollments")? {
        if e["patient_id"] == q.patient_id && finance::coverage_contains(&e, day)? {
            coverages.push(e);
        }
    }
    coverages.sort_by_key(|e| {
        (
            e["priority"].as_i64().unwrap_or(0),
            e["id"].as_i64().unwrap_or(0),
        )
    });
    let plan_id = coverages.first().and_then(|e| e["plan_id"].as_i64());
    let events = list(c, "billed_fee_assignments")?;
    let mut candidates = vec![];
    if let Some(id) = plan_id {
        candidates.push(("plan", id));
    }
    candidates.extend([
        ("patient", q.patient_id),
        ("provider", q.provider_id),
        ("practice", 0),
    ]);
    let assignments:Vec<_>=candidates.iter().map(|(scope,id)|json!({"scope":scope,"target_id":id,"assignment":current(&events,scope,*id)})).collect();
    let chosen = assignments
        .iter()
        .find_map(|a| a["assignment"]["version_id"].as_i64().map(|id| (a, id)));
    let selection = if let Some((binding, id)) = chosen {
        let v = record(c, "fee_schedule_versions", id)?;
        if v["purpose"] != "billed" {
            return Err(bad("Invalid billed schedule assignment"));
        }
        json!({"assignment":binding,"version":v})
    } else {
        Value::Null
    };
    // Coverage ordinal is the dated ordering already used by Enamel, not the
    // possibly sparse priority number. Retain the bounded first-nine selection.
    let mut medical_context = Value::Null;
    let mut medical_selection = selection.clone();
    if q.use_medical_fees {
        for (index, enrollment) in coverages.iter().take(9).enumerate() {
            let plan = record(c, "insurance_plans", integer(enrollment, "plan_id")?)?;
            if plan["is_medical"] != true {
                continue;
            }
            let binding = current(&events, "plan", integer(&plan, "id")?);
            let version = binding
                .and_then(|a| a["version_id"].as_i64())
                .map(|id| record(c, "fee_schedule_versions", id))
                .transpose()?;
            if version.as_ref().is_some_and(|v| v["purpose"] != "billed") {
                return Err(bad("Medical pricing requires a billed schedule"));
            }
            medical_context = json!({"ordinal":index+1,"enrollment":enrollment,"plan":plan,"assignment":binding,"version":version});
            medical_selection = if let Some(version) = version {
                json!({"assignment":{"scope":"plan","target_id":plan["id"],"assignment":binding},"version":version})
            } else {
                Value::Null
            };
            break;
        }
    }
    let pricing_rule = selection["assignment"]["assignment"]["pricing_rule"]
        .as_str()
        .unwrap_or("ordinary");
    // The primary plan policy is independent of whether its schedule is cleared.
    // Legacy records retain their explicit boolean behavior; inheritance is opt-in.
    let plan_assignment = plan_id.and_then(|id| current(&events, "plan", id));
    let mode = plan_assignment.map(exclusion_mode).unwrap_or("keep");
    let practice_assignment = if mode == "practice_default" {
        current(&events, "practice", 0)
    } else {
        None
    };
    let exclusion_policy = mode == "use_ucr"
        || mode == "practice_default" && practice_assignment.map(exclusion_mode) == Some("use_ucr");
    let exclusion_context = json!({"mode":mode,"enabled":exclusion_policy,"plan_assignment_id":plan_assignment.map(|a|&a["id"]),"practice_assignment":practice_assignment});
    let benefit_versions = if exclusion_policy {
        list(c, "insurance_benefit_versions")?
    } else {
        vec![]
    };
    let exclusion_versions = if exclusion_policy {
        list(c, "insurance_exclusion_versions")?
    } else {
        vec![]
    };
    let primary_plan = if exclusion_policy {
        plan_id
            .map(|id| record(c, "insurance_plans", id))
            .transpose()?
    } else {
        None
    };
    let ucr_assignment = if pricing_rule != "ordinary" || exclusion_policy {
        current(&events, "provider", q.provider_id)
    } else {
        None
    };
    let ucr_version = ucr_assignment
        .and_then(|a| a["version_id"].as_i64())
        .map(|id| record(c, "fee_schedule_versions", id))
        .transpose()?;
    if ucr_version
        .as_ref()
        .is_some_and(|v| v["purpose"] != "billed")
    {
        return Err(bad("UCR requires a billed provider schedule"));
    }
    let ledger = list(c, "ledger")?;
    let claims = list(c, "claims")?;
    let mut lines = vec![];
    for id in &q.procedure_ids {
        let p = if *id == 0
            && let Some(draft) = draft
        {
            draft.clone()
        } else {
            record(c, "procedures", *id)?
        };
        if p["patient_id"] != q.patient_id {
            return Err(bad("Procedure belongs to another patient"));
        }
        let blocked = if !matches!(p["status"].as_str(), Some("planned" | "accepted")) {
            Some("Only planned or accepted treatment can be refreshed")
        } else if ledger.iter().any(|l| l["procedure_id"] == *id) {
            Some("Procedure already has a ledger posting")
        } else if claims.iter().any(|claim| {
            claim["status"] != "void"
                && claim["lines"]
                    .as_array()
                    .is_some_and(|ls| ls.iter().any(|l| l["procedure_id"] == *id))
        }) {
            Some("Procedure belongs to a non-void claim")
        } else {
            None
        };
        let medical_code = p["medical_code"].as_str().unwrap_or("");
        let using_medical = q.use_medical_fees && !medical_code.is_empty();
        let initial_selection = if using_medical {
            &medical_selection
        } else {
            &selection
        };
        let initial_code = if using_medical {
            medical_code
        } else {
            text(&p, "code")?
        };
        let mut source = if initial_selection.is_null() {
            json!({"missing":true,"fee_cents":null,"tier":null,"entry":null})
        } else {
            entry(
                &initial_selection["version"],
                initial_code,
                &q.fee_date,
                q.provider_id,
                q.clinic_id,
            )?
        };
        let initial = source.clone();
        if pricing_rule != "ordinary" || exclusion_policy {
            let decision = if exclusion_policy {
                let enrollment = coverages
                    .first()
                    .ok_or_else(|| bad("Missing primary coverage"))?;
                let plan = primary_plan
                    .as_ref()
                    .ok_or_else(|| bad("Missing primary plan"))?;
                let exclusion =
                    insurance_exclusions::select(&exclusion_versions, enrollment, plan, &p, day)?;
                let coinsurance = insurance_benefits::select(
                    &benefit_versions,
                    enrollment,
                    plan,
                    text(&p, "code")?,
                    day,
                )?;
                json!({"exclusion":exclusion,"coinsurance":coinsurance})
            } else {
                Value::Null
            };
            let exclusion_trigger = decision["exclusion"]["excluded"] == true
                || decision["coinsurance"]["percent"].as_i64() == Some(0);
            let ordinary = source.clone();
            let ucr = match &ucr_version {
                Some(v) => entry(
                    v,
                    text(&p, "code")?,
                    &q.fee_date,
                    q.provider_id,
                    q.clinic_id,
                )?,
                None => json!({"missing":true,"fee_cents":null,"tier":null,"entry":null}),
            };
            // Missing stays explicit: an always-UCR policy cannot silently use the plan price.
            let use_ucr = exclusion_trigger
                || pricing_rule == "ppo_always_ucr"
                || pricing_rule == "ppo_higher_ucr"
                    && ucr["fee_cents"]
                        .as_i64()
                        .is_some_and(|u| ordinary["fee_cents"].as_i64().is_none_or(|o| u > o));
            if use_ucr {
                source = ucr.clone();
            }
            source["pricing"] = json!({"rule":pricing_rule,"exclusion_policy":exclusion_policy,"exclusion_context":exclusion_context,"exclusion_decision":decision,"trigger":if exclusion_trigger {"exclusion_or_zero_percent"} else {"pricing_rule"},"selected":if use_ucr {"provider_ucr"} else {"ordinary"},"ordinary":ordinary,"ucr":ucr,"ucr_assignment":ucr_assignment,"ucr_version":ucr_version});
        }
        source["exclusion_context"] = exclusion_context.clone();
        source["initial_pricing"] = json!({"kind":if using_medical {"medical"}else{"dental"},"code":initial_code,"selection":initial_selection,"candidate":initial,"medical_context":if using_medical {medical_context.clone()}else{Value::Null}});
        let changed = source["fee_cents"]
            .as_i64()
            .is_some_and(|n| Some(n) != p["fee_cents"].as_i64());
        lines.push(json!({"procedure":financial(&p),"source":source,"eligible":blocked.is_none()&&!source["missing"].as_bool().unwrap_or(true)&&changed,"blocked_reason":blocked,"changed":changed}));
    }
    Ok(
        json!({"inputs":q,"provider":provider,"clinic":clinic,"primary_coverage":coverages.first(),"assignments":assignments,"selection":selection,"lines":lines,"notice":"Billed-fee preview only. Pricing provider and clinic are explicit inputs; clinical provider assignments do not change. Insurance estimates and contractual adjustments are not recalculated here. Completed, posted and claimed treatment cannot be changed."}),
    )
}
fn compact_source(fresh: &Value, line: &Value, q: &Inputs) -> Value {
    let mut source = json!({"dental_selection_version_id":fresh["selection"]["version"]["id"],"dental_selection_assignment_id":fresh["selection"]["assignment"]["assignment"]["id"],"dental_selection_scope":fresh["selection"]["assignment"]["scope"],"initial_kind":line["source"]["initial_pricing"]["kind"],"initial_code":line["source"]["initial_pricing"]["code"],"provider_id":q.provider_id,"clinic_id":q.clinic_id,"fee_date":q.fee_date,"selection":{"entry":line["source"]["entry"],"tier":line["source"]["tier"],"fee_cents":line["source"]["fee_cents"]}});
    let ucr_selected = line["source"]["pricing"]["selected"] == "provider_ucr";
    source["effective_version_id"] = if ucr_selected {
        line["source"]["pricing"]["ucr_version"]["id"].clone()
    } else {
        line["source"]["initial_pricing"]["selection"]["version"]["id"].clone()
    };
    source["effective_assignment_id"] = if ucr_selected {
        line["source"]["pricing"]["ucr_assignment"]["id"].clone()
    } else {
        line["source"]["initial_pricing"]["selection"]["assignment"]["assignment"]["id"].clone()
    };
    source["effective_scope"] = if ucr_selected {
        json!("provider")
    } else {
        line["source"]["initial_pricing"]["selection"]["assignment"]["scope"].clone()
    };
    source
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftContext {
    provider_id: i64,
    clinic_id: Option<i64>,
    fee_date: String,
    #[serde(default)]
    use_medical_fees: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DraftPreview {
    procedure: Value,
    context: DraftContext,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InitialPricing {
    context: DraftContext,
    expected_token: String,
    request_id: String,
}
fn draft_quote(
    c: &Connection,
    mut procedure: Value,
    context: &DraftContext,
) -> ApiResult<(Value, Value, String)> {
    use sha2::{Digest, Sha256};
    if !procedure.is_object() {
        return Err(bad("Procedure draft must be an object"));
    }
    authorize_fields("procedures", &procedure)?;
    if procedure.get("pricing").is_some() {
        return Err(bad("Draft must not include a pricing request"));
    }
    normalize(&mut procedure);
    defaults("procedures", &mut procedure);
    procedure["fee_cents"] = json!(0);
    procedure_catalog::prepare(c, &mut procedure)?;
    if procedure["status"] != "planned" {
        return Err(bad("Priced creation requires planned treatment"));
    }
    super::validate(c, "procedures", &procedure, 0)?;
    procedure["id"] = json!(0);
    let inputs = Inputs {
        patient_id: integer(&procedure, "patient_id")?,
        procedure_ids: vec![0],
        provider_id: context.provider_id,
        clinic_id: context.clinic_id,
        fee_date: context.fee_date.clone(),
        use_medical_fees: context.use_medical_fees,
    };
    let calculation = quote_with_draft(c, &inputs, Some(&procedure))?;
    let token = format!(
        "{:x}",
        Sha256::digest(
            json!({"draft":procedure,"calculation":calculation})
                .to_string()
                .as_bytes()
        )
    );
    Ok((procedure, calculation, token))
}
#[derive(Deserialize)]
pub(super) struct DraftCatalogQuery {
    patient_id: Option<i64>,
}
pub(super) async fn draft_catalog(
    State(db): State<Db>,
    axum::extract::Query(q): axum::extract::Query<DraftCatalogQuery>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let minimal = |kind: &str| -> ApiResult<Vec<Value>> {
        Ok(list(&c, kind)?
            .iter()
            .map(|v| json!({"id":v["id"],"name":v["name"]}))
            .collect())
    };
    let patient = q
        .patient_id
        .map(|id| record(&c, "patients", id))
        .transpose()?;
    Ok(Json(
        json!({"clinics":minimal("clinics")?,"defaults":pricing_preferences::context(&c,patient.as_ref())?}),
    ))
}
pub(super) async fn preview_draft(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<DraftPreview>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    let (_, quote, token) = draft_quote(&c, q.procedure, &q.context)?;
    let source = &quote["lines"][0]["source"];
    // Clinical users receive the selected fee, never schedules or benefit rules.
    Ok(Json(
        json!({"fee_cents":source["fee_cents"],"missing":source["missing"],"expected_token":token,"context":q.context}),
    ))
}
fn request_hash(value: &Value) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(value.to_string().as_bytes()))
}
pub(super) fn replay_initial(c: &Connection, procedure: &Value) -> ApiResult<Option<Value>> {
    let Some(id) = procedure["pricing"]["request_id"].as_str() else {
        return Ok(None);
    };
    if let Some(event) = list(c, "initial_fee_prices")?
        .into_iter()
        .find(|e| e["request_id"] == id)
    {
        if event["request_hash"] != request_hash(procedure) {
            return Err(conflict(
                "Pricing request ID was already used with different content",
            ));
        }
        return Ok(Some(record(
            c,
            "procedures",
            integer(&event, "procedure_id")?,
        )?));
    }
    Ok(None)
}
pub(super) fn prepare_initial(c: &Connection, procedure: &mut Value) -> ApiResult<Option<Value>> {
    let fingerprint = request_hash(procedure);
    let Some(raw) = procedure.as_object_mut().and_then(|v| v.remove("pricing")) else {
        return Ok(None);
    };
    let pricing: InitialPricing =
        serde_json::from_value(raw).map_err(|_| bad("Invalid initial pricing request"))?;
    if pricing.request_id.len() < 16
        || pricing.request_id.len() > 100
        || !pricing
            .request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(bad(
            "Pricing request ID must be 16–100 letters, digits or hyphens",
        ));
    }
    let (mut prepared, quote, token) = draft_quote(c, procedure.clone(), &pricing.context)?;
    if pricing.expected_token != token {
        return Err(conflict(
            "Draft or pricing context changed; review the fee again",
        ));
    }
    let line = &quote["lines"][0];
    if line["source"]["missing"] != false {
        return Err(conflict(
            "No matching fee; select another context or enter a manual fee",
        ));
    }
    let inputs: Inputs = serde_json::from_value(quote["inputs"].clone())
        .map_err(|_| bad("Invalid pricing inputs"))?;
    prepared.as_object_mut().unwrap().remove("id");
    prepared["fee_cents"] = line["source"]["fee_cents"].clone();
    prepared["billed_fee_source"] = compact_source(&quote, line, &inputs);
    *procedure = prepared;
    Ok(Some(
        json!({"preview":quote,"request_id":pricing.request_id,"request_hash":fingerprint}),
    ))
}
pub(super) fn record_initial(c: &Connection, procedure: &Value, preview: Value) -> ApiResult<()> {
    let event = insert(
        c,
        "initial_fee_prices",
        json!({"patient_id":procedure["patient_id"],"procedure_id":procedure["id"],"preview":preview["preview"],"request_id":preview["request_id"],"request_hash":preview["request_hash"],"after":financial(procedure),"actor":auth::current_actor().map(|a|json!({"id":a.id,"name":a.name,"role":a.role}))}),
    )?;
    audit(
        c,
        "initial_fee_selected",
        "initial_fee_prices",
        integer(&event, "id")?,
    )
}
pub(super) async fn preview(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Inputs>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let c = lock(&db)?;
    Ok(Json(quote(&c, &q)?))
}
pub(super) async fn apply(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Apply>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    note(&q.reason)?;
    if !(16..=128).contains(&q.request_id.len())
        || !q
            .request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
    {
        return Err(bad(
            "Request ID must be 16–128 ASCII letters, digits, hyphens or underscores",
        ));
    }
    let selected: HashSet<_> = q.selected_ids.iter().copied().collect();
    if selected.is_empty() || selected.len() != q.selected_ids.len() {
        return Err(bad("Select distinct fee changes to apply"));
    }
    let inputs = serde_json::to_value(&q.inputs).map_err(|_| bad("Invalid preview inputs"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    for old in list(&tx, "billed_fee_refreshes")? {
        if old["request_id"] == q.request_id {
            if old["inputs"] == inputs
                && old["selected_ids"] == json!(q.selected_ids)
                && old["reason"] == q.reason.trim()
            {
                return Ok(Json(old));
            }
            return Err(conflict(
                "Request ID already belongs to a different fee refresh",
            ));
        }
    }
    let fresh = quote(&tx, &q.inputs)?;
    if fresh != q.expected {
        return Err(conflict(
            "Procedures or pricing context changed; regenerate the preview",
        ));
    }
    let mut changes = vec![];
    for id in &q.selected_ids {
        let line = fresh["lines"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["procedure"]["id"] == *id)
            .ok_or_else(|| bad("Selected procedure is not in this preview"))?;
        if line["eligible"] != true {
            return Err(conflict("Selected procedure has no eligible fee change"));
        }
        let mut p = record(&tx, "procedures", *id)?;
        let before = financial(&p);
        p["fee_cents"] = line["source"]["fee_cents"].clone();
        p["billed_fee_source"] = compact_source(&fresh, line, &q.inputs);
        p["updated_at"] = json!(Utc::now().to_rfc3339());
        save(&tx, "procedures", *id, &p)?;
        changes.push(json!({"before":before,"after":financial(&p)}));
    }
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let event = insert(
        &tx,
        "billed_fee_refreshes",
        json!({"patient_id":q.inputs.patient_id,"inputs":inputs,"preview":fresh,"selected_ids":q.selected_ids,"changes":changes,"reason":q.reason.trim(),"request_id":q.request_id,"actor":actor}),
    )?;
    audit(
        &tx,
        "billed_fees_refreshed",
        "billed_fee_refreshes",
        integer(&event, "id")?,
    )?;
    tx.commit()?;
    Ok(Json(event))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> (Db, Inputs) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Billed fixture"})));
        let provider = ok(insert(
            &c,
            "providers",
            json!({"name":"Pricing provider","abbreviation":"PR"}),
        ));
        let procedure = ok(insert(
            &c,
            "procedures",
            json!({"patient_id":p["id"],"code":"FIX","description":"Fixture","status":"planned","fee_cents":10000}),
        ));
        let q = Inputs {
            patient_id: p["id"].as_i64().unwrap(),
            procedure_ids: vec![procedure["id"].as_i64().unwrap()],
            provider_id: provider["id"].as_i64().unwrap(),
            clinic_id: None,
            fee_date: "2026-06-01".into(),
            use_medical_fees: false,
        };
        (Arc::new(Mutex::new(c)), q)
    }
    async fn publish(db: &Db, cents: i64) -> Value {
        ok(fee_schedules::save_schedule(State(db.clone()),HeaderMap::new(),Json(serde_json::from_value(json!({"purpose":"billed","name":"Billed fixture","reason":"Test published fees","fees":[{"code":"FIX","cents":cents,"effective_from":"2026-01-01","effective_through":""}]})).unwrap())).await).0
    }
    async fn bind(db: &Db, scope: &str, target_id: i64, version: &Value) -> Value {
        ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: scope.into(),
                target_id,
                expected_assignment_id: None,
                version_id: version["id"].as_i64(),
                pricing_rule: ordinary_rule(),
                use_ucr_for_exclusions: false,
                exclusion_policy: None,
                reason: "Test assignment".into(),
            }),
        )
        .await)
        .0
    }
    fn request(q: &Inputs, expected: Value) -> Apply {
        Apply {
            inputs: q.clone(),
            expected,
            selected_ids: q.procedure_ids.clone(),
            reason: "Update planned fees".into(),
            request_id: "billed-test-request-0001".into(),
        }
    }
    #[test]
    fn entry_tiers_dates_zero_and_missing_are_distinct() {
        let fee = |p: Option<i64>, c: Option<i64>, n: i64| json!({"code":"FIX","cents":n,"provider_id":p,"clinic_id":c,"effective_from":"2026-01-01","effective_through":"2026-12-31"});
        let mut v = json!({"fees":[fee(None,None,100),fee(None,Some(2),200),fee(Some(1),None,300),fee(Some(1),Some(2),0)]});
        assert_eq!(
            ok(entry(&v, " fix ", "2026-01-01", 1, Some(2)))["fee_cents"],
            0
        );
        assert_eq!(
            ok(entry(&v, "FIX", "2026-12-31", 1, Some(3)))["tier"],
            "provider"
        );
        assert_eq!(
            ok(entry(&v, "FIX", "2026-06-01", 3, Some(2)))["tier"],
            "clinic"
        );
        assert_eq!(
            ok(entry(&v, "FIX", "2026-06-01", 3, None))["tier"],
            "default"
        );
        assert_eq!(
            ok(entry(&v, "FIX", "2027-01-01", 1, Some(2)))["missing"],
            true
        );
        assert_eq!(
            ok(entry(&v, "MISSING", "2026-06-01", 1, Some(2)))["fee_cents"],
            Value::Null
        );
        v["is_global"] = json!(true);
        assert_eq!(
            ok(entry(&v, "FIX", "2026-06-01", 1, Some(2)))["fee_cents"],
            100
        );
    }
    #[tokio::test]
    async fn apply_records_provenance_and_replay_does_not_revert_later_edit() {
        let (db, q) = fixture();
        let version = publish(&db, 8000).await;
        let assignment = bind(&db, "practice", 0, &version).await;
        let before = ok(preview(State(db.clone()), HeaderMap::new(), Json(q.clone())).await).0;
        let result = ok(apply(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(&q, before.clone())),
        )
        .await)
        .0;
        assert_eq!(result["changes"][0]["before"]["fee_cents"], 10000);
        assert_eq!(result["changes"][0]["after"]["fee_cents"], 8000);
        assert!(
            result["changes"][0]["after"]["billed_fee_source"]["selection"]
                .get("pricing")
                .is_none()
        );
        assert_eq!(result["preview"], before);
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["dental_selection_assignment_id"],
            assignment["id"]
        );
        {
            let c = ok(lock(&db));
            assert!(ok(list(&c, "ledger")).is_empty());
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["fee_cents"] = json!(9000);
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
        }
        assert_eq!(
            ok(apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await)
            .0,
            result
        );
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "procedures", q.procedure_ids[0]))["fee_cents"],
            9000
        );
        assert_eq!(ok(list(&c, "billed_fee_refreshes")).len(), 1);
    }
    #[tokio::test]
    async fn stale_preview_and_failed_audit_preserve_procedures() {
        let (db, q) = fixture();
        let v = publish(&db, 0).await;
        bind(&db, "practice", 0, &v).await;
        let before = ok(preview(State(db.clone()), HeaderMap::new(), Json(q.clone())).await).0;
        bind(&db, "patient", q.patient_id, &v).await;
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await
            .is_err()
        );
        let fresh = ok(preview(State(db.clone()), HeaderMap::new(), Json(q.clone())).await).0;
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_refresh BEFORE INSERT ON audit WHEN NEW.action='billed_fees_refreshed' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, fresh))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "procedures", q.procedure_ids[0]))["fee_cents"],
            10000
        );
        assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
    }
    #[tokio::test]
    async fn completed_treatment_is_ineligible_and_cannot_be_applied() {
        let (db, q) = fixture();
        let v = publish(&db, 8000).await;
        bind(&db, "practice", 0, &v).await;
        {
            let c = ok(lock(&db));
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["status"] = json!("completed");
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
        }
        let preview = ok(preview(State(db.clone()), HeaderMap::new(), Json(q.clone())).await).0;
        assert_eq!(preview["lines"][0]["eligible"], false);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, preview))
            )
            .await
            .is_err()
        );
    }
    #[tokio::test]
    async fn schedule_priority_and_missing_entry_do_not_cross_schedule_boundaries() {
        let (db, q) = fixture();
        let v = publish(&db, 8000).await;
        for (scope, id) in [
            ("practice", 0),
            ("provider", q.provider_id),
            ("patient", q.patient_id),
        ] {
            bind(&db, scope, id, &v).await;
            let c = ok(lock(&db));
            assert_eq!(ok(quote(&c, &q))["selection"]["assignment"]["scope"], scope);
        }
        let plan = {
            let c = ok(lock(&db));
            let p = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"Fixture","plan_name":"Primary","coverage_percent":80,"annual_max_cents":100000,"deductible_cents":0}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":p["id"],"subscriber_name":"Fixture","subscriber_id":"FIX","effective_date":"2020-01-01"}),
            ));
            p
        };
        let missing=ok(fee_schedules::save_schedule(State(db.clone()),HeaderMap::new(),Json(serde_json::from_value(json!({"purpose":"billed","name":"Different codes","reason":"Test","fees":[{"code":"OTHER","cents":0,"effective_from":"2026-01-01","effective_through":""}]})).unwrap())).await).0;
        bind(&db, "plan", plan["id"].as_i64().unwrap(), &missing).await;
        let c = ok(lock(&db));
        let result = ok(quote(&c, &q));
        assert_eq!(result["selection"]["assignment"]["scope"], "plan");
        assert_eq!(result["lines"][0]["source"]["missing"], true);
        assert_eq!(result["lines"][0]["eligible"], false);
    }
    #[tokio::test]
    async fn invalid_later_selection_rolls_back_earlier_procedure_save() {
        let (db, mut q) = fixture();
        let v = publish(&db, 8000).await;
        bind(&db, "practice", 0, &v).await;
        let original = {
            let c = ok(lock(&db));
            let original = ok(record(&c, "procedures", q.procedure_ids[0]));
            let p = ok(insert(
                &c,
                "procedures",
                json!({"patient_id":q.patient_id,"code":"MISSING","description":"No fee entry","status":"planned","fee_cents":10000}),
            ));
            q.procedure_ids.push(p["id"].as_i64().unwrap());
            original
        };
        let expected = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, expected))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "procedures", q.procedure_ids[0])), original);
        assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
    }
    #[tokio::test]
    async fn generic_writes_cannot_forge_history_or_pricing_provenance() {
        let (db, q) = fixture();
        for kind in ["billed_fee_assignments", "billed_fee_refreshes"] {
            assert!(
                create(
                    State(db.clone()),
                    Path(kind.into()),
                    HeaderMap::new(),
                    Json(json!({"patient_id":q.patient_id}))
                )
                .await
                .is_err()
            );
            assert!(
                update(
                    State(db.clone()),
                    Path((kind.into(), 1)),
                    HeaderMap::new(),
                    Json(json!({}))
                )
                .await
                .is_err()
            );
        }
        assert!(
            update(
                State(db.clone()),
                Path(("procedures".into(), q.procedure_ids[0])),
                HeaderMap::new(),
                Json(json!({"billed_fee_source":null}))
            )
            .await
            .is_err()
        );
        let v = publish(&db, 8000).await;
        bind(&db, "practice", 0, &v).await;
        let expected = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        let _ = ok(apply(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(&q, expected)),
        )
        .await);
        let _ = ok(update(
            State(db.clone()),
            Path(("procedures".into(), q.procedure_ids[0])),
            HeaderMap::new(),
            Json(json!({"tooth":"5"})),
        )
        .await);
        let c = ok(lock(&db));
        let p = ok(record(&c, "procedures", q.procedure_ids[0]));
        assert_eq!(p["fee_cents"], 8000);
        assert_eq!(p["tooth"], "5");
        assert!(p["billed_fee_source"].is_null());
        assert_eq!(
            ok(list(&c, "billed_fee_refreshes"))[0]["changes"][0]["after"]["fee_cents"],
            8000
        );
    }
    #[tokio::test]
    async fn posted_and_claimed_treatment_cannot_be_repriced_even_when_status_is_planned() {
        for claimed in [false, true] {
            let (db, q) = fixture();
            let v = publish(&db, 8000).await;
            bind(&db, "practice", 0, &v).await;
            let before = {
                let c = ok(lock(&db));
                ok(quote(&c, &q))
            };
            {
                let c = ok(lock(&db));
                if claimed {
                    ok(insert(
                        &c,
                        "claims",
                        json!({"patient_id":q.patient_id,"status":"draft","lines":[{"procedure_id":q.procedure_ids[0],"fee_cents":10000}],"total_cents":10000}),
                    ));
                } else {
                    ok(insert(
                        &c,
                        "ledger",
                        json!({"patient_id":q.patient_id,"procedure_id":q.procedure_ids[0],"kind":"charge","description":"Existing posting","amount_cents":10000}),
                    ));
                }
            }
            assert!(
                apply(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(request(&q, before))
                )
                .await
                .is_err()
            );
            let fresh = {
                let c = ok(lock(&db));
                ok(quote(&c, &q))
            };
            assert_eq!(fresh["lines"][0]["eligible"], false);
            assert!(
                fresh["lines"][0]["blocked_reason"]
                    .as_str()
                    .unwrap()
                    .contains(if claimed { "claim" } else { "ledger" })
            );
            assert!(
                apply(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(request(&q, fresh))
                )
                .await
                .is_err()
            );
            let c = ok(lock(&db));
            assert_eq!(
                ok(record(&c, "procedures", q.procedure_ids[0]))["fee_cents"],
                10000
            );
            assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
        }
    }
    #[tokio::test]
    async fn purpose_scope_and_overlapping_dates_are_enforced_at_publication() {
        let (db, q) = fixture();
        let base = json!({"purpose":"billed","name":"Scope fixture","reason":"Testing boundaries","fees":[{"code":"FIX","cents":8000,"effective_from":"2026-01-01","effective_through":""}]});
        let mut scoped = base.clone();
        scoped["fees"].as_array_mut().unwrap().push(json!({"code":"FIX","cents":7000,"effective_from":"2026-01-01","effective_through":"","provider_id":q.provider_id}));
        let v = ok(fee_schedules::save_schedule(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(scoped.clone()).unwrap()),
        )
        .await)
        .0;
        let mut overlap = scoped.clone();
        let duplicate = overlap["fees"][1].clone();
        overlap["fees"].as_array_mut().unwrap().push(duplicate);
        let mut global = scoped.clone();
        global["is_global"] = json!(true);
        let mut allowed = scoped.clone();
        allowed["purpose"] = json!("allowed");
        let mut changed = base.clone();
        changed["purpose"] = json!("allowed");
        changed["schedule_id"] = v["schedule_id"].clone();
        changed["expected_version_id"] = v["id"].clone();
        for invalid in [overlap, global, allowed, changed] {
            assert!(
                fee_schedules::save_schedule(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(serde_json::from_value(invalid).unwrap())
                )
                .await
                .is_err()
            );
        }
        let mut allowed = base;
        allowed["purpose"] = json!("allowed");
        let allowed = ok(fee_schedules::save_schedule(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(allowed).unwrap()),
        )
        .await)
        .0;
        assert!(
            assign(
                State(db.clone()),
                HeaderMap::new(),
                Json(Assignment {
                    scope: "practice".into(),
                    target_id: 0,
                    expected_assignment_id: None,
                    version_id: allowed["id"].as_i64(),
                    pricing_rule: ordinary_rule(),
                    use_ucr_for_exclusions: false,
                    exclusion_policy: None,
                    reason: "Wrong purpose".into()
                })
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "fee_schedule_versions")).len(), 2);
        assert!(ok(list(&c, "billed_fee_assignments")).is_empty());
    }
    #[tokio::test]
    async fn ppo_rules_distinguish_higher_from_always_ucr_and_keep_zero_explicit() {
        let (db, q) = fixture();
        let plan_version = publish(&db, 8000).await;
        let ucr = publish(&db, 0).await;
        bind(&db, "provider", q.provider_id, &ucr).await;
        let plan = {
            let c = ok(lock(&db));
            let p = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"PPO fixture","plan_name":"PPO"}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":p["id"],"subscriber_name":"Fixture","subscriber_id":"PPO","effective_date":"2020-01-01"}),
            ));
            p
        };
        let mut prior = None;
        for (rule, fee, selected) in [
            ("ppo_higher_ucr", 8000, "ordinary"),
            ("ppo_always_ucr", 0, "provider_ucr"),
        ] {
            let event = ok(assign(
                State(db.clone()),
                HeaderMap::new(),
                Json(Assignment {
                    scope: "plan".into(),
                    target_id: plan["id"].as_i64().unwrap(),
                    expected_assignment_id: prior,
                    version_id: plan_version["id"].as_i64(),
                    pricing_rule: rule.into(),
                    use_ucr_for_exclusions: false,
                    exclusion_policy: None,
                    reason: "PPO policy fixture".into(),
                }),
            )
            .await)
            .0;
            prior = event["id"].as_i64();
            let c = ok(lock(&db));
            let quoted = ok(quote(&c, &q));
            assert_eq!(quoted["lines"][0]["source"]["fee_cents"], fee);
            assert_eq!(
                quoted["lines"][0]["source"]["pricing"]["selected"],
                selected
            );
            assert_eq!(
                quoted["lines"][0]["source"]["pricing"]["ucr_version"]["id"],
                ucr["id"]
            );
        }
        let expected = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        let result = ok(apply(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(&q, expected)),
        )
        .await)
        .0;
        assert_eq!(result["changes"][0]["after"]["fee_cents"], 0);
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["effective_version_id"],
            ucr["id"]
        );
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["effective_scope"],
            "provider"
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn missing_ucr_is_not_zero_and_provider_reassignment_invalidates_preview() {
        let (db, q) = fixture();
        let ordinary = publish(&db, 8000).await;
        let plan = {
            let c = ok(lock(&db));
            let p = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"PPO fixture","plan_name":"PPO"}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":p["id"],"subscriber_name":"Fixture","subscriber_id":"PPO","effective_date":"2020-01-01"}),
            ));
            p
        };
        let _ = ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: "plan".into(),
                target_id: plan["id"].as_i64().unwrap(),
                expected_assignment_id: None,
                version_id: ordinary["id"].as_i64(),
                pricing_rule: "ppo_always_ucr".into(),
                use_ucr_for_exclusions: false,
                exclusion_policy: None,
                reason: "Explicit PPO".into(),
            }),
        )
        .await);
        let missing = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert_eq!(missing["lines"][0]["source"]["missing"], true);
        assert_eq!(missing["lines"][0]["eligible"], false);
        assert_eq!(
            missing["lines"][0]["source"]["pricing"]["ordinary"]["fee_cents"],
            8000
        );
        let ucr = publish(&db, 12000).await;
        let binding = bind(&db, "provider", q.provider_id, &ucr).await;
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, missing))
            )
            .await
            .is_err()
        );
        let before = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert_eq!(before["lines"][0]["source"]["fee_cents"], 12000);
        let next = publish(&db, 12000).await;
        let _ = ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: "provider".into(),
                target_id: q.provider_id,
                expected_assignment_id: binding["id"].as_i64(),
                version_id: next["id"].as_i64(),
                pricing_rule: ordinary_rule(),
                use_ucr_for_exclusions: false,
                exclusion_policy: None,
                reason: "New source same price".into(),
            }),
        )
        .await);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(
            ok(record(&c, "procedures", q.procedure_ids[0]))["fee_cents"],
            10000
        );
        assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
    }
    #[tokio::test]
    async fn initial_pricing_preview_creation_and_replay_are_atomic() {
        let (db, q) = fixture();
        let version = publish(&db, 8000).await;
        bind(&db, "practice", 0, &version).await;
        let draft = json!({"patient_id":q.patient_id,"code":"FIX","description":"New priced draft","tooth":"4"});
        let context = DraftContext {
            provider_id: q.provider_id,
            clinic_id: None,
            fee_date: q.fee_date.clone(),
            use_medical_fees: false,
        };
        let preview = ok(preview_draft(
            State(db.clone()),
            HeaderMap::new(),
            Json(DraftPreview {
                procedure: draft.clone(),
                context: context.clone(),
            }),
        )
        .await)
        .0;
        assert_eq!(preview["fee_cents"], 8000);
        assert_eq!(preview.as_object().unwrap().len(), 4);
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "procedures")).len(), 1);
            assert!(ok(list(&c, "initial_fee_prices")).is_empty());
        }
        let mut body = draft;
        body["pricing"] = json!({"context":context,"expected_token":preview["expected_token"],"request_id":"initial-pricing-request-01"});
        let (_, Json(saved)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(body.clone()),
        )
        .await);
        assert_eq!(saved["fee_cents"], 8000);
        assert_eq!(
            saved["billed_fee_source"]["effective_version_id"],
            version["id"]
        );
        let (_, Json(replay)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(body.clone()),
        )
        .await);
        assert_eq!(saved, replay);
        body["description"] = json!("Different content");
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(body)
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "procedures")).len(), 2);
        assert_eq!(ok(list(&c, "initial_fee_prices")).len(), 1);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn initial_pricing_rejects_changed_draft_context_missing_fee_and_audit_failure() {
        let (db, q) = fixture();
        let version = publish(&db, 0).await;
        bind(&db, "practice", 0, &version).await;
        let draft = json!({"patient_id":q.patient_id,"code":"FIX","description":"Zero fee fixture","tooth":"4"});
        let context = DraftContext {
            provider_id: q.provider_id,
            clinic_id: None,
            fee_date: q.fee_date.clone(),
            use_medical_fees: false,
        };
        let (_, _, token) = {
            let c = ok(lock(&db));
            ok(draft_quote(&c, draft.clone(), &context))
        };
        let mut body = draft.clone();
        body["pricing"] = json!({"context":context,"expected_token":token,"request_id":"initial-zero-request-01"});
        let mut changed = body.clone();
        changed["tooth"] = json!("5");
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(changed)
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_initial BEFORE INSERT ON audit WHEN NEW.action='initial_fee_selected' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(body.clone())
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "procedures")).len(), 1);
            assert!(ok(list(&c, "initial_fee_prices")).is_empty());
            c.execute_batch("DROP TRIGGER fail_initial").unwrap();
        }
        let (_, Json(saved)) = ok(create(
            State(db.clone()),
            Path("procedures".into()),
            HeaderMap::new(),
            Json(body.clone()),
        )
        .await);
        assert_eq!(saved["fee_cents"], 0);
        let next = publish(&db, 9000).await;
        let binding = {
            let c = ok(lock(&db));
            current(&ok(list(&c, "billed_fee_assignments")), "practice", 0)
                .unwrap()
                .clone()
        };
        let _ = ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: "practice".into(),
                target_id: 0,
                expected_assignment_id: binding["id"].as_i64(),
                version_id: next["id"].as_i64(),
                pricing_rule: ordinary_rule(),
                use_ucr_for_exclusions: false,
                exclusion_policy: None,
                reason: "New fee".into(),
            }),
        )
        .await);
        body["pricing"]["request_id"] = json!("initial-zero-request-02");
        assert!(
            create(
                State(db.clone()),
                Path("procedures".into()),
                HeaderMap::new(),
                Json(body)
            )
            .await
            .is_err()
        );
        let mut missing = draft;
        missing["code"] = json!("MISSING");
        let response = ok(preview_draft(
            State(db.clone()),
            HeaderMap::new(),
            Json(DraftPreview {
                procedure: missing,
                context,
            }),
        )
        .await)
        .0;
        assert_eq!(response["missing"], true);
        assert!(response["fee_cents"].is_null());
    }

    #[tokio::test]
    async fn classification_is_audited_stale_safe_and_rolls_back_with_audit_failure() {
        let (db, _) = fixture();
        let plan = {
            let c = ok(lock(&db));
            ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"Classification","plan_name":"Fixture"}),
            ))
        };
        assert!(
            update(
                State(db.clone()),
                Path(("insurance_plans".into(), plan["id"].as_i64().unwrap())),
                HeaderMap::new(),
                Json(json!({"is_medical":true}))
            )
            .await
            .is_err()
        );
        let request = || PlanClassification {
            plan_id: plan["id"].as_i64().unwrap(),
            expected: plan.clone(),
            is_medical: true,
            reason: "Correct medical identity".into(),
        };
        {
            let c = ok(lock(&db));
            c.execute_batch("CREATE TRIGGER fail_classification BEFORE INSERT ON audit WHEN NEW.action='plan_classified' BEGIN SELECT RAISE(ABORT,'rollback'); END;").unwrap();
        }
        assert!(
            classify_plan(State(db.clone()), HeaderMap::new(), Json(request()))
                .await
                .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(
                ok(record(&c, "insurance_plans", plan["id"].as_i64().unwrap())),
                plan
            );
            assert!(ok(list(&c, "insurance_plan_classifications")).is_empty());
            c.execute_batch("DROP TRIGGER fail_classification").unwrap();
        }
        let saved = ok(classify_plan(State(db.clone()), HeaderMap::new(), Json(request())).await).0;
        assert_eq!(saved["before"], plan);
        assert_eq!(saved["after"]["is_medical"], true);
        assert!(
            classify_plan(State(db.clone()), HeaderMap::new(), Json(request()))
                .await
                .is_err()
        );
        assert!(
            create(
                State(db.clone()),
                Path("insurance_plan_classifications".into()),
                HeaderMap::new(),
                Json(saved.clone())
            )
            .await
            .is_err()
        );
        assert!(
            update(
                State(db.clone()),
                Path((
                    "insurance_plan_classifications".into(),
                    saved["id"].as_i64().unwrap()
                )),
                HeaderMap::new(),
                Json(json!({"reason":"forged"}))
            )
            .await
            .is_err()
        );
    }

    async fn medical_fixture() -> (Db, Inputs, Value, Value, Value) {
        let (db, mut q) = fixture();
        q.use_medical_fees = true;
        let (dental, medical) = {
            let c = ok(lock(&db));
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["medical_code"] = json!("MED1");
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
            let mut plans = vec![];
            for (priority, is_medical) in [(1, false), (2, true)] {
                let plan = ok(insert(
                    &c,
                    "insurance_plans",
                    json!({"carrier":"Medical fixture","plan_name":format!("Plan {priority}"),"is_medical":is_medical,"coverage_percent":80}),
                ));
                ok(insert(
                    &c,
                    "enrollments",
                    json!({"patient_id":q.patient_id,"plan_id":plan["id"],"priority":priority,"subscriber_name":"Fixture","subscriber_id":format!("SUB{priority}"),"effective_date":"2020-01-01"}),
                ));
                plans.push(plan);
            }
            (plans.remove(0), plans.remove(0))
        };
        let ordinary = publish(&db, 8000).await;
        bind(&db, "plan", dental["id"].as_i64().unwrap(), &ordinary).await;
        let med = ok(fee_schedules::save_schedule(State(db.clone()),HeaderMap::new(),Json(serde_json::from_value(json!({"purpose":"billed","name":"Medical fees","reason":"Test fees","fees":[{"code":"MED1","cents":5000,"effective_from":"2020-01-01","effective_through":""}]})).unwrap())).await).0;
        bind(&db, "plan", medical["id"].as_i64().unwrap(), &med).await;
        (db, q, dental, medical, med)
    }
    #[tokio::test]
    async fn medical_initial_price_is_applied_with_effective_source_and_stale_mapping_guard() {
        let (db, q, _, medical, version) = medical_fixture().await;
        let before = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        let source = &before["lines"][0]["source"];
        assert_eq!(source["fee_cents"], 5000);
        assert_eq!(
            source["initial_pricing"]["medical_context"]["plan"]["id"],
            medical["id"]
        );
        assert_eq!(source["initial_pricing"]["medical_context"]["ordinal"], 2);
        let result = ok(apply(
            State(db.clone()),
            HeaderMap::new(),
            Json(request(&q, before)),
        )
        .await)
        .0;
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["effective_version_id"],
            version["id"]
        );
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["initial_kind"],
            "medical"
        );
        assert_eq!(
            result["changes"][0]["after"]["billed_fee_source"]["initial_code"],
            "MED1"
        );
        assert!(
            result["changes"][0]["after"]["billed_fee_source"]
                .get("version_id")
                .is_none()
        );
        assert_eq!(result["changes"][0]["after"]["fee_cents"], 5000);
        let _ = ok(update(
            State(db.clone()),
            Path(("procedures".into(), q.procedure_ids[0])),
            HeaderMap::new(),
            Json(json!({"medical_code":"OTHER"})),
        )
        .await);
        let c = ok(lock(&db));
        assert!(ok(record(&c, "procedures", q.procedure_ids[0]))["billed_fee_source"].is_null());
        let missing = ok(quote(&c, &q));
        assert_eq!(missing["lines"][0]["eligible"], false);
        assert_eq!(missing["lines"][0]["source"]["missing"], true);
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn medical_selection_respects_active_coverage_bound_and_validated_fields() {
        let (db, q, _, medical, _) = medical_fixture().await;
        assert!(
            update(
                State(db.clone()),
                Path(("insurance_plans".into(), medical["id"].as_i64().unwrap())),
                HeaderMap::new(),
                Json(json!({"is_medical":"true"}))
            )
            .await
            .is_err()
        );
        for code in [json!(null), json!("INVALID CODE"), json!("X".repeat(31))] {
            assert!(
                update(
                    State(db.clone()),
                    Path(("procedures".into(), q.procedure_ids[0])),
                    HeaderMap::new(),
                    Json(json!({"medical_code":code}))
                )
                .await
                .is_err()
            );
        }
        let c = ok(lock(&db));
        let mut enrollment = ok(list(&c, "enrollments"))
            .into_iter()
            .find(|e| e["plan_id"] == medical["id"])
            .unwrap();
        enrollment["priority"] = json!(100);
        ok(save(
            &c,
            "enrollments",
            integer(&enrollment, "id").unwrap_or(0),
            &enrollment,
        ));
        for priority in 3..=9 {
            let plan = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"Ordinal","plan_name":format!("{priority}")}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":plan["id"],"priority":priority,"subscriber_name":"Fixture","subscriber_id":format!("{priority}"),"effective_date":"2020-01-01"}),
            ));
        }
        assert_eq!(
            ok(quote(&c, &q))["lines"][0]["source"]["initial_pricing"]["medical_context"]["ordinal"],
            9
        );
        let plan = ok(insert(
            &c,
            "insurance_plans",
            json!({"carrier":"Ordinal","plan_name":"Tenth"}),
        ));
        let mut extra = ok(insert(
            &c,
            "enrollments",
            json!({"patient_id":q.patient_id,"plan_id":plan["id"],"priority":10,"subscriber_name":"Fixture","subscriber_id":"10","effective_date":"2020-01-01"}),
        ));
        assert!(
            ok(quote(&c, &q))["lines"][0]["source"]["initial_pricing"]["medical_context"].is_null()
        );
        extra["end_date"] = json!("2025-12-31");
        ok(save(
            &c,
            "enrollments",
            integer(&extra, "id").unwrap_or(0),
            &extra,
        ));
        assert_eq!(ok(quote(&c, &q))["lines"][0]["source"]["fee_cents"], 5000);
        enrollment["end_date"] = json!("2025-12-31");
        ok(save(
            &c,
            "enrollments",
            integer(&enrollment, "id").unwrap_or(0),
            &enrollment,
        ));
        assert!(
            ok(quote(&c, &q))["lines"][0]["source"]["initial_pricing"]["medical_context"].is_null()
        );
    }

    #[tokio::test]
    async fn medical_context_changes_conflict_and_dental_ppo_can_replace_medical_price() {
        let (db, mut q, dental, medical, _) = medical_fixture().await;
        let before = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        let expected = {
            let c = ok(lock(&db));
            ok(record(
                &c,
                "insurance_plans",
                medical["id"].as_i64().unwrap(),
            ))
        };
        let _ = ok(classify_plan(
            State(db.clone()),
            HeaderMap::new(),
            Json(PlanClassification {
                plan_id: medical["id"].as_i64().unwrap(),
                expected,
                is_medical: false,
                reason: "Test classification correction".into(),
            }),
        )
        .await);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            let fallback = ok(quote(&c, &q));
            assert_eq!(fallback["lines"][0]["source"]["missing"], true);
        }
        let expected = {
            let c = ok(lock(&db));
            ok(record(
                &c,
                "insurance_plans",
                medical["id"].as_i64().unwrap(),
            ))
        };
        let _ = ok(classify_plan(
            State(db.clone()),
            HeaderMap::new(),
            Json(PlanClassification {
                plan_id: medical["id"].as_i64().unwrap(),
                expected,
                is_medical: true,
                reason: "Test classification correction".into(),
            }),
        )
        .await);
        let ucr = publish(&db, 6000).await;
        bind(&db, "provider", q.provider_id, &ucr).await;
        let prior = {
            let c = ok(lock(&db));
            current(
                &ok(list(&c, "billed_fee_assignments")),
                "plan",
                dental["id"].as_i64().unwrap(),
            )
            .unwrap()
            .clone()
        };
        let _ = ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: "plan".into(),
                target_id: dental["id"].as_i64().unwrap(),
                expected_assignment_id: prior["id"].as_i64(),
                version_id: prior["version_id"].as_i64(),
                pricing_rule: "ppo_higher_ucr".into(),
                use_ucr_for_exclusions: false,
                exclusion_policy: None,
                reason: "PPO after medical".into(),
            }),
        )
        .await);
        let c = ok(lock(&db));
        let price = ok(quote(&c, &q));
        assert_eq!(price["lines"][0]["source"]["fee_cents"], 6000);
        assert_eq!(
            price["lines"][0]["source"]["initial_pricing"]["candidate"]["fee_cents"],
            5000
        );
        assert_eq!(
            price["lines"][0]["source"]["pricing"]["ucr"]["entry"]["code"],
            "FIX"
        );
        q.use_medical_fees = false;
        assert_eq!(ok(quote(&c, &q))["lines"][0]["source"]["fee_cents"], 8000);
    }

    #[tokio::test]
    async fn exclusion_policy_rejects_invalid_scopes_conflicts_and_stale_updates() {
        let (db, q) = fixture();
        for (scope, target_id, mode, legacy) in [
            ("practice", 0, "practice_default", false),
            ("provider", q.provider_id, "use_ucr", false),
            ("patient", q.patient_id, "practice_default", false),
            ("practice", 0, "unknown", false),
            ("practice", 0, "keep", true),
        ] {
            assert!(
                assign(
                    State(db.clone()),
                    HeaderMap::new(),
                    Json(Assignment {
                        scope: scope.into(),
                        target_id,
                        expected_assignment_id: None,
                        version_id: None,
                        pricing_rule: ordinary_rule(),
                        use_ucr_for_exclusions: legacy,
                        exclusion_policy: Some(mode.into()),
                        reason: "Invalid policy".into(),
                    })
                )
                .await
                .is_err()
            );
        }
        let request = || Assignment {
            scope: "practice".into(),
            target_id: 0,
            expected_assignment_id: None,
            version_id: None,
            pricing_rule: ordinary_rule(),
            use_ucr_for_exclusions: false,
            exclusion_policy: Some("use_ucr".into()),
            reason: "Practice policy".into(),
        };
        let _ = ok(assign(State(db.clone()), HeaderMap::new(), Json(request())).await);
        assert!(
            assign(State(db.clone()), HeaderMap::new(), Json(request()))
                .await
                .is_err()
        );
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "billed_fee_assignments")).len(), 1);
    }

    #[tokio::test]
    async fn inherited_exclusion_policy_is_versioned_independent_and_rechecked() {
        let (db, q) = fixture();
        let ordinary = publish(&db, 8000).await;
        let ucr = publish(&db, 6000).await;
        bind(&db, "patient", q.patient_id, &ordinary).await;
        bind(&db, "provider", q.provider_id, &ucr).await;
        let plan_id = {
            let c = ok(lock(&db));
            let plan = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"Inheritance","plan_name":"Fixture","coverage_percent":0}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":plan["id"],"subscriber_name":"Fixture","subscriber_id":"INHERIT","effective_date":"2020-01-01"}),
            ));
            plan["id"].as_i64().unwrap()
        };
        async fn policy(
            db: &Db,
            scope: &str,
            target_id: i64,
            previous: Option<i64>,
            mode: &str,
        ) -> Value {
            ok(assign(
                State(db.clone()),
                HeaderMap::new(),
                Json(Assignment {
                    scope: scope.into(),
                    target_id,
                    expected_assignment_id: previous,
                    version_id: None,
                    pricing_rule: ordinary_rule(),
                    use_ucr_for_exclusions: false,
                    exclusion_policy: Some(mode.into()),
                    reason: "Policy change".into(),
                }),
            )
            .await)
            .0
        }
        let practice = policy(&db, "practice", 0, None, "use_ucr").await;
        // Unconfigured/legacy plans do not silently opt in when practice changes.
        let snapshot = || {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert_eq!(snapshot()["lines"][0]["source"]["fee_cents"], 8000);
        let inherited = policy(&db, "plan", plan_id, None, "practice_default").await;
        let before = snapshot();
        assert_eq!(before["lines"][0]["source"]["fee_cents"], 6000);
        assert_eq!(before["selection"]["assignment"]["scope"], "patient");
        assert_eq!(
            before["lines"][0]["source"]["exclusion_context"]["practice_assignment"]["id"],
            practice["id"]
        );
        let disabled = policy(&db, "practice", 0, practice["id"].as_i64(), "keep").await;
        assert_eq!(snapshot()["lines"][0]["source"]["fee_cents"], 8000);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await
            .is_err()
        );
        let explicit = policy(&db, "plan", plan_id, inherited["id"].as_i64(), "use_ucr").await;
        assert_eq!(snapshot()["lines"][0]["source"]["fee_cents"], 6000);
        let _ = policy(&db, "practice", 0, disabled["id"].as_i64(), "use_ucr").await;
        let _ = policy(&db, "plan", plan_id, explicit["id"].as_i64(), "keep").await;
        assert_eq!(snapshot()["lines"][0]["source"]["fee_cents"], 8000);
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
        assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
        assert_eq!(
            ok(record(&c, "procedures", q.procedure_ids[0]))["fee_cents"],
            10000
        );
    }

    #[tokio::test]
    async fn exclusion_ucr_overrides_lower_and_rechecks_benefit_decisions() {
        let (db, q) = fixture();
        let ordinary = publish(&db, 8000).await;
        let ucr = publish(&db, 6000).await;
        {
            let c = ok(lock(&db));
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["tooth"] = json!("4");
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
        }
        let plan = {
            let c = ok(lock(&db));
            let p = ok(insert(
                &c,
                "insurance_plans",
                json!({"carrier":"Excluded fixture","plan_name":"Excluded","coverage_percent":80}),
            ));
            ok(insert(
                &c,
                "enrollments",
                json!({"patient_id":q.patient_id,"plan_id":p["id"],"subscriber_name":"Fixture","subscriber_id":"EX","effective_date":"2020-01-01"}),
            ));
            p
        };
        let _ = ok(assign(
            State(db.clone()),
            HeaderMap::new(),
            Json(Assignment {
                scope: "plan".into(),
                target_id: plan["id"].as_i64().unwrap(),
                expected_assignment_id: None,
                version_id: ordinary["id"].as_i64(),
                pricing_rule: ordinary_rule(),
                use_ucr_for_exclusions: true,
                exclusion_policy: None,
                reason: "Excluded pricing policy".into(),
            }),
        )
        .await);
        {
            let c = ok(lock(&db));
            assert_eq!(ok(quote(&c, &q))["lines"][0]["source"]["fee_cents"], 8000);
        }
        let exclusion_request = json!({"scope":"plan","target_id":plan["id"],"expected":plan,"revision":0,"reason":"Explicit exclusion","rules":[{"label":"Excluded","matcher":{"kind":"all"},"excluded":true,"teeth":["4"],"priority":1,"effective_from":"2020-01-01","effective_through":""}]});
        let _ = ok(insurance_exclusions::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(exclusion_request.clone()).unwrap()),
        )
        .await);
        let missing = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert_eq!(missing["lines"][0]["source"]["missing"], true);
        assert_eq!(missing["lines"][0]["eligible"], false);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, missing))
            )
            .await
            .is_err()
        );
        bind(&db, "provider", q.provider_id, &ucr).await;
        let before = {
            let c = ok(lock(&db));
            ok(quote(&c, &q))
        };
        assert_eq!(before["lines"][0]["source"]["fee_cents"], 6000);
        assert_eq!(
            before["lines"][0]["source"]["pricing"]["trigger"],
            "exclusion_or_zero_percent"
        );
        {
            let c = ok(lock(&db));
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["tooth"] = json!("5");
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
        }
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before.clone()))
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            let mut p = ok(record(&c, "procedures", q.procedure_ids[0]));
            p["tooth"] = json!("4");
            ok(save(&c, "procedures", q.procedure_ids[0], &p));
        }
        let mut clear = exclusion_request;
        clear["revision"] = json!(1);
        clear["rules"] = json!([]);
        let _ = ok(insurance_exclusions::save_rules(
            State(db.clone()),
            HeaderMap::new(),
            Json(serde_json::from_value(clear).unwrap()),
        )
        .await);
        assert!(
            apply(
                State(db.clone()),
                HeaderMap::new(),
                Json(request(&q, before))
            )
            .await
            .is_err()
        );
        for (revision, percent, expected_fee) in [(0, json!(0), 6000), (1, Value::Null, 8000)] {
            let _=ok(insurance_benefits::save_rules(State(db.clone()),HeaderMap::new(),Json(serde_json::from_value(json!({"scope":"plan","target_id":plan["id"],"expected":plan,"revision":revision,"reason":"Coinsurance decision","rules":[{"label":"Coverage","matcher":{"kind":"all"},"percent":percent,"priority":1,"effective_from":"2020-01-01","effective_through":""}]})).unwrap())).await);
            let c = ok(lock(&db));
            assert_eq!(
                ok(quote(&c, &q))["lines"][0]["source"]["fee_cents"],
                expected_fee
            );
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "billed_fee_refreshes")).is_empty());
        assert!(ok(list(&c, "ledger")).is_empty());
    }
}
