//! Source attribution, with an independent choice of referral, first care
//! or production dates. Money is always tied to actual procedure charges.
use super::*;
use accounts::{allocation_active, ledger_day};
use history::{History, key};
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/acquisition-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/acquisition-model.js"),
            ),
        )
        .route(
            "/acquisition.js",
            asset(
                "text/javascript",
                include_str!("../../static/acquisition.js"),
            ),
        )
        .route(
            "/acquisition.css",
            asset("text/css", include_str!("../../static/acquisition.css")),
        )
        .route("/api/income/referrals", post(read))
}
#[derive(Default)]
struct Applied {
    patient: i64,
    insurer: i64,
    other: i64,
}
fn funding(h: &History) -> ApiResult<BTreeMap<i64, Applied>> {
    let mut paid: BTreeMap<i64, Applied> = BTreeMap::new();
    for row in &h.allocations {
        if !allocation_active(row, h.through)? {
            continue;
        }
        let part = paid.entry(integer(row, "charge_id")?).or_default();
        let n = integer(row, "amount_cents")?;
        match h.roots.get(&key(row, "credit_id")) {
            Some(id) if h.ledger[id]["claim_id"].is_i64() => part.insurer += n,
            Some(_) => part.patient += n,
            None => part.other += n,
        }
    }
    Ok(paid)
}
/// Include a zero-fee service in first-care dates without inventing a charge.
/// Payments applied to unrelated charges never count as procedure collections.
pub(super) type ByChart = BTreeMap<i64, Vec<(NaiveDate, Value)>>;
pub(super) fn services(h: &History) -> ApiResult<ByChart> {
    let mut charges = BTreeMap::new();
    let mut paid = funding(h)?;
    for charge in h
        .ledger
        .values()
        .filter(|l| l["kind"] == "charge" && l["procedure_id"].is_i64())
    {
        if charges
            .insert(key(charge, "procedure_id"), charge)
            .is_some()
        {
            return Err(conflict(
                "Review duplicate charges on a completed procedure.",
            ));
        }
    }
    let mut visits = ByChart::new();
    for (&id, p) in h
        .services
        .iter()
        .filter(|(_, p)| p["status"] == "completed")
    {
        let pid = integer(p, "patient_id")?;
        let n = integer(p, "fee_cents")?;
        let (day, charge_id, bank, open) = if let Some(ch) = charges.get(&id) {
            if ch["amount_cents"] != n || ch["patient_id"] != pid {
                return Err(conflict(
                    "A completed fee and its ledger charge do not match.",
                ));
            }
            let cid = integer(ch, "id")?;
            (
                ledger_day(ch)?,
                Some(cid),
                paid.remove(&cid).unwrap_or_default(),
                h.available(cid)?,
            )
        } else {
            let date = text(p, "completed_at")?;
            let day = clinical_history::clinical_day(date)
                .ok_or_else(|| bad("Review the completion date."))?;
            if day > h.through {
                continue;
            }
            if n != 0 {
                return Err(conflict(
                    "A completed fee is missing its charge at the selected cutoff.",
                ));
            }
            (day, None, Applied::default(), 0)
        };
        if bank.patient + bank.insurer + bank.other + open != n {
            return Err(conflict(
                "Procedure allocations do not reconcile to the charge.",
            ));
        }
        let site = &p["service_location"];
        let line = json!({"day":day,"procedure_id":id,"charge_id":charge_id,"provider":p["provider"],"code":p["code"],
            "site":site["name"],"site_id":site["id"],"gross_cents":n,"patient_cents":bank.patient,"insurer_cents":bank.insurer,
            "other_cents":bank.other,"open_cents":open});
        visits.entry(pid).or_default().push((day, line));
    }
    for entries in visits.values_mut() {
        entries.sort_by_key(|(day, _)| *day);
    }
    Ok(visits)
}
struct Span {
    start: NaiveDate,
    end: NaiveDate,
    cutoff: NaiveDate,
    basis: String,
}
impl Span {
    fn parse(v: &Value) -> ApiResult<Self> {
        object(v, &["from", "through", "as_of", "basis"])?;
        choice(v, "basis", &["referrals", "first", "services"])?;
        let start = past_day(v, "from")?;
        let end = past_day(v, "through")?;
        let cutoff = past_day(v, "as_of")?;
        if start > end || end > cutoff {
            return Err(bad(
                "Use an ordered date range ending by the account cutoff.",
            ));
        }
        Ok(Self {
            start,
            end,
            cutoff,
            basis: text(v, "basis")?.to_owned(),
        })
    }
    fn contains(&self, day: NaiveDate) -> bool {
        day >= self.start && day <= self.end
    }
}
fn report(c: &Connection, span: Span) -> ApiResult<Value> {
    let h = History::load(c, span.cutoff)?;
    let mut care = services(&h)?;
    let directory = sources::latest(c)?;
    let links = sources::assignments(c)?;
    let mut results = vec![];
    for &pid in h.patients.keys() {
        let procedures = care.remove(&pid).unwrap_or_default();
        let first = procedures.first().map(|(d, _)| *d);
        let assignment = links.get(&pid).filter(|r| r["status"] == "active");
        let referred = assignment.map(|g| date(g, "referred_on")).transpose()?;
        let by_referral = span.basis == "referrals";
        if (by_referral && !referred.is_some_and(|day| span.contains(day)))
            || (span.basis == "first" && !first.is_some_and(|day| span.contains(day)))
        {
            continue;
        }
        let mut selected = vec![];
        let mut early = vec![];
        for (day, row) in procedures {
            if by_referral {
                if referred.is_some_and(|d| d <= day) {
                    selected.push(row);
                }
            } else if span.contains(day) {
                let point = if span.basis == "first" {
                    first.unwrap_or(day)
                } else {
                    day
                };
                if referred.is_some_and(|d| d <= point) {
                    selected.push(row);
                } else {
                    early.push(row);
                }
            }
        }
        // Services preceding a recorded referral remain visibly unattributed.
        // For first-care cohorts the source is fixed at the first service.
        for (linked, rows) in [(true, selected), (false, early)] {
            if rows.is_empty() && (!by_referral || !linked) {
                continue;
            }
            let identity = if linked {
                let assignment =
                    assignment.ok_or_else(|| conflict("Review the patient source."))?;
                let id = integer(assignment, "source_id")?;
                let r = directory
                    .get(&id)
                    .ok_or_else(|| conflict("Review the directory entry."))?;
                json!({"id":id,"name":r["name"],"kind":r["kind"],"active":r["active"],"organization":r["organization"],
                       "assigned_version":assignment["source_version_id"],"referred_on":referred})
            } else {
                Value::Null
            };
            results.push(json!({"patient_id":pid,"patient":h.name(pid),"first_day":first,"source":identity,"services":rows}));
        }
    }
    Ok(
        json!({"from":span.start,"through":span.end,"as_of":span.cutoff,"basis":span.basis,"rows":results}),
    )
}
async fn read(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    let span = Span::parse(&v)?;
    let c = lock(&db)?;
    Ok(Json(report(&c, span)?))
}
