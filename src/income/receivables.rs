//! Explain the change in assigned and unassigned receivables between two
//! ledger cutoffs. Each allocation is a pair of movements. Payments affect
//! a provider only when applied to one of their charges.
use super::*;
use accounts::{ledger_day, opening};
use history::{History, key};

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/provider-ar-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/provider-ar-model.js"),
            ),
        )
        .route(
            "/provider-ar.js",
            asset(
                "text/javascript",
                include_str!("../../static/provider-ar.js"),
            ),
        )
        .route(
            "/provider-ar.css",
            asset("text/css", include_str!("../../static/provider-ar.css")),
        )
        .route("/api/income/receivables", post(read))
}
async fn read(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["from", "through"])?;
    let from = past_day(&v, "from")?;
    let through = past_day(&v, "through")?;
    if from > through {
        return Err(bad("Select dates in order."));
    }
    let c = lock(&db)?;
    let output = build(&c, from, through)?;
    audit(&c, "provider_receivables", "ledger", 0)?;
    Ok(Json(output))
}
#[derive(Default)]
struct Changes {
    opening: i64,
    gross: i64,
    adjustments: i64,
    patient: i64,
    insurance: i64,
    other: i64,
    events: Vec<Value>,
}
impl Changes {
    fn closing(&self) -> i64 {
        self.opening + self.gross + self.adjustments - self.patient - self.insurance + self.other
    }
    fn apply(&mut self, category: &str, n: i64) {
        match category {
            "gross" => self.gross += n,
            "adjustment" => self.adjustments += n,
            "patient" => self.patient -= n,
            "insurance" => self.insurance -= n,
            _ => self.other += n,
        }
    }
}
fn offset(h: &History, id: i64) -> &'static str {
    if let Some(root) = h.roots.get(&id) {
        if h.ledger[root]["claim_id"].is_i64() {
            "insurance"
        } else {
            "patient"
        }
    } else if opening(&h.ledger[&id]) || h.ledger[&id]["transfer_id"].is_string() {
        "carry"
    } else {
        "adjustment"
    }
}
fn technical(v: &Value) -> bool {
    v["kind"] == "refund" || v["transfer_id"].is_string()
}
fn classify(line: &Value, amount: i64) -> &'static str {
    if amount < 0 {
        "credit"
    } else if technical(line) {
        "settlement"
    } else if opening(line) {
        "carry"
    } else if line["kind"] == "adjustment" {
        "adjustment"
    } else {
        "gross"
    }
}
fn entries(h: &History, from: NaiveDate) -> ApiResult<BTreeMap<i64, Changes>> {
    let mut by_id = BTreeMap::<i64, Changes>::new();
    for (&id, line) in &h.ledger {
        let n = integer(line, "amount_cents")?;
        let dt = ledger_day(line)?;
        let cat = classify(line, n);
        let mut row = Changes::default();
        if dt < from {
            row.opening = n;
        } else {
            row.apply(cat, n);
            row.events
                .push(json!({"day":dt,"kind":"posted","category":cat,"change_cents":n}));
        }
        by_id.insert(id, row);
    }
    for a in &h.allocations {
        let cid = integer(a, "credit_id")?;
        let debit = integer(a, "charge_id")?;
        let amount = integer(a, "amount_cents")?;
        let category = if technical(&h.ledger[&debit]) {
            "settlement"
        } else {
            offset(h, cid)
        };
        let mut events = vec![(date(a, "effective_date")?, amount, "applied")];
        if a["status"] == "reversed" {
            let reversed = date(a, "reversed_date")?;
            if reversed <= h.through {
                events.push((reversed, -amount, "released"));
            }
        }
        for (day, n, kind) in events {
            for (id, peer, change, cat) in [(cid, debit, n, "credit"), (debit, cid, -n, category)] {
                let r = by_id
                    .get_mut(&id)
                    .ok_or_else(|| conflict("An allocation points outside this ledger."))?;
                if day < from {
                    r.opening += change;
                } else {
                    r.apply(cat, change);
                    r.events.push(json!({"day":day,"kind":kind,"category":cat,"change_cents":change,"allocation_id":a["id"],"counterpart_id":peer,"receipt_id":h.roots.get(&cid)}));
                }
            }
        }
    }
    Ok(by_id)
}
fn build(c: &Connection, from: NaiveDate, through: NaiveDate) -> ApiResult<Value> {
    let h = History::load(c, through)?;
    let mut rows = Vec::new();
    let mut ledger_open = 0;
    let mut ledger_close = 0;
    let mut reported_open = 0;
    let mut reported_close = 0;
    let mut aging = [0; 4];
    let mut credits = 0;
    for (id, mut movement) in entries(&h, from)? {
        let line = &h.ledger[&id];
        let n = integer(line, "amount_cents")?;
        let dt = ledger_day(line)?;
        if dt < from {
            ledger_open += n;
        }
        ledger_close += n;
        let end = h.available(id)? * n.signum();
        if end != movement.closing() {
            return Err(conflict(
                "A receivable does not reconcile to its allocations.",
            ));
        }
        if movement.opening == 0
            && end == 0
            && (movement.events.is_empty() || n > 0 && technical(line))
        {
            continue;
        }
        reported_open += movement.opening;
        reported_close += end;
        let age_day = if opening(line) {
            date(line, "aging_date")?
        } else {
            dt
        };
        let days = (through - age_day).num_days();
        let bucket = match days {
            0..=30 => 0,
            31..=60 => 1,
            61..=90 => 2,
            _ => 3,
        };
        if n > 0 {
            aging[bucket] += end;
        } else {
            credits -= end;
        }
        let pid = integer(line, "patient_id")?;
        let site = &line["service_location"];
        let proc_id = key(line, "procedure_id");
        let code = h
            .services
            .get(&proc_id)
            .and_then(|p| p["code"].as_str())
            .unwrap_or("");
        let class = if n < 0 {
            offset(&h, id)
        } else {
            classify(line, n)
        };
        movement
            .events
            .sort_by(|a, b| a["day"].as_str().cmp(&b["day"].as_str()));
        rows.push(json!({"id":id,"patient_id":pid,"patient":h.name(pid),"day":dt,"original_cents":n,
            "age_day":age_day,"age":days,"bucket":bucket,"credit":n<0,"category":class,"code":code,
            "provider":if n<0{""}else{line["provider"].as_str().unwrap_or("")},
            "site_id":site["id"],"site":site["name"],"receipt_id":h.roots.get(&id),
            "opening_cents":movement.opening,"gross_cents":movement.gross,"adjustment_cents":movement.adjustments,
            "patient_cents":movement.patient,"insurance_cents":movement.insurance,"other_cents":movement.other,
            "closing_cents":end,"events":movement.events}));
    }
    Ok(
        json!({"from":from,"through":through,"opening_cents":ledger_open,"closing_cents":ledger_close,"aging":aging,"credit_cents":credits,
        "opening_difference_cents":reported_open-ledger_open,"closing_difference_cents":reported_close-ledger_close,"rows":rows}),
    )
}
