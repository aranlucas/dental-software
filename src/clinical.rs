//! Clinical observations and immutable finalized periodontal measurements.
use super::*;
use std::collections::HashSet;

pub(super) fn defaults(k: &str, v: &mut Value) {
    let values = match k {
        "tooth_findings" => json!({"surfaces":"","note":"","supersedes_id":null}),
        "perio_exams" => json!({"notes":""}),
        _ => json!({}),
    };
    if let Some(fields) = v.as_object_mut() {
        for (key, value) in values.as_object().unwrap() {
            fields.entry(key.clone()).or_insert(value.clone());
        }
    }
}
fn tooth(v: &Value, primary: bool) -> ApiResult<String> {
    let value = text(v, "tooth")?;
    let valid = if primary {
        teeth::universal(value)
    } else {
        teeth::permanent(value)
    };
    if !valid {
        return Err(bad("Invalid Universal tooth number for this record"));
    }
    Ok(value.into())
}
fn not_future(v: &Value, key: &str) -> ApiResult<()> {
    if date(v, key)? > Local::now().date_naive() {
        return Err(bad("Clinical date cannot be in the future"));
    }
    Ok(())
}
fn optional_measure(v: &Value, key: &str, min: i64, max: i64) -> ApiResult<()> {
    match v.get(key) {
        Some(Value::Null) => Ok(()),
        Some(value) if value.as_i64().is_some_and(|n| (min..=max).contains(&n)) => Ok(()),
        _ => Err(bad(&format!(
            "{key} must be null or an integer {min}–{max}"
        ))),
    }
}
pub(super) fn validate(c: &Connection, k: &str, v: &Value, id: i64) -> ApiResult<()> {
    reference(c, v, "patient_id", "patients")?;
    match k {
        "tooth_findings" => {
            let number = tooth(v, true)?;
            choice(
                v,
                "finding",
                &[
                    "present",
                    "missing",
                    "unerupted",
                    "extraction_planned",
                    "undetermined",
                    "implant",
                    "caries",
                    "restoration",
                    "fracture",
                    "other",
                ],
            )?;
            optional_text(v, "note")?;
            let surfaces = v["surfaces"]
                .as_str()
                .ok_or_else(|| bad("Surfaces must be text"))?;
            let mut seen = HashSet::new();
            if !surfaces
                .chars()
                .all(|s| "MODBLFI".contains(s) && seen.insert(s))
            {
                return Err(bad("Surfaces must be unique MODBLFI values"));
            }
            not_future(v, "observed_date")?;
            if !v["supersedes_id"].is_null() {
                let prior_id = integer(v, "supersedes_id")?;
                let prior = record(c, k, prior_id)?;
                if prior["patient_id"] != v["patient_id"] || prior["tooth"] != number {
                    return Err(bad(
                        "Superseded finding must belong to the same patient and tooth",
                    ));
                }
                if date(v, "observed_date")? < date(&prior, "observed_date")? {
                    return Err(bad("Correction date cannot precede the prior finding"));
                }
                if list(c, k)?
                    .iter()
                    .any(|f| f["id"] != id && dentition::previous(f).any(|key| key == prior_id))
                {
                    return Err(conflict("Finding already has a successor"));
                }
            }
        }
        "perio_exams" => {
            text(v, "provider")?;
            if !v["margin_convention"].is_null() {
                choice(v, "margin_convention", &["coronal_positive"])?;
            }
            if let Some(earlier) = workflow::linked(c, v, "corrects_id", "perio_exams")? {
                text(v, "correction_reason")?;
                if earlier["status"] != "final"
                    || earlier["exam_date"] != v["exam_date"]
                    || earlier["margin_convention"] != v["margin_convention"]
                {
                    return Err(bad(
                        "A correction must preserve the final exam's date and margin convention",
                    ));
                }
                if list(c, "perio_exams")?
                    .iter()
                    .any(|e| e["id"] != id && e["corrects_id"] == earlier["id"])
                {
                    return Err(conflict("Open the existing correction for this exam"));
                }
            } else if v.get("correction_reason").is_some() {
                return Err(bad("Select the original exam to correct"));
            }
            optional_text(v, "notes")?;
            not_future(v, "exam_date")?;
            choice(v, "status", &["draft", "final"])?;
            if integer(v, "revision")? < 1 {
                return Err(bad("Revision must be positive"));
            }
            let teeth = v["teeth"]
                .as_array()
                .filter(|t| t.len() <= 32)
                .ok_or_else(|| bad("Teeth must be an array of at most 32 entries"))?;
            let mut numbers = HashSet::new();
            for t in teeth {
                workflow::object(
                    t,
                    &[
                        "tooth",
                        "missing",
                        "sites",
                        "mobility",
                        "furcation",
                        "skip_reason",
                        "implant",
                    ],
                )?;
                if t["tooth"] != text(t, "tooth")? {
                    return Err(bad("Use canonical tooth numbers"));
                }
                let tooth_number = tooth(t, false)?;
                let upper = tooth_number.parse::<u8>().is_ok_and(|n| n <= 16);
                if !numbers.insert(tooth_number) {
                    return Err(bad("Duplicate tooth in exam"));
                }
                let missing = t["missing"]
                    .as_bool()
                    .ok_or_else(|| bad("Missing must be boolean"))?;
                optional_measure(t, "mobility", 0, 3)?;
                optional_measure(t, "furcation", 0, 3)?;
                let sites = t["sites"]
                    .as_array()
                    .ok_or_else(|| bad("Sites must be an array"))?;
                let skipped = workflow::optional(t, "skip_reason")?;
                if t.get("skip_reason").is_some_and(|v| v != skipped)
                    || skipped.len() > 200
                    || (missing && !skipped.is_empty())
                {
                    return Err(bad(
                        "Distinguish missing and skipped teeth. Use a short reason for skipping.",
                    ));
                }
                if t.get("implant").is_some_and(|x| !x.is_boolean()) {
                    return Err(bad("Implant must be a boolean"));
                }
                if missing || !skipped.is_empty() {
                    if !sites.is_empty()
                        || !t["mobility"].is_null()
                        || !t["furcation"].is_null()
                        || t["implant"] == true
                    {
                        return Err(bad(
                            "Missing or skipped teeth cannot carry measurements or implants",
                        ));
                    }
                    continue;
                }
                if sites.len() != 6 {
                    return Err(bad("Present teeth require exactly six sites"));
                }
                let mut seen = HashSet::new();
                for site in sites {
                    workflow::object(
                        site,
                        &[
                            "site",
                            "probing_depth_mm",
                            "gingival_margin_mm",
                            "bleeding",
                            "suppuration",
                            "plaque",
                            "calculus",
                            "mgj_mm",
                            "furcation_grade",
                        ],
                    )?;
                    choice(site, "site", &["MB", "B", "DB", "ML", "L", "DL"])?;
                    if site["site"] != text(site, "site")? {
                        return Err(bad("Use canonical site identifiers"));
                    }
                    if !seen.insert(text(site, "site")?) {
                        return Err(bad("Duplicate periodontal site"));
                    }
                    optional_measure(site, "probing_depth_mm", 0, 20)?;
                    optional_measure(site, "gingival_margin_mm", -20, 20)?;
                    if site.get("mgj_mm").is_some() {
                        optional_measure(site, "mgj_mm", 0, 20)?;
                        if !site["mgj_mm"].is_null() && upper && text(site, "site")?.ends_with('L')
                        {
                            return Err(bad(
                                "MGJ is available on upper buccal and lower buccal or lingual sites",
                            ));
                        }
                    }
                    if site.get("furcation_grade").is_some() {
                        optional_measure(site, "furcation_grade", 0, 3)?;
                    }
                    for key in ["bleeding", "suppuration", "plaque", "calculus"] {
                        if matches!(key, "plaque" | "calculus") && site.get(key).is_none() {
                            continue;
                        }
                        if !matches!(site.get(key), Some(Value::Null | Value::Bool(_))) {
                            return Err(bad("Site flags must be null or boolean"));
                        }
                    }
                }
            }
        }
        _ => return Err(bad("Unknown clinical collection")),
    }
    Ok(())
}
pub(super) async fn create_exam(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    normalize(&mut v);
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if !v["corrects_id"].is_null() {
        workflow::object(&v, &["patient_id", "corrects_id", "correction_reason"])?;
        let before = workflow::on_patient(
            &tx,
            integer(&v, "patient_id")?,
            "perio_exams",
            integer(&v, "corrects_id")?,
        )?;
        if let Some(initial) = before.get("initial_statuses") {
            v["initial_statuses"] = initial.clone();
        }
        for key in [
            "exam_date",
            "provider",
            "teeth",
            "notes",
            "margin_convention",
        ] {
            v[key] = before[key].clone();
        }
    } else {
        workflow::object(
            &v,
            &[
                "patient_id",
                "exam_date",
                "provider",
                "notes",
                "teeth",
                "margin_convention",
                "chart_status_ids",
            ],
        )?;
        dentition::seed_exam(&tx, &mut v)?;
    }
    v["status"] = json!("draft");
    let item = workflow::create(&tx, "perio_exams", v)?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
fn editable(c: &Connection, id: i64, patch: &Value) -> ApiResult<Value> {
    let current = record(c, "perio_exams", id)?;
    if patch
        .get("patient_id")
        .is_some_and(|pid| pid != &current["patient_id"])
    {
        return Err(conflict("Reopen this exam for the selected patient"));
    }
    if current["status"] != "draft" {
        return Err(conflict("Finalized periodontal exams are immutable"));
    }
    if integer(patch, "revision")? != integer(&current, "revision")? {
        return Err(conflict("Exam was changed; reload before saving"));
    }
    Ok(current)
}
pub(super) async fn update_exam(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(mut patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    normalize(&mut patch);
    workflow::object(
        &patch,
        &[
            "patient_id",
            "revision",
            "teeth",
            "provider",
            "notes",
            "exam_date",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut exam = editable(&tx, id, &patch)?;
    for key in ["teeth", "provider", "notes", "exam_date"] {
        if let Some(value) = patch.get(key) {
            exam[key] = value.clone();
        }
    }
    exam["revision"] = json!(integer(&exam, "revision")? + 1);
    if exam["initial_statuses"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| row["observed_date"].as_str() > exam["exam_date"].as_str())
    {
        return Err(bad(
            "The exam date cannot precede a carried chart observation",
        ));
    }
    validate(&tx, "perio_exams", &exam, id)?;
    save(&tx, "perio_exams", id, &exam)?;
    audit(&tx, "update", "perio_exams", id)?;
    tx.commit()?;
    Ok(Json(exam))
}
pub(super) async fn finalize_exam(
    State(db): State<Db>,
    Path(id): Path<i64>,
    headers: HeaderMap,
    Json(patch): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut exam = editable(&tx, id, &patch)?;
    workflow::object(&patch, &["patient_id", "revision"])?;
    validate(&tx, "perio_exams", &exam, id)?;
    let measured = exam["teeth"].as_array().unwrap().iter().any(|tooth| {
        tooth["missing"] == false
            && tooth["sites"].as_array().is_some_and(|sites| {
                sites
                    .iter()
                    .any(|site| site["probing_depth_mm"].as_i64().is_some())
            })
    });
    if !measured {
        return Err(bad(
            "At least one present tooth needs a measured probing depth before finalization",
        ));
    }
    exam["status"] = json!("final");
    exam["revision"] = json!(integer(&exam, "revision")? + 1);
    exam["finalized_at"] = json!(Utc::now().to_rfc3339());
    exam["finalized_by"] = json!(auth::actor_snapshot());
    save(&tx, "perio_exams", id, &exam)?;
    audit(&tx, "finalize", "perio_exams", id)?;
    tx.commit()?;
    Ok(Json(exam))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> (Db, i64) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Test"})));
        (Arc::new(Mutex::new(c)), p["id"].as_i64().unwrap())
    }
    fn exam(p: i64) -> Value {
        json!({"patient_id":p,"exam_date":Local::now().date_naive().to_string(),"provider":"Dr A","teeth":[]})
    }
    fn measured_tooth(depth: Value) -> Value {
        let sites:Vec<_>=["MB","B","DB","ML","L","DL"].iter().map(|site|json!({"site":site,"probing_depth_mm":depth,"gingival_margin_mm":null,"bleeding":null,"suppuration":null})).collect();
        json!({"tooth":"1","missing":false,"mobility":null,"furcation":null,"sites":sites})
    }
    #[test]
    fn findings_validate_bounds_and_preserve_single_successor() {
        let (db, p) = setup();
        let c = ok(lock(&db));
        let finding = json!({"patient_id":p,"tooth":"1","finding":"caries","observed_date":Local::now().date_naive().to_string()});
        let prior = ok(insert(&c, "tooth_findings", finding.clone()));
        for (key, value) in [
            ("tooth", json!("33")),
            ("surfaces", json!("MM")),
            ("patient_id", json!(999)),
            ("finding", json!("invalid")),
        ] {
            let mut invalid = finding.clone();
            invalid[key] = value;
            assert!(insert(&c, "tooth_findings", invalid).is_err());
        }
        let mut successor = finding;
        successor["supersedes_id"] = prior["id"].clone();
        successor["finding"] = json!("restoration");
        let mut backdated = successor.clone();
        backdated["observed_date"] =
            json!((Local::now().date_naive() - chrono::Duration::days(1)).to_string());
        assert!(insert(&c, "tooth_findings", backdated).is_err());
        ok(insert(&c, "tooth_findings", successor.clone()));
        assert!(insert(&c, "tooth_findings", successor).is_err());
        assert_eq!(ok(list(&c, "tooth_findings")).len(), 2);
    }
    #[tokio::test]
    async fn draft_nulls_stale_revisions_finalization_and_billing_are_safe() {
        let (db, p) = setup();
        let (_, Json(created)) =
            ok(create_exam(State(db.clone()), HeaderMap::new(), Json(exam(p))).await);
        let id = created["id"].as_i64().unwrap();
        assert_eq!(created["revision"], 1);
        assert!(
            finalize_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1}))
            )
            .await
            .is_err()
        );
        let Json(updated) = ok(update_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"teeth":[measured_tooth(Value::Null)]})),
        )
        .await);
        assert!(updated["teeth"][0]["sites"][0]["probing_depth_mm"].is_null());
        assert!(
            finalize_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":2}))
            )
            .await
            .is_err()
        );
        assert!(
            update_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":1,"notes":"Stale"}))
            )
            .await
            .is_err()
        );
        assert!(
            update_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"notes":"No revision"}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":2,"teeth":[measured_tooth(json!(0))]})),
        )
        .await);
        let Json(finalized) = ok(finalize_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":3})),
        )
        .await);
        assert_eq!(finalized["status"], "final");
        assert_eq!(finalized["revision"], 4);
        assert!(
            update_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":4,"notes":"Alter final"}))
            )
            .await
            .is_err()
        );
        assert!(
            finalize_exam(
                State(db.clone()),
                Path(id),
                HeaderMap::new(),
                Json(json!({"revision":4}))
            )
            .await
            .is_err()
        );
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn periodontal_sites_require_unique_complete_fields_and_missing_consistency() {
        let (db, p) = setup();
        let mut candidates = Vec::new();
        let mut t = measured_tooth(Value::Null);
        t["sites"][1]["site"] = json!("MB");
        candidates.push(t);
        let mut t = measured_tooth(Value::Null);
        t["sites"][0]
            .as_object_mut()
            .unwrap()
            .remove("probing_depth_mm");
        candidates.push(t);
        let mut t = measured_tooth(Value::Null);
        t["sites"][0]["bleeding"] = json!(1);
        candidates.push(t);
        let mut t = measured_tooth(Value::Null);
        t["sites"][0].as_object_mut().unwrap().remove("suppuration");
        candidates.push(t);
        let mut t = measured_tooth(json!(21));
        candidates.push(t.clone());
        t["missing"] = json!(true);
        candidates.push(t);
        for tooth in candidates {
            let mut v = exam(p);
            v["teeth"] = json!([tooth]);
            assert!(
                create_exam(State(db.clone()), HeaderMap::new(), Json(v))
                    .await
                    .is_err()
            );
        }
        let mut v = exam(p);
        v["teeth"] =
            json!([{"tooth":"2","missing":true,"sites":[],"mobility":null,"furcation":null}]);
        assert!(
            create_exam(State(db), HeaderMap::new(), Json(v))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn periodontal_site_grades_and_mgj_are_independent_nullable_and_bounded() {
        let (db, p) = setup();
        let mut v = exam(p);
        let mut upper = measured_tooth(json!(2));
        upper["tooth"] = json!("16");
        upper["furcation"] = json!(2);
        upper["sites"][0]["furcation_grade"] = json!(0);
        upper["sites"][1]["mgj_mm"] = json!(20);
        upper["sites"][3]["mgj_mm"] = Value::Null;
        upper["sites"][4]["furcation_grade"] = json!(3);
        let mut lower = upper.clone();
        lower["tooth"] = json!("17");
        lower["sites"][3]["mgj_mm"] = json!(0);
        lower["sites"][4]["furcation_grade"] = Value::Null;
        v["teeth"] = json!([upper, lower]);
        for (index, key, value) in [
            (1, "mgj_mm", json!(-1)),
            (1, "mgj_mm", json!(21)),
            (1, "mgj_mm", json!("1")),
            (1, "mgj_mm", json!(0.5)),
            (3, "mgj_mm", json!(0)),
            (4, "mgj_mm", json!(1)),
            (5, "mgj_mm", json!(20)),
            (3, "furcation_grade", json!(-1)),
            (0, "furcation_grade", json!(4)),
            (2, "furcation_grade", json!(true)),
            (1, "furcation_grade", json!(0.5)),
            (2, "furcation", json!(2)),
        ] {
            let mut bad = v.clone();
            bad["teeth"][0]["sites"][index][key] = value;
            assert!(
                create_exam(State(db.clone()), HeaderMap::new(), Json(bad))
                    .await
                    .is_err()
            );
        }
        let (_, Json(saved)) =
            ok(create_exam(State(db.clone()), HeaderMap::new(), Json(v.clone())).await);
        let id = saved["id"].as_i64().unwrap();
        let Json(done) = ok(finalize_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"patient_id":p,"revision":1})),
        )
        .await);
        assert_eq!(done["teeth"], v["teeth"]);
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }

    #[tokio::test]
    async fn skip_markers_and_exam_reference_are_validated_without_billing() {
        let (db, p) = setup();
        let mut draft = exam(p);
        let mut t = measured_tooth(json!(2));
        t["implant"] = json!(true);
        t["sites"][0]["plaque"] = json!(false);
        t["sites"][3]["calculus"] = json!(true);
        let skip = json!({"tooth":"5","missing":false,"skip_reason":"Not recorded this visit","mobility":null,"furcation":null,"sites":[]});
        draft["teeth"] = json!([t, skip]);
        draft["margin_convention"] = json!("coronal_positive");
        for (path, value) in [
            ("/teeth/0/sites/0/plaque", json!(0)),
            ("/teeth/0/sites/3/calculus", json!("Y")),
            ("/margin_convention", json!("unknown")),
            ("/teeth/1/missing", json!(true)),
            ("/teeth/1/skip_reason", json!(" ")),
            ("/teeth/0/implant", json!("yes")),
        ] {
            let mut bad = draft.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(
                create_exam(State(db.clone()), HeaderMap::new(), Json(bad))
                    .await
                    .is_err()
            );
        }
        let (_, Json(saved)) =
            ok(create_exam(State(db.clone()), HeaderMap::new(), Json(draft)).await);
        let id = saved["id"].as_i64().unwrap();
        for patch in [
            json!({"patient_id":p+1,"revision":1}),
            json!({"revision":1,"finalized_by":{"id":1}}),
            json!({"revision":1,"margin_convention":null}),
        ] {
            assert!(
                update_exam(State(db.clone()), Path(id), HeaderMap::new(), Json(patch))
                    .await
                    .is_err()
            );
        }
        let Json(done) = ok(finalize_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1,"patient_id":p})),
        )
        .await);
        assert_eq!(done["teeth"][0]["sites"][3]["calculus"], true);
        assert_eq!(done["teeth"][0]["sites"][0]["plaque"], false);
        let c = ok(lock(&db));
        assert!(ok(list(&c, "ledger")).is_empty());
    }
    #[tokio::test]
    async fn corrected_exam_keeps_original_final_and_rejects_wrong_patient_and_forks() {
        let (db, p) = setup();
        let mut draft = exam(p);
        draft["teeth"] = json!([measured_tooth(json!(0))]);
        let (_, Json(orig)) =
            ok(create_exam(State(db.clone()), HeaderMap::new(), Json(draft)).await);
        let id = orig["id"].as_i64().unwrap();
        let correction = json!({"patient_id":p,"corrects_id":id,"correction_reason":"Example transcription error"});
        assert!(
            create_exam(
                State(db.clone()),
                HeaderMap::new(),
                Json(correction.clone())
            )
            .await
            .is_err()
        );
        let Json(done) = ok(finalize_exam(
            State(db.clone()),
            Path(id),
            HeaderMap::new(),
            Json(json!({"revision":1})),
        )
        .await);
        for wrong in [
            json!({"patient_id":p+1,"corrects_id":id,"correction_reason":"Patient"}),
            json!({"patient_id":p,"corrects_id":id,"correction_reason":" "}),
            json!({"patient_id":p,"corrects_id":id,"correction_reason":"Other","teeth":[]}),
        ] {
            assert!(
                create_exam(State(db.clone()), HeaderMap::new(), Json(wrong))
                    .await
                    .is_err()
            );
        }
        let (_, Json(second)) = ok(create_exam(
            State(db.clone()),
            HeaderMap::new(),
            Json(correction.clone()),
        )
        .await);
        assert!(
            create_exam(State(db.clone()), HeaderMap::new(), Json(correction))
                .await
                .is_err()
        );
        let next = second["id"].as_i64().unwrap();
        assert_eq!(second["teeth"], done["teeth"]);
        assert_eq!(second["revision"], 1);
        assert!(second["finalized_at"].is_null());
        assert!(
            update_exam(
                State(db.clone()),
                Path(next),
                HeaderMap::new(),
                Json(json!({"revision":1,"exam_date":"2001-01-01"}))
            )
            .await
            .is_err()
        );
        let _ = ok(update_exam(
            State(db.clone()),
            Path(next),
            HeaderMap::new(),
            Json(json!({"revision":1,"teeth":[measured_tooth(json!(3))]})),
        )
        .await);
        let Json(finalized) = ok(finalize_exam(
            State(db.clone()),
            Path(next),
            HeaderMap::new(),
            Json(json!({"revision":2})),
        )
        .await);
        assert_eq!(finalized["corrects_id"], id);
        assert_eq!(finalized["teeth"][0]["sites"][2]["probing_depth_mm"], 3);
        let c = ok(lock(&db));
        assert_eq!(ok(record(&c, "perio_exams", id)), done);
    }
}
