//! Read-only practice reports with explicit ledger signs and spreadsheet-safe CSV.
use super::*;
use axum::extract::Query;
use chrono::Datelike;
use serde::Deserialize;
use std::collections::BTreeMap;
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct ReportQuery {
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub as_of: Option<String>,
    pub provider: Option<String>,
    pub patient_id: Option<i64>,
    pub offset: Option<usize>,
    pub limit: Option<usize>,
    pub format: Option<String>,
}
fn parse(s: &str) -> ApiResult<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| bad("Invalid report date"))
}
fn ledger_date(v: &Value) -> ApiResult<NaiveDate> {
    if let Some(s) = v["service_date"].as_str() {
        parse(s)
    } else {
        parse(
            text(v, "created_at")?
                .get(..10)
                .ok_or_else(|| bad("Invalid ledger date"))?,
        )
    }
}
fn columns(fields: &[(&str, &str)]) -> Vec<Value> {
    fields
        .iter()
        .map(|(key, kind)| json!({"key":key,"label":key.replace('_'," "),"type":kind}))
        .collect()
}
fn total(rows: &[Value], keys: &[&str]) -> ApiResult<Value> {
    let mut result = json!({"row_count":rows.len()});
    for key in keys {
        let mut n = 0i64;
        for row in rows {
            n = n
                .checked_add(integer(row, key)?)
                .ok_or_else(|| bad("Report total overflow"))?;
        }
        result[*key] = json!(n);
    }
    Ok(result)
}
fn selected(q: &ReportQuery, id: i64) -> bool {
    q.patient_id.is_none_or(|p| p == id)
}
fn build(c: &Connection, name: &str, q: &ReportQuery) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let asof = q.as_of.as_deref().map(parse).transpose()?.unwrap_or(today);
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(100);
    if !(1..=200).contains(&limit) {
        return Err(bad("Limit must be 1–200"));
    }
    if asof > today {
        return Err(bad("Future as_of is not supported"));
    }
    if let Some(id) = q.patient_id {
        record(c, "patients", id)?;
    }
    if name != "production"
        && (q.date_from.is_some() || q.date_to.is_some() || q.provider.is_some())
    {
        return Err(bad(
            "Date range and provider filters apply only to production",
        ));
    }
    if name == "production" && q.as_of.is_some() {
        return Err(bad("Use date_from/date_to for production"));
    }
    let mut filters = json!({"patient_id":q.patient_id});
    let mut rows = Vec::new();
    let mut fields: Vec<(&str, &str)>;
    let keys: Vec<&str>;
    let notes: Vec<&str>;
    let patients: BTreeMap<i64, Value> = list(c, "patients")?
        .into_iter()
        .filter_map(|p| p["id"].as_i64().map(|id| (id, p)))
        .collect();
    match name {
        "production" => {
            let from = q
                .date_from
                .as_deref()
                .map(parse)
                .transpose()?
                .unwrap_or(today.with_day(1).unwrap());
            let to = q
                .date_to
                .as_deref()
                .map(parse)
                .transpose()?
                .unwrap_or(today);
            if to < from || to > today || (to - from).num_days() > 365 {
                return Err(bad(
                    "Production range must be 1–366 inclusive days ending no later than today",
                ));
            }
            filters["date_from"] = json!(from.to_string());
            filters["date_to"] = json!(to.to_string());
            filters["provider"] = json!(q.provider);
            for line in list(c, "ledger")? {
                let id = integer(&line, "patient_id")?;
                let day = ledger_date(&line)?;
                let provider = line["provider"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Unassigned");
                if !selected(q, id)
                    || day < from
                    || day > to
                    || q.provider.as_ref().is_some_and(|p| p != provider)
                {
                    continue;
                }
                let n = integer(&line, "amount_cents")?;
                let kind = text(&line, "kind")?;
                let charge = if kind == "charge" { n } else { 0 };
                let opening = if accounts::opening(&line) { n } else { 0 };
                let adjustment = if kind == "adjustment" && opening == 0 {
                    n
                } else {
                    0
                };
                let insurance =
                    if kind == "payment" && line.get("claim_id").is_some_and(|v| !v.is_null()) {
                        -n
                    } else {
                        0
                    };
                let patient = if kind == "payment" && insurance == 0 {
                    -n
                } else {
                    0
                };
                let refund = if kind == "refund" { n } else { 0 };
                let payer_return = if kind == "refund" && line["refund_recipient_type"] == "payer" {
                    n
                } else {
                    0
                };
                let production = charge + adjustment;
                let collections = patient + insurance - refund;
                rows.push(json!({"service_date":day.to_string(),"patient_id":id,"patient_name":patients.get(&id).map(|p|p["name"].clone()),"ledger_id":line["id"],"kind":kind,"description":line["description"],"provider":provider,"charge_cents":charge,"adjustment_cents":adjustment,"patient_payment_cents":patient,"insurance_payment_cents":insurance,"refund_cents":refund,"insurance_return_cents":payer_return,"net_insurance_collections_cents":insurance-payer_return,"net_production_cents":production,"net_collections_cents":collections,"opening_balance_cents":opening,"account_change_cents":production-collections+opening}));
            }
            keys = vec![
                "charge_cents",
                "adjustment_cents",
                "patient_payment_cents",
                "insurance_payment_cents",
                "refund_cents",
                "insurance_return_cents",
                "net_insurance_collections_cents",
                "net_production_cents",
                "net_collections_cents",
                "opening_balance_cents",
                "account_change_cents",
            ];
            fields = vec![
                ("service_date", "date"),
                ("patient_id", "number"),
                ("patient_name", "string"),
                ("ledger_id", "number"),
                ("kind", "string"),
                ("description", "string"),
                ("provider", "string"),
            ];
            notes = vec![
                "Ledger service dates are inclusive; legacy entries without service dates use the recorded creation day. This is not a bank settlement report.",
                "Net production adds posted charges and operating adjustments. Opening entries and opening corrections affect account change only.",
                "Payments are attributed only to their explicit provider snapshot; no provider is inferred.",
                "Collections are positive payments less positive refunds; adjustments retain their signed amount. Insurance returns are included in total refunds and separately reduce net insurance collections.",
            ];
        }
        "aging" => {
            filters["as_of"] = json!(asof.to_string());
            let summaries = accounts::grouped(
                c,
                patients.keys().copied().filter(|id| selected(q, *id)),
                asof,
            )?;
            for (id, p) in &patients {
                if !selected(q, *id) {
                    continue;
                }
                let account = &summaries[id];
                let credit = account["unallocated_credits"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| integer(x, "unallocated_cents"))
                    .collect::<ApiResult<Vec<_>>>()?
                    .into_iter()
                    .sum::<i64>();
                if account["balance_cents"] == 0
                    && credit == 0
                    && account["outstanding_charges"]
                        .as_array()
                        .unwrap()
                        .is_empty()
                {
                    continue;
                }
                let mut row = json!({"patient_id":id,"patient_name":p["name"],"phone":p["phone"],"email":p["email"],"balance_cents":account["balance_cents"],"net_due_cents":account["net_due_cents"],"excess_credit_cents":account["excess_credit_cents"],"unallocated_credit_cents":credit});
                for (prefix, source) in [("gross", "aging"), ("net", "net_aging")] {
                    for bucket in [
                        "current_cents",
                        "days_31_60_cents",
                        "days_61_90_cents",
                        "days_91_plus_cents",
                    ] {
                        row[format!("{prefix}_{bucket}")] = account[source][bucket].clone();
                    }
                }
                rows.push(row);
            }
            keys = vec![
                "balance_cents",
                "net_due_cents",
                "excess_credit_cents",
                "unallocated_credit_cents",
                "gross_current_cents",
                "gross_days_31_60_cents",
                "gross_days_61_90_cents",
                "gross_days_91_plus_cents",
                "net_current_cents",
                "net_days_31_60_cents",
                "net_days_61_90_cents",
                "net_days_91_plus_cents",
            ];
            fields = vec![
                ("patient_id", "number"),
                ("patient_name", "string"),
                ("phone", "string"),
                ("email", "string"),
            ];
            notes = vec![
                "Credits offset aging only within each patient; one patient's excess credit never offsets another patient's debt.",
                "As-of values use ledger service dates and effective/reversal dates of allocations.",
            ];
        }
        "recalls" => {
            keys = Vec::new();
            filters["as_of"] = json!(asof.to_string());
            for recall in list(c, "recalls")? {
                let id = integer(&recall, "patient_id")?;
                let due = date(&recall, "due_date")?;
                if !selected(q, id)
                    || recall["status"].as_str().unwrap_or("due") != "due"
                    || due > asof
                {
                    continue;
                }
                let p = patients
                    .get(&id)
                    .ok_or_else(|| bad("Recall patient missing"))?;
                rows.push(json!({"recall_id":recall["id"],"patient_id":id,"patient_name":p["name"],"phone":p["phone"],"email":p["email"],"status":"due","recall_type":recall["kind"],"due_date":due.to_string(),"days_overdue":(asof-due).num_days()}));
            }
            fields = vec![
                ("recall_id", "number"),
                ("patient_id", "number"),
                ("patient_name", "string"),
                ("phone", "string"),
                ("email", "string"),
                ("status", "string"),
                ("recall_type", "string"),
                ("due_date", "date"),
                ("days_overdue", "number"),
            ];
            notes = vec![
                "Current due recalls whose due date is on or before as_of; past workflow status is not reconstructed.",
            ];
        }
        "payment-plans" => {
            if asof != today {
                return Err(bad("Payment plans report supports today's balances only"));
            }
            filters["as_of"] = json!(today.to_string());
            let plan_history = payment_plans::History::load(c)?;
            for plan in list(c, "payment_plans")? {
                let id = integer(&plan, "patient_id")?;
                if !selected(q, id) || plan["status"] != "active" {
                    continue;
                }
                let d = plan_history.details(c, &plan)?;
                let mut row = json!({"plan_id":plan["id"],"patient_id":id,"patient_name":patients.get(&id).map(|p|p["name"].clone()),"title":plan["title"]});
                for key in [
                    "principal_cents",
                    "paid_cents",
                    "remaining_cents",
                    "due_cents",
                    "overdue_cents",
                    "future_cents",
                    "outside_plan_cents",
                    "source_outstanding_cents",
                ] {
                    row[key] = d[key].clone();
                }
                for key in [
                    "interest_cents",
                    "interest_paid_cents",
                    "interest_remaining_cents",
                    "interest_for_review_cents",
                    "future_interest_cap_cents",
                ] {
                    row[key] = json!(d[key].as_i64().unwrap_or_default());
                }
                rows.push(row);
            }
            keys = vec![
                "principal_cents",
                "interest_cents",
                "interest_paid_cents",
                "interest_remaining_cents",
                "interest_for_review_cents",
                "future_interest_cap_cents",
                "paid_cents",
                "remaining_cents",
                "due_cents",
                "overdue_cents",
                "future_cents",
                "outside_plan_cents",
                "source_outstanding_cents",
            ];
            fields = vec![
                ("plan_id", "number"),
                ("patient_id", "number"),
                ("patient_name", "string"),
                ("title", "string"),
            ];
            notes = vec![
                "Active plans on existing charges. Paid, remaining and due amounts include posted interest only.",
                "For-review and future interest are estimates. Outside-plan debt comes from reversed earlier allocations.",
            ];
        }
        _ => return Err(ApiError(StatusCode::NOT_FOUND, "Unknown report".into())),
    }
    let (date_key, id_key) = match name {
        "production" => ("service_date", "ledger_id"),
        "recalls" => ("due_date", "recall_id"),
        "payment-plans" => ("patient_name", "plan_id"),
        _ => ("patient_name", "patient_id"),
    };
    rows.sort_by(|a, b| {
        a[date_key]
            .as_str()
            .unwrap_or("")
            .cmp(b[date_key].as_str().unwrap_or(""))
            .then_with(|| a[id_key].as_i64().cmp(&b[id_key].as_i64()))
    });
    fields.extend(keys.iter().map(|key| (*key, "money")));
    let mut summary = total(&rows, &keys)?;
    if name == "production" {
        for (group, key) in [("daily", "service_date"), ("by_provider", "provider")] {
            let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
            for row in &rows {
                grouped
                    .entry(text(row, key)?.to_string())
                    .or_default()
                    .push(row.clone());
            }
            let mut groups = Vec::new();
            for (label, group_rows) in grouped {
                let mut values = total(&group_rows, &keys)?;
                values[key] = json!(label);
                groups.push(values);
            }
            summary[group] = json!(groups);
        }
    }
    Ok(
        json!({"name":name,"generated_at":Utc::now().to_rfc3339(),"filters":filters,"columns":columns(&fields),"summary":summary,"total_rows":rows.len(),"rows":rows,"offset":offset,"limit":limit,"notes":notes}),
    )
}
fn csv_cell(value: &Value) -> String {
    let raw = match value {
        Value::Null => String::new(),
        Value::String(s) => {
            let dangerous = s
                .chars()
                .take_while(|c| c.is_whitespace())
                .any(|c| matches!(c, '\t' | '\r'))
                || s.trim_start().starts_with(['=', '+', '-', '@']);
            if dangerous {
                format!("'{s}")
            } else {
                s.clone()
            }
        }
        _ => value.to_string(),
    };
    format!("\"{}\"", raw.replace('"', "\"\""))
}
fn csv(report: &Value) -> ApiResult<String> {
    let columns = report["columns"].as_array().unwrap();
    let rows = report["rows"].as_array().unwrap();
    if rows.len() > 10000 {
        return Err(bad("CSV export exceeds 10,000 rows; narrow the filters"));
    }
    let mut lines = vec![
        columns
            .iter()
            .map(|c| csv_cell(&c["label"]))
            .collect::<Vec<_>>()
            .join(","),
    ];
    for row in rows {
        lines.push(
            columns
                .iter()
                .map(|c| csv_cell(&row[c["key"].as_str().unwrap()]))
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    Ok(lines.join("\r\n") + "\r\n")
}
pub(super) async fn run(
    State(db): State<Db>,
    Path(name): Path<String>,
    Query(q): Query<ReportQuery>,
) -> ApiResult<Response> {
    let format = q.format.as_deref().unwrap_or("json");
    if !["json", "csv"].contains(&format) {
        return Err(bad("Format must be json or csv"));
    }
    let c = lock(&db)?;
    let mut report = build(&c, &name, &q)?;
    if format == "csv" {
        return Ok((
            [
                (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=enamel-{name}.csv"),
                ),
                (header::CACHE_CONTROL, "no-store".into()),
            ],
            csv(&report)?,
        )
            .into_response());
    }
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(100);
    report["rows"] = json!(
        report["rows"]
            .as_array()
            .unwrap()
            .iter()
            .skip(offset)
            .take(limit)
            .cloned()
            .collect::<Vec<_>>()
    );
    Ok(Json(report).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn setup() -> (Connection, i64) {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(
            &c,
            "patients",
            json!({"name":"=Spreadsheet","medical_alerts":"private"}),
        ));
        (c, p["id"].as_i64().unwrap())
    }
    fn line(c: &Connection, id: i64, kind: &str, amount: i64) -> Value {
        ok(insert(
            c,
            "ledger",
            json!({"patient_id":id,"kind":kind,"description":"Example, \"quoted\"\nsecond line","amount_cents":amount}),
        ))
    }
    #[tokio::test]
    async fn production_signs_totals_pagination_and_full_csv_reconcile() {
        let (c, id) = setup();
        line(&c, id, "charge", 10000);
        line(&c, id, "adjustment", -500);
        line(&c, id, "payment", 2000);
        let mut ins = line(&c, id, "payment", 3000);
        ins["claim_id"] = json!(123);
        ok(save(&c, "ledger", ins["id"].as_i64().unwrap(), &ins));
        line(&c, id, "refund", 1000);
        let report = ok(build(&c, "production", &ReportQuery::default()));
        assert_eq!(report["total_rows"], 5);
        assert_eq!(report["summary"]["net_production_cents"], 9500);
        assert_eq!(report["summary"]["net_collections_cents"], 4000);
        assert_eq!(report["summary"]["account_change_cents"], 5500);
        assert_eq!(report["summary"]["insurance_payment_cents"], 3000);
        assert_eq!(
            report["summary"]["by_provider"][0]["provider"],
            "Unassigned"
        );
        assert_eq!(report["summary"]["daily"][0]["account_change_cents"], 5500);
        let db = Arc::new(Mutex::new(c));
        let response = ok(run(
            State(db.clone()),
            Path("production".into()),
            Query(ReportQuery {
                limit: Some(1),
                offset: Some(2),
                ..Default::default()
            }),
        )
        .await);
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let page: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(page["rows"].as_array().unwrap().len(), 1);
        assert_eq!(page["summary"]["account_change_cents"], 5500);
        assert_eq!(page["total_rows"], 5);
        let response = ok(run(
            State(db),
            Path("production".into()),
            Query(ReportQuery {
                limit: Some(1),
                offset: Some(2),
                format: Some("csv".into()),
                ..Default::default()
            }),
        )
        .await);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/csv; charset=utf-8"
        );
        let text = String::from_utf8(
            to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert_eq!(text.matches("' =Spreadsheet").count(), 0);
        assert_eq!(text.matches("'=Spreadsheet").count(), 5);
        assert!(text.contains("\"\"quoted\"\""));
    }
    #[test]
    fn legacy_dates_and_explicit_provider_filter() {
        let (c, id) = setup();
        let today = Local::now().date_naive();
        let previous = today - chrono::Duration::days(1);
        let mut legacy = line(&c, id, "charge", 1000);
        legacy.as_object_mut().unwrap().remove("service_date");
        legacy["created_at"] = json!(format!("{previous}T12:00:00Z"));
        legacy["provider"] = json!("Dr A");
        ok(save(&c, "ledger", legacy["id"].as_i64().unwrap(), &legacy));
        let q = ReportQuery {
            date_from: Some(previous.to_string()),
            date_to: Some(previous.to_string()),
            provider: Some("Dr A".into()),
            ..Default::default()
        };
        assert_eq!(
            ok(build(&c, "production", &q))["summary"]["charge_cents"],
            1000
        );
        let q = ReportQuery {
            date_from: Some(today.to_string()),
            date_to: Some(today.to_string()),
            ..Default::default()
        };
        assert_eq!(ok(build(&c, "production", &q))["total_rows"], 0);
    }
    #[test]
    fn aging_never_offsets_different_patients() {
        let (c, id) = setup();
        line(&c, id, "charge", 10000);
        let other = ok(insert(&c, "patients", json!({"name":"Credit"})));
        line(&c, other["id"].as_i64().unwrap(), "payment", 15000);
        let report = ok(build(&c, "aging", &ReportQuery::default()));
        assert_eq!(report["summary"]["balance_cents"], -5000);
        assert_eq!(report["summary"]["net_due_cents"], 10000);
        assert_eq!(report["summary"]["excess_credit_cents"], 15000);
        assert_eq!(report["summary"]["net_current_cents"], 10000);
        assert!(!report.to_string().contains("private"));
    }
    #[test]
    fn csv_protects_text_formulas_but_preserves_signed_numbers() {
        for value in ["=1+1", " +SUM(A1)", "-1", "@formula", "\tdata", " \rdata"] {
            assert!(csv_cell(&json!(value)).starts_with("\"'"));
        }
        assert_eq!(csv_cell(&json!(-500)), "\"-500\"");
        assert_eq!(csv_cell(&json!("a,\"b\"\nc")), "\"a,\"\"b\"\"\nc\"");
    }
    #[test]
    fn invalid_filters_and_csv_export_cap_are_explicit() {
        let (c, _) = setup();
        let future = (Local::now().date_naive() + chrono::Duration::days(1)).to_string();
        for q in [
            ReportQuery {
                limit: Some(0),
                ..Default::default()
            },
            ReportQuery {
                limit: Some(201),
                ..Default::default()
            },
            ReportQuery {
                date_to: Some(future.clone()),
                ..Default::default()
            },
            ReportQuery {
                date_from: Some("2020-01-01".into()),
                ..Default::default()
            },
        ] {
            assert!(build(&c, "production", &q).is_err());
        }
        assert!(
            build(
                &c,
                "aging",
                &ReportQuery {
                    as_of: Some(future),
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert!(
            build(
                &c,
                "recalls",
                &ReportQuery {
                    provider: Some("A".into()),
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert!(
            build(
                &c,
                "payment-plans",
                &ReportQuery {
                    as_of: Some("2020-01-01".into()),
                    ..Default::default()
                }
            )
            .is_err()
        );
        assert!(csv(&json!({"columns":[],"rows":vec![json!({});10001]})).is_err());
    }
    #[tokio::test]
    async fn recall_cutoff_and_active_plan_reports_use_supported_workflows() {
        let (c, id) = setup();
        let today = Local::now().date_naive();
        for (kind, due, status) in [
            ("Due today", today, "due"),
            ("Future", today + chrono::Duration::days(1), "due"),
            ("Disabled", today, "disabled"),
        ] {
            ok(insert(
                &c,
                "recalls",
                json!({"patient_id":id,"kind":kind,"due_date":due.to_string(),"status":status}),
            ));
        }
        let report = ok(build(&c, "recalls", &ReportQuery::default()));
        assert_eq!(report["total_rows"], 1);
        assert_eq!(report["rows"][0]["days_overdue"], 0);
        assert_eq!(report["rows"][0]["recall_type"], "Due today");
        assert!(!ok(csv(&report)).contains("private"));
        let charge = line(&c, id, "charge", 1000);
        let db = Arc::new(Mutex::new(c));
        let (_,Json(plan))=ok(payment_plans::create(State(db.clone()),HeaderMap::new(),Json(json!({"patient_id":id,"title":"Report schedule","charge_ids":[charge["id"]],"first_due_date":(today+chrono::Duration::days(1)).to_string(),"frequency":"monthly","installment_count":2,"down_payment_cents":100}))).await);
        {
            let c = ok(lock(&db));
            let before: i64 = c
                .query_row("SELECT count(*) FROM audit", [], |r| r.get(0))
                .unwrap();
            let report = ok(build(&c, "payment-plans", &ReportQuery::default()));
            assert_eq!(report["summary"]["principal_cents"], 1000);
            assert_eq!(report["summary"]["due_cents"], 100);
            assert_eq!(report["summary"]["future_cents"], 900);
            assert_eq!(report["summary"]["overdue_cents"], 0);
            assert_eq!(
                before,
                c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                    .unwrap()
            );
        }
        let _ = ok(payment_plans::close(
            State(db.clone()),
            Path(plan["id"].as_i64().unwrap()),
            HeaderMap::new(),
            Json(json!({"revision":1,"reason":"End schedule"})),
        )
        .await);
        let c = ok(lock(&db));
        assert_eq!(
            ok(build(&c, "payment-plans", &ReportQuery::default()))["total_rows"],
            0
        );
    }
    #[test]
    fn payer_returns_are_separate_and_subtracted_once_from_collections() {
        let (c, id) = setup();
        let mut payment = line(&c, id, "payment", 10000);
        payment["claim_id"] = json!(123);
        ok(save(
            &c,
            "ledger",
            payment["id"].as_i64().unwrap(),
            &payment,
        ));
        let mut returned = line(&c, id, "refund", 3000);
        returned["claim_id"] = json!(123);
        returned["refund_recipient_type"] = json!("payer");
        ok(save(
            &c,
            "ledger",
            returned["id"].as_i64().unwrap(),
            &returned,
        ));
        let report = ok(build(&c, "production", &ReportQuery::default()));
        assert_eq!(report["summary"]["insurance_payment_cents"], 10000);
        assert_eq!(report["summary"]["refund_cents"], 3000);
        assert_eq!(report["summary"]["insurance_return_cents"], 3000);
        assert_eq!(report["summary"]["net_insurance_collections_cents"], 7000);
        assert_eq!(report["summary"]["net_collections_cents"], 7000);
        assert_eq!(report["summary"]["account_change_cents"], -7000);
    }
}
