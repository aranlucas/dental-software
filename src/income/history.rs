use super::*;
use accounts::{allocation_active, ledger_day};

pub(super) struct History {
    pub(super) through: NaiveDate,
    pub(super) ledger: BTreeMap<i64, Value>,
    pub(super) patients: BTreeMap<i64, Value>,
    pub(super) services: BTreeMap<i64, Value>,
    pub(super) allocations: Vec<Value>,
    pub(super) roots: BTreeMap<i64, i64>,
    pub(super) used: BTreeMap<i64, i64>,
    pub(super) deposited: BTreeMap<i64, NaiveDate>,
}
pub(super) fn indexed(c: &Connection, k: &str) -> ApiResult<BTreeMap<i64, Value>> {
    list(c, k)?
        .into_iter()
        .map(|row| Ok((integer(&row, "id")?, row)))
        .collect()
}
pub(super) fn key(v: &Value, k: &str) -> i64 {
    v[k].as_i64().unwrap_or_default()
}
pub(super) fn origin_missing() -> ApiError {
    conflict("Review the credit transfer chain. The original payment cannot be reconciled.")
}
impl History {
    pub(super) fn load(c: &Connection, through: NaiveDate) -> ApiResult<Self> {
        let patients = indexed(c, "patients")?;
        let services = indexed(c, "procedures")?;
        let mut ledger = BTreeMap::new();
        for line in list(c, "ledger")? {
            if ledger_day(&line)? <= through {
                ledger.insert(integer(&line, "id")?, line);
            }
        }
        let mut deposited = BTreeMap::new();
        for bank in list(c, "deposits")? {
            let day = date(&bank, "day")?;
            if day > through || bank["status"] == "void" && date(&bank, "void_day")? <= through {
                continue;
            }
            for l in bank["lines"].as_array().into_iter().flatten() {
                let id = integer(l, "ledger_id")?;
                if deposited.insert(id, day).is_some() {
                    return Err(conflict("One payment appears in multiple active deposits."));
                }
            }
        }
        let mut used = BTreeMap::new();
        let mut allocations = vec![];
        let mut sources = BTreeMap::new();
        for a in list(c, "allocations")? {
            let credit = integer(&a, "credit_id")?;
            let debit = integer(&a, "charge_id")?;
            if date(&a, "effective_date")? > through
                || !ledger.contains_key(&credit)
                || !ledger.contains_key(&debit)
            {
                continue;
            }
            if allocation_active(&a, through)? {
                let n = integer(&a, "amount_cents")?;
                *used.entry(credit).or_insert(0) += n;
                *used.entry(debit).or_insert(0) += n;
                if a["system_kind"] == "transfer" {
                    sources.insert(integer(&a, "id")?, (credit, debit, n));
                }
            }
            allocations.push(a);
        }
        let mut parents = BTreeMap::new();
        for transfer in list(c, "credit_transfers")? {
            let id = integer(&transfer, "credit_id")?;
            let Some(out) = ledger.get(&id) else {
                continue;
            };
            let (from, debit, n) = *sources
                .get(&integer(&transfer, "allocation_id")?)
                .ok_or_else(origin_missing)?;
            if from >= id
                || debit != integer(&transfer, "debit_id")?
                || from != integer(&transfer["request"], "credit_id")?
                || out["transfer_id"] != ledger[&debit]["transfer_id"]
                || -integer(out, "amount_cents")? != n
                || integer(&ledger[&debit], "amount_cents")? != n
            {
                return Err(origin_missing());
            }
            parents.insert(id, from);
        }
        // Ledger IDs increase with each new posting. Resolve arbitrarily many
        // hops in one pass without following potentially cyclic user input.
        let mut roots = BTreeMap::new();
        for (&id, row) in &ledger {
            if row["kind"] == "payment" {
                roots.insert(id, id);
            } else if row["transfer_id"].is_string() && integer(row, "amount_cents")? < 0 {
                let parent = parents.get(&id).ok_or_else(origin_missing)?;
                if let Some(&root) = roots.get(parent) {
                    roots.insert(id, root);
                }
            }
        }
        Ok(Self {
            through,
            ledger,
            patients,
            services,
            allocations,
            roots,
            used,
            deposited,
        })
    }
    pub(super) fn available(&self, id: i64) -> ApiResult<i64> {
        let left = integer(&self.ledger[&id], "amount_cents")?.abs()
            - self.used.get(&id).copied().unwrap_or(0);
        if left < 0 {
            return Err(conflict("Review the allocations on an over-applied entry."));
        }
        Ok(left)
    }
    pub(super) fn name(&self, id: i64) -> &str {
        self.patients
            .get(&id)
            .and_then(|p| p["name"].as_str())
            .unwrap_or("Unknown patient")
    }
    pub(super) fn charge(&self, line: &Value) -> ApiResult<Value> {
        let pid = integer(line, "patient_id")?;
        let service = self
            .services
            .get(&key(line, "procedure_id"))
            .unwrap_or(&Value::Null);
        let kind = if accounts::opening(line) {
            "opening"
        } else if line["kind"] == "adjustment" {
            "adjustment"
        } else if service.is_object() {
            "procedure"
        } else {
            "other"
        };
        let site = &line["service_location"];
        Ok(
            json!({"patient_id":pid,"patient":self.name(pid),"charge_id":line["id"],"procedure_id":line["procedure_id"],"code":service["code"],"category":kind,
      "service_date":ledger_day(line)?,"provider":line["provider"].as_str().unwrap_or(""),"site_id":site["id"],"site":site["name"]}),
        )
    }
    pub(super) fn source(&self, credit: i64) -> ApiResult<Value> {
        let id = *self.roots.get(&credit).ok_or_else(origin_missing)?;
        let receipt = &self.ledger[&id];
        let source_pid = integer(receipt, "patient_id")?;
        let pid = integer(&self.ledger[&credit], "patient_id")?;
        Ok(
            json!({"credit_id":credit,"patient_id":pid,"patient":self.name(pid),"receipt_id":id,"source_id":source_pid,"source":self.name(source_pid),"receipt_date":ledger_day(receipt)?,
    "deposit_date":self.deposited.get(&id),"method":receipt["payment_method"],"payer":if receipt["claim_id"].is_i64(){"insurance"}else{"patient"},
    "claim_id":receipt["claim_id"],"receipt_provider":receipt["provider"],"receipt_site":receipt["service_location"]["name"],"transferred":id!=credit}),
        )
    }
}
