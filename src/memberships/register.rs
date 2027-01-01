//! Practice register. Price and usage belong to individual members.
//! Billing totals belong to the responsible person and are counted once.
use super::*;
use workflow::on_patient;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/member-register.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-register.js"),
            ),
        )
        .route(
            "/member-model.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-model.js"),
            ),
        )
        .route("/api/memberships/register", get(register))
        .route("/api/memberships/preference", post(preference))
}
#[derive(Default)]
struct Register {
    terms: Vec<Value>,
    latest: BTreeMap<i64, NaiveDate>,
    patients: BTreeMap<i64, Value>,
    offices: BTreeMap<i64, Value>,
    sites: BTreeMap<i64, Value>,
    definitions: BTreeMap<i64, Value>,
    editions: BTreeMap<String, Value>,
    preferences: BTreeMap<i64, Value>,
    pay: BTreeMap<i64, Value>,
    offers: BTreeMap<i64, Vec<Value>>,
    holds: BTreeMap<i64, bool>,
    covered: BTreeMap<i64, Vec<Value>>,
    benefits: BTreeMap<i64, Vec<Value>>,
    corrected: BTreeSet<i64>,
}
impl Register {
    fn load(c: &Connection, today: NaiveDate) -> ApiResult<Self> {
        let mut out = Self {
            terms: list(c, TERM)?,
            ..Self::default()
        };
        for t in out.terms.iter().filter(|t| t["status"] != "void") {
            let day = date(t, "start")?;
            let slot = out.latest.entry(integer(t, "patient_id")?).or_insert(day);
            *slot = (*slot).max(day);
        }
        let plans = payment_plans::History::load(c)?;
        for kind in [
            "patients",
            "office_sites",
            PLAN,
            PREF,
            "collection_events",
            "patient_sites",
            "enrollments",
            USE,
            RETURN,
            OFFER,
        ] {
            for x in list(c, kind)? {
                let id = integer(&x, "id")?;
                match kind {
                    "patients" => {
                        out.patients.insert(id, x);
                    }
                    "office_sites" => {
                        out.offices.insert(id, x);
                    }
                    PLAN => {
                        out.editions
                            .insert(text(&x["definition"], "code")?.into(), x.clone());
                        out.definitions.insert(id, x);
                    }
                    PREF => {
                        out.preferences.insert(integer(&x, "term_id")?, x);
                    }
                    "patient_sites" => {
                        if date(&x, "effective")? <= today {
                            out.sites.insert(integer(&x, "patient_id")?, x);
                        }
                    }
                    "collection_events" => {
                        out.holds
                            .insert(integer(&x, "patient_id")?, x["hold"] == true);
                    }
                    "enrollments" => out
                        .covered
                        .entry(integer(&x, "patient_id")?)
                        .or_default()
                        .push(x),
                    USE => out
                        .benefits
                        .entry(integer(&x, "term_id")?)
                        .or_default()
                        .push(x),
                    RETURN => {
                        out.corrected.insert(integer(&x, "use_id")?);
                    }
                    OFFER => {
                        if matches!(x["status"].as_str(), Some("offered" | "signed"))
                            && date(&x["snapshot"], "valid_through")? >= today
                        {
                            for m in x["snapshot"]["household"]["members"]
                                .as_array()
                                .into_iter()
                                .flatten()
                            {
                                out.offers.entry(integer(m,"id")?).or_default().push(json!({"id":id,"status":x["status"],"start":x["snapshot"]["start"],"through":x["snapshot"]["through"]}));
                            }
                        }
                    }
                    _ => unreachable!(),
                }
            }
        }
        for x in list(c, SIGNUP)? {
            let p = record(c, "payment_plans", integer(&x, "payment_plan_id")?)?;
            let d = plans.details(c, &p)?;
            let charge_id = integer(&x, "charge_id")?;
            let balance = integer(&x, "price_cents")? - plans.used(charge_id);
            let due = if p["status"] == "active" {
                integer(&d, "due_cents")?
            } else {
                0
            };
            let late = if p["status"] == "active" {
                integer(&d, "overdue_cents")?
            } else {
                0
            };
            let status = if balance == 0 {
                "settled"
            } else if p["status"] != "active" {
                "closed"
            } else if late > 0 {
                "overdue"
            } else if due > 0 {
                "due"
            } else {
                "current"
            };
            out.pay.insert(integer(&x,"id")?,json!({"payer_id":x["patient_id"],"signup_id":x["id"],"charge_id":charge_id,"payment_plan_id":p["id"],"cycle":if p["installment_count"]==1{"once"}else{"monthly"},"price_cents":x["price_cents"],"due_cents":due,"late_cents":late,"balance_cents":balance,"status":status}));
        }
        Ok(out)
    }
    fn row(&self, t: &Value, today: NaiveDate) -> ApiResult<Value> {
        let id = integer(t, "id")?;
        let pid = integer(t, "patient_id")?;
        let p = self
            .patients
            .get(&pid)
            .ok_or_else(|| conflict("Missing member."))?;
        let bill = self
            .pay
            .get(&integer(t, "signup_id")?)
            .ok_or_else(|| conflict("Missing agreement."))?;
        let payer = integer(bill, "payer_id")?;
        let signer = self
            .patients
            .get(&payer)
            .ok_or_else(|| conflict("Missing responsible person."))?;
        let def = self
            .definitions
            .get(&integer(t, "plan_id")?)
            .ok_or_else(|| conflict("Missing membership edition."))?;
        let site = self
            .sites
            .get(&pid)
            .and_then(|l| l["site_id"].as_i64())
            .and_then(|i| self.offices.get(&i));
        let pref = self.preferences.get(&id);
        let stop = pref.is_some_and(|v| v["preference"] == "stop");
        let hold = [pid, payer]
            .iter()
            .any(|k| self.holds.get(k) == Some(&true))
            || p["status"] != "active"
            || signer["status"] != "active"
            || p["guarantor_id"].as_i64().unwrap_or(pid) != payer;
        let end = date(t, "through")?;
        let start = date(t, "start")?;
        let state = match t["status"].as_str() {
            Some("void") => "void",
            Some("ended") => "ended",
            _ if today > end => "expired",
            _ if today < start => "upcoming",
            _ => "current",
        };
        let renewal_start = end
            .succ_opt()
            .ok_or_else(|| bad("Invalid renewal."))?
            .max(today);
        let next = self
            .editions
            .get(text(&def["definition"], "code")?)
            .filter(|p| p["status"] == "published");
        let renewal_end = if let Some(n) = next {
            agreements::through(renewal_start, integer(&n["definition"], "months")? as u32)?
        } else {
            renewal_start
        };
        let mut insurance = false;
        for enrollment in self.covered.get(&pid).into_iter().flatten() {
            if date(enrollment, "effective_date")? <= renewal_end
                && (enrollment["end_date"].as_str().unwrap_or("").is_empty()
                    || date(enrollment, "end_date")? >= renewal_start)
            {
                insurance = true;
                break;
            }
        }
        let pending = self.offers.get(&pid).into_iter().flatten().find(|f| {
            f["start"]
                .as_str()
                .is_some_and(|s| s > t["through"].as_str().unwrap_or(""))
        });
        let renewed = self.latest.get(&pid).is_some_and(|s| *s > end);
        let renewal = if t["status"] != "enrolled" {
            "closed"
        } else if renewed {
            "renewed"
        } else if stop {
            "stop"
        } else if pending.is_some() {
            "pending"
        } else if hold {
            "hold"
        } else if next.is_none() {
            "retired"
        } else if insurance {
            "insurance"
        } else if renewal_start > today + chrono::Duration::days(90) {
            "later"
        } else {
            "ready"
        };
        let mut saved = 0;
        let mut discounted = 0;
        let mut services = 0;
        let mut original = 0;
        for u in self.benefits.get(&id).into_iter().flatten() {
            services += 1;
            original += integer(&u["line"], "fee_cents")?;
            let amount = integer(u, "discount_cents")?;
            if !self.corrected.contains(&integer(u, "id")?) && amount > 0 {
                saved += amount;
                discounted += 1;
            }
        }
        Ok(
            json!({"id":id,"patient_id":pid,"member":p["name"],"office":site.map(|s|&s["name"]),"office_id":site.map(|s|&s["id"]),"code":def["definition"]["code"],"name":def["definition"]["name"],"edition":def["edition"],"status":state,"start":t["start"],"through":t["through"],"end_on":t["ended_on"],"days_left":(end-today).num_days(),"offer_id":t["offer_id"],
   "bill":bill,"signer":signer["name"],"hold":hold,"stop":stop,"preference_id":pref.map(|r|&r["id"]),"renewal":renewal,"renewal_start":renewal_start,"next_plan_id":next.map(|n|&n["id"]),"pending":pending,
   "price_cents":if state=="void"{0}else{integer(t,"price_cents")?},"saved_cents":saved,"original_cents":original,"services":services,"discounted":discounted}),
        )
    }
}
async fn register(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let today = Local::now().date_naive();
    let reg = Register::load(&c, today)?;
    let output = reg
        .terms
        .iter()
        .map(|t| reg.row(t, today))
        .collect::<ApiResult<Vec<_>>>()?;
    audit(&c, "review_memberships", TERM, 0)?;
    Ok(Json(json!({"today":today,"rows":output})))
}
pub(super) fn renewal(c: &Connection, v: &Value) -> ApiResult<()> {
    if v["renewal_of"].is_null() {
        return Ok(());
    }
    let pid = integer(v, "patient_id")?;
    let term = on_patient(c, pid, TERM, integer(v, "renewal_of")?)?;
    let before = record(c, PLAN, integer(&term, "plan_id")?)?;
    let next = record(c, PLAN, integer(v, "plan_id")?)?;
    if term["status"] != "enrolled"
        || date(v, "start")? <= date(&term, "through")?
        || before["definition"]["code"] != next["definition"]["code"]
    {
        return Err(conflict(
            "Review the previous term, next plan version and renewal date.",
        ));
    }
    if list(c, PREF)?
        .iter()
        .rev()
        .find(|x| x["term_id"] == term["id"])
        .is_some_and(|x| x["preference"] == "stop")
    {
        return Err(conflict("Renewal review was stopped for this term."));
    }
    if list(c, TERM)?.iter().any(|t| {
        t["patient_id"] == pid
            && t["status"] != "void"
            && t["start"].as_str() > term["through"].as_str()
    }) {
        return Err(conflict("Review the later membership before renewing."));
    }
    Ok(())
}
async fn preference(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "term_id",
            "prior_id",
            "preference",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    choice(&v, "preference", &["review", "stop"])?;
    let reason = text(&v, "reason")?;
    if reason.len() > 1000 {
        return Err(bad("Use a brief reason for this change."));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, PREF, &v)?;
    if let Some(p) = prior {
        return Ok(Json(p));
    }
    let t = on_patient(
        &tx,
        integer(&v, "patient_id")?,
        TERM,
        integer(&v, "term_id")?,
    )?;
    let previous = list(&tx, PREF)?
        .into_iter()
        .rev()
        .find(|p| p["term_id"] == t["id"]);
    if t["status"] != "enrolled"
        || v["prior_id"]
            != previous
                .as_ref()
                .map(|p| p["id"].clone())
                .unwrap_or_default()
        || v["preference"]
            == previous
                .as_ref()
                .map(|p| p["preference"].clone())
                .unwrap_or_else(|| json!("review"))
    {
        return Err(conflict("Review the current term and renewal preference."));
    }
    let saved = create(
        &tx,
        PREF,
        json!({"patient_id":t["patient_id"],"term_id":t["id"],"prior_id":v["prior_id"],"preference":v["preference"],"reason":reason,"fingerprint":fp,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
