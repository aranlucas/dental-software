//! Staff route slips include only explicitly selected sections and fresh
//! patient / visit matches. No preparation notes are printed or sent.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/preparation/slips", post(render))
        .route(
            "/route-slips.js",
            asset(
                "text/javascript",
                include_str!("../../static/route-slips.js"),
            ),
        )
        .route(
            "/route-slips.css",
            asset("text/css", include_str!("../../static/route-slips.css")),
        )
}
struct Options<'a> {
    sections: BTreeSet<&'a str>,
    day: NaiveDate,
    selected: BTreeMap<i64, &'a Value>,
}
impl<'a> Options<'a> {
    fn parse(role: &str, v: &'a Value) -> ApiResult<Self> {
        object(v, &["day", "selected", "sections", "digest"])?;
        let day = canonical_day(text(v, "day")?)?;
        let mut selected = BTreeMap::new();
        for item in v["selected"]
            .as_array()
            .filter(|items| (1..=50).contains(&items.len()))
            .ok_or_else(|| bad("Choose 1 to 50 active visits."))?
        {
            object(item, &["id", "patient_id", "start"])?;
            if selected.insert(integer(item, "id")?, item).is_some() {
                return Err(bad("Select a visit only once."));
            }
            integer(item, "patient_id")?;
            text(item, "start")?;
        }
        let mut sections = BTreeSet::new();
        for s in v["sections"]
            .as_array()
            .ok_or_else(|| bad("Select sections for the slips."))?
        {
            let section = s.as_str().ok_or_else(|| bad("Select a section."))?;
            let allowed = match section {
                "contact" | "next" | "preparation" => true,
                "services" | "planned" | "alerts" => can_view(role, "care"),
                "account" | "insurance" => can_view(role, "account"),
                _ => return Err(bad("Unknown routing section.")),
            };
            if !allowed {
                return Err(ApiError(
                    StatusCode::FORBIDDEN,
                    "This routing section is unavailable for your role.".into(),
                ));
            }
            if !sections.insert(section) {
                return Err(bad("A section is repeated."));
            }
        }
        Ok(Self {
            sections,
            selected,
            day,
        })
    }
    fn has(&self, key: &str) -> bool {
        self.sections.contains(key)
    }
}

