//! A reported payment remains unverified until a billing user confirms a
//! matching ledger entry or checks a receipt against independent evidence.
use super::*;
use std::collections::BTreeMap;

struct Review {
    request: Value,
    summary: Value,
    checkout: Option<(Value, Value)>,
}
fn existing(c: &Connection, request: &Value, payment_id: i64) -> ApiResult<i64> {
    let pid = integer(request, "patient_id")?;
    let s = &request["snapshot"];
    let amount = integer(s, "amount_cents")?;
    let line = on_patient(c, pid, "ledger", payment_id)?;
    if line["kind"] != "payment"
        || line["claim_id"].is_i64()
        || integer(&line, "amount_cents")? != -amount
        || accounts::ledger_day(&line)? != date(request, "reported_on")?
        || payment_id <= s["latest_entry"].as_i64().unwrap_or(0)
        || list(c, "refunds")?
            .iter()
            .any(|r| r["payment_id"] == payment_id)
        || list(c, RESULT)?
            .iter()
            .any(|r| r["payment_id"] == payment_id)
        || list(c, "payment_plan_payments")?
            .iter()
            .any(|r| r["payment_id"] == payment_id)
    {
        return Err(conflict(
            "Review the payment date, amount, source, prior matches and any refunds.",
        ));
    }
    let mut limits = BTreeMap::new();
    for item in s["allocations"]
        .as_array()
        .ok_or_else(|| bad("Review the requested charges."))?
    {
        limits.insert(integer(item, "charge_id")?, integer(item, "amount_cents")?);
    }
    let mut applied = 0;
    for a in list(c, "allocations")?
        .iter()
        .filter(|a| a["credit_id"] == payment_id && a["status"] != "reversed")
    {
        let cents = integer(a, "amount_cents")?;
        let limit = limits.entry(integer(a, "charge_id")?).or_default();
        if *limit < cents {
            return Err(conflict(
                "The payment already covers charges outside this request.",
            ));
        }
        *limit -= cents;
        applied += cents;
    }
    Ok(applied)
}
fn prepare_match(c: &Connection, v: &Value) -> ApiResult<Review> {
    object(
        v,
        &[
            "id",
            "patient_id",
            "revision",
            "mode",
            "payment_id",
            "reference",
            "method",
        ],
    )?;
    let pid = integer(v, "patient_id")?;
    let id = integer(v, "id")?;
    let r = on_patient(c, pid, KIND, id)?;
    check_revision(&r, v)?;
    let s = &r["snapshot"];
    if r["status"] != "reported" || s["identity"] != personal(c, pid)? {
        return Err(conflict(
            "Verify the open report and responsible patient first.",
        ));
    }
    let amount = integer(s, "amount_cents")?;
    let mut summary = json!({"id":id,"revision":r["revision"],"patient_id":pid,"purpose":s["purpose"],"reported_on":r["reported_on"],"amount_cents":amount,"mode":v["mode"]});
    let checkout = match text(v, "mode")? {
        "link" => {
            if !v["reference"].is_null() || !v["method"].is_null() {
                return Err(bad("Use only the existing ledger entry."));
            }
            let payment_id = integer(v, "payment_id")?;
            let applied = existing(c, &r, payment_id)?;
            summary["payment_id"] = json!(payment_id);
            summary["unallocated_cents"] = json!(amount - applied);
            summary["posted_cents"] = json!(0);
            None
        }
        "post" => {
            if !v["payment_id"].is_null() {
                return Err(bad("Choose one payment source."));
            }
            if prepare(c, &r["selection"])? != *s {
                return Err(conflict(
                    "The account or visit changed. Check for an existing payment before continuing.",
                ));
            }
            choice(v, "method", &["card", "eft", "check"])?;
            let reference = installments::reference_code(v, "reference")?;
            if list(c, "family_receipts")?.iter().any(|r| {
                r["review"]["reference"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&reference))
            }) || list(c, installments::ENTRY)?
                .iter()
                .any(|r| r["reference"] == reference)
            {
                return Err(conflict(
                    "Review the receipt that already uses this reference.",
                ));
            }
            let deposit = s["purpose"] == "deposit";
            let q = json!({"request_id":format!("request-{id}-{}",text(&r,"digest")?),"guarantor_id":pid,"paid_by":record(c,"patients",pid)?["name"],
        "method":v["method"],"reference":reference,"received_on":r["reported_on"],"amount_cents":amount,
        "splits":[{"patient_id":pid,"amount_cents":amount,"mode":if deposit{"unallocated"}else{"manual"},"allocations":s["allocations"]}]});
            if cashier::previous(c, "family_receipts", &q)?.is_some() {
                return Err(conflict("Review this payment in Checkout."));
            }
            let quote = cashier::quote(c, &q)?;
            summary["method"] = q["method"].clone();
            summary["reference"] = q["reference"].clone();
            summary["posted_cents"] = json!(amount);
            summary["unallocated_cents"] = quote["unallocated_cents"].clone();
            summary["allocations"] = s["allocations"].clone();
            summary["balance_after_cents"] = quote["splits"][0]["balance_after_cents"].clone();
            Some((q, quote))
        }
        _ => {
            return Err(bad(
                "Choose an existing payment or verified outside receipt.",
            ));
        }
    };
    Ok(Review {
        request: r,
        summary,
        checkout,
    })
}
pub(super) async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let result = prepare_match(&c, &v)?;
    audit(&c, "review_payment_match", KIND, integer(&v, "id")?)?;
    Ok(Json(
        json!({"review":result.summary,"digest":sha256_hex(&result.summary.to_string())}),
    ))
}
pub(super) async fn post_result(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["selection", "digest", "request_id", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, RESULT, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let Review {
        mut request,
        summary,
        checkout,
    } = prepare_match(&tx, &v["selection"])?;
    if text(&v, "digest")? != sha256_hex(&summary.to_string()) {
        return Err(conflict("Review the payment match again."));
    }
    let (payment, receipt) = if let Some((q, quote)) = checkout {
        let receipt = cashier::record_reviewed(&tx, &q, &quote)?;
        (
            receipt["entries"][0]["payment_id"].clone(),
            receipt["id"].clone(),
        )
    } else {
        (summary["payment_id"].clone(), Value::Null)
    };
    let result = create(
        &tx,
        RESULT,
        json!({"patient_id":request["patient_id"],"payment_request_id":request["id"],"appointment_id":request["snapshot"]["appointment_id"],
   "summary":summary,"payment_id":payment,"family_receipt_id":receipt,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    request["result_id"] = result["id"].clone();
    transition(
        &tx,
        KIND,
        &mut request,
        json!({"status":"recorded","result_id":result["id"]}),
    )?;
    tx.commit()?;
    Ok(Json(result))
}
