//! Reconcile the portion due against posted service charges before allowing
//! combined billing. Estimates and future principal do not change the ledger.
use super::*;
use register::add;

pub(super) struct Sources {
    plans: payment_plans::History,
    benefits: benefits::balance::History,
    claims: BTreeMap<i64, Vec<Value>>,
    active: BTreeMap<i64, Vec<Value>>,
}
impl Sources {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let mut claims: BTreeMap<i64, Vec<Value>> = BTreeMap::new();
        for claim in list(c, "claims")? {
            if !matches!(claim["status"].as_str(), Some("received" | "void")) {
                claims
                    .entry(integer(&claim, "patient_id")?)
                    .or_default()
                    .push(claim);
            }
        }
        let mut active: BTreeMap<i64, Vec<Value>> = BTreeMap::new();
        for plan in list(c, "payment_plans")? {
            if plan["status"] == "active" {
                active
                    .entry(integer(&plan, "patient_id")?)
                    .or_default()
                    .push(plan);
            }
        }
        Ok(Self {
            plans: payment_plans::History::load(c)?,
            benefits: benefits::balance::History::load(c)?,
            claims,
            active,
        })
    }
    pub(super) fn reconcile(
        &self,
        c: &Connection,
        p: &Value,
        account: &Value,
    ) -> ApiResult<Option<Value>> {
        let pid = integer(p, "id")?;
        if !self.claims.contains_key(&pid) && !self.active.contains_key(&pid) {
            return Ok(None);
        }
        let mut output =
            json!({"claim":self.claims.contains_key(&pid),"plan":self.active.contains_key(&pid)});
        match self.portion(c, p, account, pid) {
            Ok(part) => output["amounts"] = part,
            Err(ApiError(status, reason)) if status.is_client_error() => {
                output["issue"] = json!(reason);
            }
            Err(e) => return Err(e),
        }
        Ok(Some(output))
    }
    fn portion(&self, c: &Connection, p: &Value, account: &Value, pid: i64) -> ApiResult<Value> {
        let open = integer(account, "net_due_cents")?;
        let mut sources = BTreeSet::new();
        let mut pending = 0;
        let mut later = 0;
        let mut plan_due = 0;
        let mut missed = 0usize;
        let mut plan_ids = Vec::new();
        let mut claim_ids = Vec::new();
        let head = p["guarantor_id"].as_i64().unwrap_or(pid);
        let unpaid = account["outstanding_charges"]
            .as_array()
            .ok_or_else(|| bad("Review open charges."))?;
        if open > 0
            && account["unallocated_credits"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
        {
            return Err(conflict(
                "Apply available credits to charges before calculating the amount due.",
            ));
        }
        for plan in self.active.get(&pid).into_iter().flatten() {
            if plan["guarantor_at_start"] != head {
                return Err(conflict("Review the payment plan's responsible party."));
            }
            let d = self.plans.details(c, plan)?;
            if d["interest_for_review_cents"].as_i64().unwrap_or(0) > 0 {
                return Err(conflict(
                    "Review pending installment interest before billing.",
                ));
            }
            missed += d["schedule"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|v| v["overdue"] == true)
                .count();
            let future = integer(&d, "future_cents")?;
            let due = integer(&d, "due_cents")?;
            let mut checked = 0;
            for charge in d["charges"].as_array().into_iter().flatten() {
                let id = integer(charge, "id")?;
                let left = integer(charge, "remaining_cents")?;
                if left == 0 {
                    continue;
                }
                let balance = unpaid
                    .iter()
                    .find(|r| r["id"] == id)
                    .and_then(|r| r["outstanding_cents"].as_i64())
                    .unwrap_or(0);
                if left > balance || !sources.insert(id) {
                    return Err(conflict(
                        "A payment plan charge has changed or overlaps another source.",
                    ));
                }
                checked = add(checked, left)?;
            }
            if checked != add(future, due)? {
                return Err(conflict("Review plan charges against the schedule."));
            }
            later = add(later, future)?;
            plan_due = add(plan_due, due)?;
            plan_ids.push(json!([
                plan["id"],
                plan["revision"],
                due,
                future,
                d["interest_remaining_cents"]
            ]));
        }
        for claim in self.claims.get(&pid).into_iter().flatten() {
            if claim["status"] != "submitted" {
                return Err(conflict(
                    "Resolve drafts and unsubmitted claims before estimating the household portion.",
                ));
            }
            let enrollment =
                workflow::on_patient(c, pid, "enrollments", integer(claim, "enrollment_id")?)?;
            let b = self
                .benefits
                .summary(c, &enrollment, date(claim, "service_date")?)?;
            let r = b["claims"]
                .as_array()
                .and_then(|rows| {
                    rows.iter()
                        .find(|r| r["id"] == claim["id"] && r["pending"] == true)
                })
                .ok_or_else(|| {
                    conflict("Review the carrier and benefit period for the open claim.")
                })?;
            if r["changed_subscriber"] == true
                || !r["reserve_id"].is_i64()
                || r["enrollment_id"] != claim["enrollment_id"]
            {
                return Err(conflict(
                    "Check the subscriber and enter an estimate for each pending claim in Benefit balances.",
                ));
            }
            let estimate = integer(r, "used_cents")?;
            let mut limit = 0;
            for service in claim["procedure_ids"].as_array().into_iter().flatten() {
                for charge in unpaid
                    .iter()
                    .filter(|l| l["kind"] == "charge" && l["procedure_id"] == *service)
                {
                    if !sources.insert(integer(charge, "id")?) {
                        return Err(conflict(
                            "A service appears on more than one open claim or payment plan.",
                        ));
                    }
                    limit = add(limit, integer(charge, "outstanding_cents")?)?;
                }
            }
            if estimate > limit || estimate < 0 {
                return Err(conflict(
                    "An insurance estimate exceeds the unpaid service charges.",
                ));
            }
            pending = add(pending, estimate)?;
            claim_ids.push(json!([claim["id"], r["reserve_id"], estimate]));
        }
        let reserved = add(later, pending)?;
        if add(reserved, plan_due)? > open {
            return Err(conflict(
                "Reconcile the scheduled payments and expected insurance with the open balance.",
            ));
        }
        Ok(
            json!({"missed":missed,"future_cents":later,"pending_cents":pending,"installments_due_cents":plan_due,
         "request_cents":open-reserved,"evidence":sha256_hex(&json!([plan_ids,claim_ids]).to_string())}),
        )
    }
}