#[derive(Default)]
struct Patient {
    visits: Vec<Value>,
    recalls: Vec<Value>,
    services: Vec<Value>,
    balance: i64,
    enrollments: Vec<Value>,
}
fn treatment(p: &Value) -> Value {
    json!({"id":p["id"],"code":p["code"],"tooth":p["tooth"],"surfaces":p["surfaces"],"description":p["description"],"status":p["status"],"provider":p["provider"]})
}
fn upcoming(a: &Value) -> bool {
    active(a) && a["status"] != "completed"
}
impl Patient {
    fn services(&self, a: &Value, copy: &mut Value, options: &Options) -> ApiResult<()> {
        if options.has("services") {
            let mut services = vec![];
            for id in a["procedure_ids"].as_array().into_iter().flatten() {
                let p = self
                    .services
                    .iter()
                    .find(|s| s["id"] == *id)
                    .ok_or_else(|| conflict("Check the patient and attached services first."))?;
                services.push(treatment(p));
            }
            copy["services"] = json!(services);
        }
        if options.has("planned") {
            let booked: BTreeSet<i64> = self
                .visits
                .iter()
                .filter(|v| active(v))
                .flat_map(|v| {
                    v["procedure_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_i64)
                })
                .collect();
            copy["planned"] = json!(
                self.services
                    .iter()
                    .filter(
                        |s| matches!(s["status"].as_str(), Some("planned" | "accepted"))
                            && !booked.contains(&s["id"].as_i64().unwrap_or_default())
                    )
                    .map(treatment)
                    .collect::<Vec<_>>()
            );
        }
        Ok(())
    }
    fn summary(
        &self,
        c: &Connection,
        a: &Value,
        p: &Value,
        step: &Value,
        options: &Options,
    ) -> ApiResult<Value> {
        let location = office::visit_site(c, a)?;
        let mut out = json!({"id":a["id"],"start":a["start"],"end":a["end"],"provider":a["provider"],"operatory":a["operatory"],
    "location":location.as_ref().map(|s|&s["name"]),"name":p["name"],"patient_id":p["id"],"dob":p["dob"],"visit_type":a["visit_type"]["name"],"confirmation":a["confirmation"],
    "status":a["status"],"arrived":a["arrived_at"].is_string(),"seated":a["seated_at"].is_string()});
        if options.has("contact") {
            let missed = self
                .visits
                .iter()
                .filter(|v| v["status"] == "broken" && v["start"].as_str() < a["start"].as_str())
                .count();
            out["contact"] = json!({"phone":p["phone"],"mobile":p["mobile_phone"],"email":p["email"],"language":p["language"],"preferred_name":p["preferred_name"],"missed":missed});
        }
        if options.has("next") {
            let mut next = self
                .visits
                .iter()
                .filter(|v| {
                    v["id"] != a["id"] && upcoming(v) && v["start"].as_str() >= a["end"].as_str()
                })
                .collect::<Vec<_>>();
            next.sort_by_key(|v| v["start"].as_str());
            out["next"] = json!({"visit":next.first().map(|v|json!({"start":v["start"],"provider":v["provider"],"operatory":v["operatory"]})),
       "recalls":self.recalls.iter().filter(|r|matches!(r["status"].as_str(),Some("due"|"scheduled"))).map(|r|json!({"kind":r["kind"],"due_date":r["due_date"],"status":r["status"]})).collect::<Vec<_>>()});
        }
        if options.has("preparation") {
            out["checks"]=json!(step["steps"].as_array().into_iter().flatten().map(|s|json!({"label":s["label"],"area":s["area"],"status":s["status"],"warning":s["warning"],"due_on":s["due_on"]})).collect::<Vec<_>>());
        }
        if options.has("alerts") {
            out["alerts"] = p["medical_alerts"].clone();
        }
        if options.has("account") {
            let guarantor = if let Some(id) = p["guarantor_id"].as_i64() {
                record(c, "patients", id)?["name"].clone()
            } else {
                p["name"].clone()
            };
            out["account"] = json!({"guarantor":guarantor,"balance_cents":self.balance});
        }
        if options.has("insurance") {
            out["insurance"] = json!(self.enrollments);
        }
        self.services(a, &mut out, options)?;
        Ok(out)
    }
}
fn stale() -> ApiError {
    conflict("The patient, visit or selected information changed. Prepare the routing slips again.")
}
fn sheets(c: &Connection, role: &str, o: &Options) -> ApiResult<Value> {
    let visits = list(c, "appointments")?;
    let mut list_for_day = Vec::new();
    let mut patients = BTreeMap::<i64, Patient>::new();
    for a in &visits {
        let Some(input) = o.selected.get(&integer(a, "id")?) else {
            continue;
        };
        if a["patient_id"] != input["patient_id"]
            || a["start"] != input["start"]
            || !upcoming(a)
            || timestamp(a, "start")?.date() != o.day
        {
            return Err(stale());
        }
        let mut entry = a.clone();
        defaults("appointments", &mut entry);
        list_for_day.push(entry);
        patients.entry(integer(a, "patient_id")?).or_default();
    }
    if o.selected.len() != list_for_day.len() {
        return Err(stale());
    }
    list_for_day.sort_by(|a, b| {
        a["start"]
            .as_str()
            .cmp(&b["start"].as_str())
            .then(a["id"].as_i64().cmp(&b["id"].as_i64()))
    });
    for a in visits {
        if let Some(p) = patients.get_mut(&integer(&a, "patient_id")?) {
            p.visits.push(a);
        }
    }
    if o.has("next") {
        for r in list(c, "recalls")? {
            if let Some(p) = patients.get_mut(&integer(&r, "patient_id")?) {
                p.recalls.push(r);
            }
        }
    }
    if o.has("services") || o.has("planned") {
        for s in list(c, "procedures")? {
            if let Some(p) = patients.get_mut(&integer(&s, "patient_id")?) {
                p.services.push(s);
            }
        }
    }
    if o.has("account") {
        for l in list(c, "ledger")? {
            if let Some(p) = patients.get_mut(&integer(&l, "patient_id")?) {
                p.balance = p
                    .balance
                    .checked_add(integer(&l, "amount_cents")?)
                    .ok_or_else(|| bad("Review the account balance."))?;
            }
        }
    }
    if o.has("insurance") {
        for e in list(c, "enrollments")? {
            let Some(p) = patients.get_mut(&integer(&e, "patient_id")?) else {
                continue;
            };
            if date(&e, "effective_date")? > o.day
                || e["end_date"]
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && s < o.day.to_string().as_str())
            {
                continue;
            }
            let plan = record(c, "insurance_plans", integer(&e, "plan_id")?)?;
            p.enrollments.push(json!({"carrier":plan["carrier"],"plan":plan["plan_name"],"priority":e["priority"]}));
        }
        for p in patients.values_mut() {
            p.enrollments.sort_by_key(|e| e["priority"].as_i64());
        }
    }
    let preparation = if o.has("preparation") {
        board::for_day(c, o.day, role)?
    } else {
        vec![]
    };
    let mut records = vec![];
    for a in list_for_day {
        let pid = integer(&a, "patient_id")?;
        let patient = record(c, "patients", pid)?;
        let step = preparation
            .iter()
            .find(|v| v["id"] == a["id"])
            .unwrap_or(&Value::Null);
        records.push(patients[&pid].summary(c, &a, &patient, step, o)?);
    }
    let practice = office::portal_contact(c)?;
    Ok(json!({"day":o.day,"practice":practice["name"],"copies":records}))
}
async fn render(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let role = auth::current_actor().ok_or_else(denied)?.role;
    let opts = Options::parse(&role, &v)?;
    let mut db = lock(&db)?;
    let tx = db.transaction()?;
    let mut result = sheets(&tx, &role, &opts)?;
    let digest = sha256_hex(&json!([auth::actor_snapshot(), result, opts.sections]).to_string());
    let check = !v["digest"].is_null();
    if check && v["digest"] != digest {
        return Err(stale());
    }
    for id in opts.selected.keys() {
        audit(
            &tx,
            if check {
                "check_route_slip"
            } else {
                "preview_route_slip"
            },
            "appointments",
            *id,
        )?;
    }
    tx.commit()?;
    if check {
        return Ok(Json(json!({"digest":digest})));
    }
    result["digest"] = json!(digest);
    Ok(Json(result))
}
