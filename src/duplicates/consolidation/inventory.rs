//! Preview direct chart contents and unresolved work without returning any
//! clinical note, file payload, authorization or ledger line to the client.
use super::*;
type Blocking = BTreeMap<&'static str, usize>;
type Review = (&'static str, i64);
#[derive(Default)]
struct Inventory {
    counts: BTreeMap<String, usize>,
    blockers: Blocking,
    stamps: Vec<String>,
    deferred: BTreeMap<Review, bool>,
    files: BTreeSet<i64>,
    reviewed: BTreeSet<i64>,
    total: i64,
}
impl Inventory {
    fn block(&mut self, key: &'static str) {
        *self.blockers.entry(key).or_default() += 1;
    }
    fn evidence(&mut self, k: &str, r: &Value, today: &str) -> ApiResult<()> {
        let status = r["status"].as_str().unwrap_or("");
        let stage = r["stage"].as_str().unwrap_or("");
        let id = integer(r, "id")?;
        *self.counts.entry(k.to_owned()).or_default() += 1;
        match k {
            "ledger" => {
                self.total = self
                    .total
                    .checked_add(integer(r, "amount_cents")?)
                    .ok_or_else(|| bad("Account total out of range."))?;
            }
            "appointments" if !matches!(status, "completed" | "broken" | "cancelled") => {
                self.block("Open appointments")
            }
            "appointment_queue" if matches!(status, "planned" | "unscheduled") => {
                self.block("Unscheduled visits")
            }
            "procedures" if matches!(status, "planned" | "accepted") => {
                self.block("Open treatment")
            }
            "recalls" if matches!(status, "scheduled" | "due") => self.block("Active recalls"),
            "claims" if !matches!(status, "received" | "void") => self.block("Unsettled claims"),
            "enrollments"
                if r["end_date"]
                    .as_str()
                    .is_none_or(|d| d.is_empty() || d >= today) =>
            {
                self.block("Current or future insurance")
            }
            "payment_plans" if status == "active" => self.block("Open payment plans"),
            payment_requests::KIND if matches!(status, "offered" | "reported") => {
                self.block("Pending payment requests")
            }
            financing::OFFER if matches!(status, "offered" | "signed") => {
                self.block("Outstanding financing offers")
            }
            memberships::TERM
                if status == "enrolled" && r["through"].as_str().is_some_and(|s| s >= today) =>
            {
                self.block("Current or future membership terms")
            }
            "tasks" if status != "done" => self.block("Open tasks"),
            "patient_forms" if status == "draft" && r.get("consent").is_some() => {
                self.block("Unsigned procedure consents")
            }
            "note_drafts" if status == "draft" => self.block("Unfinished notes"),
            "referrals" if !matches!(status, "closed" | "cancelled" | "declined") => {
                self.block("Open referrals")
            }
            "lab_cases" if !matches!(status, "delivered" | "cancelled") => {
                self.block("Open laboratory cases")
            }
            "contact_intakes" | "health_intakes" if status == "pending" => {
                self.block("Pending intake changes")
            }
            pathology::CASE if !matches!(stage, "closed" | "cancelled") => {
                self.block("Open pathology cases")
            }
            endo::CASE if !matches!(stage, "closed" | "void") => {
                self.block("Open endodontic cases")
            }
            surgery::CASE if !matches!(stage, "cancelled" | "signed") => {
                self.block("Unfinished surgery cases")
            }
            uploads::UPLOAD => {
                self.files.insert(id);
            }
            uploads::REVIEW => {
                self.reviewed.insert(integer(r, "upload_id")?);
            }
            surgery::FOLLOW => {
                self.deferred.insert(
                    ("Surgical follow-up", integer(r, "case_id")?),
                    r["action"] != "close",
                );
            }
            "rx_drafts" => {
                if let Some(prev) = r["prior_draft_id"].as_i64() {
                    self.deferred.remove(&("Prescription drafts", prev));
                }
                if status == "draft" {
                    self.deferred.insert(("Prescription drafts", id), true);
                }
            }
            "rx_history" => {
                if let Some(prev) = r["draft_id"].as_i64() {
                    self.deferred.remove(&("Prescription drafts", prev));
                }
            }
            callbacks::ENTRY => {
                self.deferred.insert(
                    ("Visit follow-up", integer(r, "appointment_id")?),
                    r["closed"] != true,
                );
            }
            tissue::TRACK => {
                self.deferred.insert(
                    (
                        "Soft tissue follow-up",
                        r["thread_id"].as_i64().unwrap_or(id),
                    ),
                    status == "open",
                );
            }
            _ => {}
        }
        Ok(())
    }
}
pub(super) fn read(
    c: &Connection,
    source: &Value,
    primary: &Value,
    restore: bool,
) -> ApiResult<Value> {
    let pid = integer(source, "id")?;
    let today = Local::now().date_naive();
    let day = today.to_string();
    let mut out = Inventory::default();
    let mut stmt=c.prepare("SELECT kind,data FROM records WHERE json_extract(data,'$.patient_id')=? AND kind<>? ORDER BY id")?;
    for row in stmt.query_map(params![pid, FILE], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
    })? {
        let (k, data) = row?;
        out.stamps.push(sha256_hex(&data));
        let row: Value =
            serde_json::from_str(&data).map_err(|_| bad("An archived record is invalid."))?;
        out.evidence(&k, &row, &day)?;
    }
    for ((key, _), pending) in std::mem::take(&mut out.deferred) {
        if pending {
            out.block(key);
        }
    }
    if out.counts.contains_key(screenings::EXAM) {
        let records = patient_records(c, screenings::EXAM, pid)?;
        let reviews = screenings::open_reviews(&records);
        if reviews > 0 {
            out.blockers.insert("Screening follow-up", reviews);
        }
    }
    let outstanding = out.files.difference(&out.reviewed).count();
    if outstanding > 0 {
        out.blockers
            .insert("Patient uploads awaiting review", outstanding);
    }
    let summary = accounts::summary(c, pid, today)?;
    if out.total != 0 || summary["balance_cents"] != 0 {
        out.block("Nonzero account balance");
    }
    if ["outstanding_charges", "unallocated_credits"]
        .iter()
        .any(|k| summary[k].as_array().is_some_and(|v| !v.is_empty()))
    {
        out.block("Unresolved charges or credits");
    }
    if source["guarantor_id"].is_i64() {
        out.block("Separate this chart from its guarantor first");
    }
    if links(c)?.values().any(|x| *x == pid) {
        out.block("This chart already holds a linked duplicate");
    }
    for other in list(c, "patients")? {
        if other["guarantor_id"] == pid {
            out.block("Family members billed to this guarantor");
        }
    }
    if primary["status"] != "active" {
        out.block("The preferred chart must be active");
    }
    if !matches!(
        source["status"].as_str(),
        Some("active" | "inactive" | "prospective")
    ) {
        out.block("Choose a chart that has not been archived or marked deceased");
    }
    if restore {
        out.blockers.clear();
    }
    Ok(
        json!({"blockers":out.blockers.into_iter().map(|(reason,count)|json!({"reason":reason,"count":count})).collect::<Vec<_>>(),"as_of":day,"balance_cents":summary["balance_cents"],"total_cents":out.total,"counts":out.counts,"evidence":sha256_hex(&out.stamps.concat())}),
    )
}
