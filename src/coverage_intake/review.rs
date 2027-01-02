//! Resolve a submitted policy against the office directory. Never infer
//! eligibility, change an existing enrollment or create a plan on intake.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

fn norm(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}
fn digest(v: &Value) -> String {
    sha256_hex(&v.to_string())
}
fn plans(c: &Connection, s: &Value) -> ApiResult<Vec<Value>> {
    let groups: BTreeMap<i64, Value> = list(c, payers::GROUP)?
        .into_iter()
        .filter_map(|g| Some((g["plan_id"].as_i64()?, g)))
        .collect();
    let orgs: BTreeMap<i64, Value> = list(c, payers::ORG)?
        .into_iter()
        .filter_map(|o| Some((o["id"].as_i64()?, o)))
        .collect();
    let wanted = norm(&s["carrier"]);
    let number = norm(&s["group_number"]);
    let mut rows = vec![];
    for p in list(c, "insurance_plans")? {
        if p["is_medical"] == true {
            continue;
        }
        let g = groups.get(&integer(&p, "id")?).unwrap_or(&Value::Null);
        let payer = g["values"]["payer_ref"]
            .as_i64()
            .and_then(|i| orgs.get(&i))
            .unwrap_or(&Value::Null);
        let carrier = wanted == norm(&p["carrier"]) || wanted == norm(&payer["values"]["name"]);
        let same = !number.is_empty() && number == norm(&g["values"]["number"]);
        let retired = g["status"] == "retired";
        let label = &payer["values"]["name"];
        rows.push(json!({"id":p["id"],"carrier":p["carrier"],"name":p["plan_name"],"payer":label,"group":g["values"]["number"],"group_name":g["values"]["name"],"network":g["values"]["network"],
            "retired":retired,"carrier_match":carrier,"number_match":same,"exact":carrier&&same&&!retired,
            "stamp":digest(&json!([p,g,payer]))}));
    }
    rows.sort_by_key(|r| {
        (
            !r["exact"].as_bool().unwrap_or(false),
            !r["carrier_match"].as_bool().unwrap_or(false),
            norm(&r["carrier"]),
            norm(&r["name"]),
        )
    });
    Ok(rows)
}
fn subscribers(c: &Connection, p: &Value, s: &Value) -> ApiResult<Vec<Value>> {
    if s["relationship"] == "self" {
        return Ok(vec![identity(p)]);
    }
    let head = |v: &Value| v["guarantor_id"].as_i64().or(v["id"].as_i64());
    let name = norm(&s["subscriber_name"]);
    Ok(list(c, "patients")?
        .iter()
        .filter(|o| {
            o["id"] != p["id"]
                && o["status"] == "active"
                && head(o) == head(p)
                && norm(&o["name"]) == name
                && (norm(&s["subscriber_dob"]).is_empty() || s["subscriber_dob"] == o["dob"])
        })
        .map(identity)
        .collect())
}
fn documents(c: &Connection, pid: i64, item: &Value) -> ApiResult<Vec<Value>> {
    let reviews = patient_records(c, uploads::REVIEW, pid)?;
    let mut rows = vec![];
    for side in ["front", "back"] {
        let file = &item[side];
        if file.is_null() {
            continue;
        }
        let u = on_patient(c, pid, uploads::UPLOAD, integer(file, "upload_id")?)?;
        if u["kind"] != "insurance" || file["digest"] != u["digest"] {
            return Err(conflict("The selected card no longer matches its upload."));
        }
        let decision = reviews
            .iter()
            .find(|r| r["upload_id"] == file["upload_id"])
            .unwrap_or(&Value::Null);
        let status = decision["decision"].as_str().unwrap_or("pending");
        let mut summary = json!({"side":side,"status":status,"upload_id":u["id"]});
        if status == "filed" {
            let doc = on_patient(c, pid, "documents", integer(decision, "document_id")?)?;
            summary["document_id"] = doc["id"].clone();
            summary["stamp"] = json!(digest(&doc));
        }
        // File contents, comments and clinical review reasons stay in File intake.
        rows.push(summary)
    }
    Ok(rows)
}
fn assembled(c: &Connection, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "submission_id")?;
    let pid = integer(v, "patient_id")?;
    let ticket = on_patient(c, pid, INTAKE, id)?;
    if patient_records(c, REVIEW, pid)?
        .iter()
        .any(|d| d["submission_id"] == id)
    {
        return Err(conflict(
            "Another review is already on file for this submission.",
        ));
    }
    let p = record(c, "patients", pid)?;
    duplicates::consolidation::working(c, pid)?;
    let values = &ticket["values"];
    let plans = plans(c, values)?;
    let people = subscribers(c, &p, values)?;
    let existing = patient_records(c, "enrollments", pid)?;
    let cards = documents(c, pid, &ticket)?;
    let mut result = json!({"identity_changed":identity(&p)!=ticket["identity"],"patient":identity(&p),"ticket":ticket,"plans":plans,"subscribers":people,"existing":existing,"cards":cards});
    if !ticket["front"].is_null() {
        result["release"] = insurance_cards::intake_state(c, pid, id)?;
    }
    let exact = result["plans"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["exact"] == true)
        .collect::<Vec<_>>();
    let context = json!([
        result["patient"],
        result["ticket"],
        result["subscribers"],
        result["existing"],
        result["cards"],
        result["release"],
        exact
    ]);
    result["stamp"] = json!(digest(&context));
    Ok(result)
}
pub(super) async fn open(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "submission_id"])?;
    let c = lock(&db)?;
    Ok(Json(assembled(&c, &v)?))
}
fn linked(c: &Connection, s: &Value, v: &Value) -> ApiResult<Value> {
    let id = integer(v, "enrollment_id")?;
    let enrollment = on_patient(c, integer(s, "patient_id")?, "enrollments", id)?;
    let r = &s["values"];
    if enrollment["priority"] != s["priority"]
        || enrollment["plan_id"] != v["plan_id"]
        || enrollment["relationship"] != r["relationship"]
        || norm(&enrollment["subscriber_id"]) != norm(&r["subscriber_id"])
        || norm(&enrollment["subscriber_name"]) != norm(&r["subscriber_name"])
        || ["effective_date", "end_date"]
            .iter()
            .any(|k| r[*k].as_str().is_some_and(|s| !s.is_empty()) && enrollment[*k] != r[*k])
    {
        return Err(conflict(
            "The priority, subscriber, plan or dates differ. Resolve the enrollment before linking this submission.",
        ));
    }
    Ok(enrollment)
}
struct Review {
    report: Value,
    id: Option<i64>,
}
fn evaluate(c: &Connection, v: &Value) -> ApiResult<Review> {
    let mode = text(v, "decision")?;
    match mode {
        "decline" => object(
            v,
            &["decision", "patient_id", "submission_id", "stamp", "reason"],
        )?,
        "link" => object(
            v,
            &[
                "decision",
                "patient_id",
                "submission_id",
                "stamp",
                "reason",
                "plan_id",
                "plan_stamp",
                "enrollment_id",
            ],
        )?,
        "enroll" => object(
            v,
            &[
                "decision",
                "patient_id",
                "submission_id",
                "stamp",
                "reason",
                "plan_id",
                "plan_stamp",
                "effective_date",
                "end_date",
            ],
        )?,
        _ => return Err(bad("Choose whether to enroll, link or decline.")),
    }
    let data = assembled(c, v)?;
    if data["stamp"] != v["stamp"] {
        return Err(conflict(
            "The patient, subscriber, cards, matching plans or existing coverage changed. Open a new review.",
        ));
    }
    let ticket = &data["ticket"];
    let values = &ticket["values"];
    let reason = printable(v, "reason", 500, true)?;
    let mut report = json!({"patient_id":ticket["patient_id"],"submission_id":ticket["id"],"patient":data["patient"],"decision":mode,"reason":reason,"context":data["stamp"],"cards":data["cards"],"priority":ticket["priority"],"warnings":[]});
    let mut enrollment = None;
    if mode != "decline" {
        if data["identity_changed"] == true || data["patient"]["status"] != "active" {
            return Err(conflict(
                "Activate the patient if needed and request current information after a change of identity or household.",
            ));
        }
        let plan_id = integer(v, "plan_id")?;
        let plans = data["plans"].as_array().unwrap();
        let plan = plans
            .iter()
            .find(|x| x["id"] == plan_id)
            .ok_or_else(|| bad("Choose a dental plan."))?;
        if v["plan_stamp"] != plan["stamp"] {
            return Err(conflict("The selected plan changed. Reopen the review."));
        }
        let mut warnings = BTreeSet::<String>::new();
        if plan["exact"] != true || plans.iter().filter(|x| x["exact"] == true).count() != 1 {
            warnings.insert("No unique carrier and group match for the selected plan. Confirm the directory entry and group.".into());
        }
        if !norm(&values["plan_name"]).is_empty()
            && norm(&values["plan_name"]) != norm(&plan["name"])
        {
            warnings.insert("The reported plan name differs from the directory.".into());
        }
        if data["subscribers"].as_array().unwrap().len() != 1 {
            warnings.insert("No single matching subscriber in this household. Verify the name, relationship and ID independently.".into());
        } else if values["relationship"] != "self" && norm(&values["subscriber_dob"]).is_empty() {
            warnings.insert(
                "The household name matches without a reported subscriber date of birth.".into(),
            );
        }
        for card in data["cards"].as_array().unwrap() {
            if card["status"] == "pending" {
                return Err(conflict(
                    "File intake must review the selected insurance cards before coverage can be linked.",
                ));
            }
            if card["status"] != "filed" {
                warnings.insert(
                    "A selected file was declined. Verify the policy from another source.".into(),
                );
            }
        }
        report["plan"] = plan.clone();
        report["subscribers"] = data["subscribers"].clone();
        if mode == "link" {
            let row = linked(c, ticket, v)?;
            if !row["end_date"].as_str().unwrap_or_default().is_empty()
                && date(&row, "end_date")? < Local::now().date_naive()
            {
                warnings.insert(
                    "This enrollment has already ended. Linking will not extend it.".into(),
                );
            }
            enrollment = Some(integer(&row, "id")?);
            report["coverage"] = row;
        } else {
            let start = text(v, "effective_date")?;
            let end = optional(v, "end_date")?;
            if start != values["effective_date"].as_str().unwrap_or_default()
                || end != values["end_date"].as_str().unwrap_or_default()
            {
                warnings.insert(
                    "Coverage dates differ from the submission or were supplied by the office."
                        .into(),
                );
            }
            let input = json!({"mode":"attach","reason":reason,"plan_id":plan_id,"effective_date":start,"end_date":end,"subscriber":{"subscriber_name":values["subscriber_name"],"subscriber_id":values["subscriber_id"]},"members":[{"patient_id":ticket["patient_id"],"relationship":values["relationship"],"priority":ticket["priority"]}]});
            let (staged, id) = payers::subscribers::attach_submission(c, &input)?;
            enrollment = Some(id);
            warnings.extend(
                staged["warnings"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|s| s.as_str().map(str::to_owned)),
            );
            report["coverage"] = staged["members"][0]["after"].clone();
            report["enrollment_stamp"] = staged["stamp"].clone();
        }
        report["warnings"] = json!(warnings);
    }
    if !data["release"].is_null() {
        report["release"] = data["release"].clone();
    }
    report["stamp"] = json!(digest(&report));
    Ok(Review {
        report,
        id: enrollment,
    })
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, REVIEW, None, &v)?;
    let result = evaluate(&tx, &v)?;
    tx.rollback()?;
    Ok(Json(result.report))
}
pub(super) async fn save(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["draft", "stamp", "accept_warnings", "confirm", "request_id"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, REVIEW, None, &v)?;
    let (fp, prior) = signed_attempt(&tx, REVIEW, &v)?;
    if let Some(prior) = prior {
        return Ok(Json(prior));
    }
    let Review { mut report, id } = evaluate(&tx, &v["draft"])?;
    if v["stamp"] != report["stamp"] {
        return Err(conflict(
            "The enrollment review changed. Preview the current coverage and try again.",
        ));
    }
    if report["warnings"] != json!([]) && v["accept_warnings"] != true {
        return Err(bad("Review and acknowledge every coverage warning."));
    }
    report["enrollment_id"] = json!(id);
    report["request_id"] = v["request_id"].clone();
    report["fingerprint"] = json!(fp);
    let result = create(&tx, REVIEW, report)?;
    tx.commit()?;
    Ok(Json(result))
}
