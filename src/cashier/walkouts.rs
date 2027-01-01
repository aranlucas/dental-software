//! Patient-facing visit receipts use a positive list of safe fields.
//! Never publish raw ledger descriptions, notes, family transfer reasons,
//! card references, collection events or a different member's balance.
use super::*;
use workflow::{check_revision, create, transition};
pub(super) const KIND: &str = "walkouts";
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/walkouts.js",
            asset("text/javascript", include_str!("../../static/walkouts.js")),
        )
        .route(
            "/walkouts.css",
            asset("text/css", include_str!("../../static/walkouts.css")),
        )
        .route("/api/cashier/walkouts/preview", post(preview))
        .route("/api/cashier/walkouts/save", post(issue))
        .route("/api/cashier/walkouts/{id}", get(copy))
        .route("/api/cashier/walkouts/{id}/withdraw", post(withdraw))
}
#[derive(Default, serde::Serialize)]
struct Amounts {
    prior: i64,
    charges: i64,
    patient_payments: i64,
    insurance_payments: i64,
    adjustments: i64,
    refunds: i64,
    balance: i64,
}
impl Amounts {
    fn add(&mut self, other: &Self) {
        self.prior += other.prior;
        self.charges += other.charges;
        self.patient_payments += other.patient_payments;
        self.insurance_payments += other.insurance_payments;
        self.adjustments += other.adjustments;
        self.refunds += other.refunds;
        self.balance += other.balance;
    }
    fn line(&mut self, l: &Value, amount: i64) -> ApiResult<&'static str> {
        self.balance += amount;
        let label = match text(l, "kind")? {
            "charge" => {
                self.charges += amount;
                "Charge"
            }
            "payment" if l["claim_id"].is_i64() => {
                self.insurance_payments -= amount;
                "Insurance payment"
            }
            "payment" => {
                self.patient_payments -= amount;
                "Patient payment"
            }
            "refund" => {
                self.refunds += amount;
                if l["claim_id"].is_i64() {
                    "Return to plan"
                } else {
                    "Refund"
                }
            }
            "opening" => {
                self.adjustments += amount;
                "Opening balance"
            }
            "adjustment" => {
                self.adjustments += amount;
                if l["transfer_id"].is_string() {
                    "Credit transfer"
                } else if accounts::opening(l) {
                    "Opening balance adjustment"
                } else {
                    "Adjustment"
                }
            }
            _ => return Err(bad("Review this account before printing a visit receipt.")),
        };
        Ok(label)
    }
}
fn treatment(p: &Value) -> Value {
    json!({"code":p["code"],"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"provider":p["provider"]})
}
fn visit(c: &Connection, pid: i64) -> ApiResult<Value> {
    let now = Local::now().naive_local();
    let visits = list(c, "appointments")?;
    let next = visits
        .iter()
        .filter(|a| {
            a["patient_id"] == pid
                && active(a)
                && a["status"] != "completed"
                && timestamp(a, "start").is_ok_and(|s| s > now)
        })
        .min_by_key(|a| a["start"].as_str());
    if let Some(a) = next {
        let office = office::public_site(c, a)?;
        Ok(
            json!({"start":a["start"],"end":a["end"],"provider":a["provider"],"site":office["name"],"address":office["address"],"phone":office["phone"]}),
        )
    } else {
        Ok(Value::Null)
    }
}
fn member(
    c: &Connection,
    p: &Value,
    day: NaiveDate,
    show_next: bool,
    totals: &mut Amounts,
) -> ApiResult<Value> {
    let pid = integer(p, "id")?;
    let mut amount = Amounts::default();
    let mut entries = vec![];
    for l in list(c, "ledger")?
        .into_iter()
        .filter(|l| l["patient_id"] == pid)
    {
        let service = accounts::ledger_day(&l)?;
        if service > day {
            continue;
        }
        let n = integer(&l, "amount_cents")?;
        if service < day {
            amount.prior += n;
            amount.balance += n;
            continue;
        }
        let description = amount.line(&l, n)?;
        let mut line = json!({"label":description,"amount_cents":n});
        if l["kind"] == "charge"
            && let Some(id) = l["procedure_id"].as_i64()
        {
            let proc = on_patient(c, pid, "procedures", id)?;
            if proc["status"] != "completed" {
                return Err(conflict(
                    "A charge has no completed procedure. Check the account.",
                ));
            }
            line["treatment"] = treatment(&proc);
        }
        if matches!(l["kind"].as_str(), Some("payment" | "refund"))
            && l["payment_method"]
                .as_str()
                .is_some_and(|m| METHODS.contains(&m))
        {
            line["method"] = l["payment_method"].clone();
        }
        entries.push(line);
    }
    for p in list(c, "procedures")?.iter().filter(|x| {
        x["patient_id"] == pid
            && x["status"] == "completed"
            && x["fee_cents"] == 0
            && x["completed_at"]
                .as_str()
                .and_then(clinical_history::clinical_day)
                == Some(day)
    }) {
        entries.push(json!({"label":"No charge","treatment":treatment(p),"amount_cents":0}));
    }
    totals.add(&amount);
    let appointment = if show_next {
        visit(c, pid)?
    } else {
        Value::Null
    };
    Ok(
        json!({"patient_id":pid,"name":p["name"],"amounts":amount,"entries":entries,"appointment":appointment}),
    )
}
fn recipients(c: &Connection, v: &Value) -> ApiResult<Vec<Value>> {
    let pid = integer(v, "patient_id")?;
    let selected = v["members"]
        .as_array()
        .filter(|a| !a.is_empty() && a.len() <= 30)
        .ok_or_else(|| bad("Select the current patient and up to 29 family members."))?;
    let head = integer(v, "guarantor_id")?;
    household(c, head, head)?;
    let mut seen = BTreeSet::new();
    let history = list(c, "collection_events")?;
    let mut group = vec![];
    for member in selected {
        let id = member
            .as_i64()
            .ok_or_else(|| bad("Check the patient selection."))?;
        if !seen.insert(id) {
            return Err(bad("Select each member once."));
        }
        let p = household(c, id, head)?;
        if latest(&history, id).is_some_and(|x| x["hold"] == true) {
            return Err(conflict(
                "A selected account is on statement hold. Check Collections.",
            ));
        }
        group.push(p);
    }
    if !seen.contains(&pid) {
        return Err(bad("Include the current patient."));
    }
    Ok(group)
}
fn review(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "patient_id",
            "guarantor_id",
            "members",
            "day",
            "show_next",
            "show_balance",
            "message",
        ],
    )?;
    let day = workflow::past_day(v, "day")?;
    let show_next = v["show_next"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to include upcoming appointments."))?;
    let show_balance = v["show_balance"]
        .as_bool()
        .ok_or_else(|| bad("Choose whether to include balances."))?;
    let message = optional(v, "message")?;
    if message.chars().count() > 700 {
        return Err(bad("Use up to 700 characters for the patient message."));
    }
    let group = recipients(c, v)?;
    let mut totals = Amounts::default();
    let mut members = vec![];
    for p in group {
        let mut result = member(c, &p, day, show_next, &mut totals)?;
        if !show_balance {
            result["amounts"]["prior"] = Value::Null;
            result["amounts"]["balance"] = Value::Null;
        }
        members.push(result);
    }
    if members.iter().all(|m| m["entries"] == json!([])) {
        return Err(bad("No selected service or account activity for this day."));
    }
    let mut output = json!({"day":day,"members":members,"amounts":totals,"show_next":show_next,"show_balance":show_balance,"message":message,"printed_as_of":Local::now().date_naive()});
    if !show_balance {
        output["amounts"]["prior"] = Value::Null;
        output["amounts"]["balance"] = Value::Null;
    }
    Ok(output)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    let result = review(&c, &v)?;
    Ok(Json(
        json!({"snapshot":result,"digest":sha256_hex(&result.to_string())}),
    ))
}
async fn issue(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["request_id", "selection", "digest", "confirm"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, KIND, &v)?;
    if let Some(item) = prior {
        can_copy(&tx, &item)?;
        return Ok(Json(item));
    }
    let s = &v["selection"];
    let snapshot = review(&tx, s)?;
    if v["digest"] != sha256_hex(&snapshot.to_string()) {
        return Err(conflict(
            "A balance, appointment or statement detail changed. Check a new preview.",
        ));
    }
    let saved = create(
        &tx,
        KIND,
        json!({"patient_id":s["patient_id"],"selection":s,"snapshot":snapshot,"digest":v["digest"],"request_id":v["request_id"],
    "fingerprint":fingerprint,"status":"saved","events":[]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
fn can_copy(c: &Connection, item: &Value) -> ApiResult<()> {
    if item["status"] != "saved" || item["digest"] != sha256_hex(&item["snapshot"].to_string()) {
        return Err(conflict("This walkout cannot be reprinted."));
    }
    let people = recipients(c, &item["selection"])?;
    for (i, p) in people.iter().enumerate() {
        let member = &item["snapshot"]["members"][i];
        if member["patient_id"] != p["id"] || member["name"] != p["name"] {
            return Err(conflict(
                "A patient name changed. Verify the recipient and prepare a new walkout.",
            ));
        }
    }
    Ok(())
}
async fn copy(State(db): State<Db>, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let item = record(&c, KIND, id)?;
    can_copy(&c, &item)?;
    audit(&c, "walkout_copy", KIND, id)?;
    Ok(Json(
        json!({"id":id,"snapshot":item["snapshot"],"created_at":item["created_at"]}),
    ))
}
async fn withdraw(
    State(db): State<Db>,
    Path(id): Path<i64>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "revision", "reason", "confirm"])?;
    if v["confirm"] != true {
        return Err(bad("Confirm withdrawal of this walkout."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let mut old = on_patient(&tx, integer(&v, "patient_id")?, KIND, id)?;
    check_revision(&old, &v)?;
    if old["status"] != "saved" {
        return Err(conflict("This walkout has already been withdrawn."));
    }
    transition(
        &tx,
        KIND,
        &mut old,
        json!({"status":"withdrawn","note":text(&v,"reason")?}),
    )?;
    tx.commit()?;
    Ok(Json(old))
}
/// Authorize one personal copy, independently from the current account balance.
/// A family printout cannot be converted to a single-patient portal document.
pub(crate) fn release(c: &Connection, pid: i64, v: &Value) -> ApiResult<Value> {
    if v["walkout_id"].is_null() {
        return Ok(Value::Null);
    }
    let id = integer(v, "walkout_id")?;
    let item = on_patient(c, pid, KIND, id)?;
    if item["selection"]["members"] != json!([pid]) {
        return Err(bad(
            "Only a personal visit statement can be shared through this pass.",
        ));
    }
    can_copy(c, &item)?;
    audit(c, "walkout_released", KIND, id)?;
    Ok(json!({"id":id,"digest":item["digest"]}))
}
pub(crate) fn view(c: &Connection, pid: i64, scope: &Value) -> ApiResult<Value> {
    let Some(id) = scope["id"].as_i64() else {
        return Ok(Value::Null);
    };
    let item = on_patient(c, pid, KIND, id)?;
    let s = &item["snapshot"];
    if item["digest"] != scope["digest"]
        || item["selection"]["members"] != json!([pid])
        || can_copy(c, &item).is_err()
    {
        return Ok(Value::Null);
    }
    let m = &s["members"][0];
    Ok(
        json!({"id":id,"day":s["day"],"prepared":s["printed_as_of"],"entries":m["entries"],
        "prior":m["amounts"]["prior"],"balance":m["amounts"]["balance"],"message":s["message"],"next":m["appointment"]}),
    )
}
