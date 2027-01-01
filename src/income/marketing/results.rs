//! Attribute a chart once using its earliest registered inquiry across all
//! dates. The displayed period only filters after attribution is settled.
use super::*;
use history::{History, indexed, key};
use std::collections::BTreeSet;

struct Visits {
    prior: BTreeMap<i64, NaiveDate>,
    booked: BTreeMap<i64, (NaiveDate, i64, bool)>,
}
impl Visits {
    fn load(
        c: &Connection,
        registrations: &BTreeMap<i64, Value>,
        today: NaiveDate,
    ) -> ApiResult<Self> {
        let mut links = registrations
            .iter()
            .map(|(id, r)| (*id, r["appointment_id"].as_i64()))
            .collect::<BTreeMap<_, _>>();
        for event in list(c, prospects::tracking::EVENT)? {
            let reg = integer(&event, "registration_id")?;
            links.insert(reg, event["appointment_id"].as_i64());
        }
        let mut prior = BTreeMap::<i64, NaiveDate>::new();
        let all = indexed(c, "appointments")?;
        for a in all.values().filter(|a| a["status"] == "completed") {
            let day = timestamp(a, "start")?.date();
            prior
                .entry(integer(a, "patient_id")?)
                .and_modify(|x| *x = (*x).min(day))
                .or_insert(day);
        }
        let mut booked = BTreeMap::new();
        for (id, appointment) in links {
            let Some(appt) = appointment else { continue };
            let a = all
                .get(&appt)
                .ok_or_else(|| conflict("Check the linked first appointment."))?;
            let reg = registrations
                .get(&id)
                .ok_or_else(|| conflict("Check the inquiry registration."))?;
            let pid = integer(reg, "patient_id")?;
            if a["patient_id"] != pid {
                return Err(conflict("A first visit points to a different chart."));
            }
            if !matches!(
                a["status"].as_str(),
                Some("scheduled" | "arrived" | "seated" | "completed")
            ) {
                continue;
            }
            let day = timestamp(a, "start")?.date();
            let seen = a["status"] == "completed" && day <= today;
            let entry = (day, appt, seen);
            booked
                .entry(pid)
                .and_modify(|prev: &mut (NaiveDate, i64, bool)| {
                    if (!seen, day, appt) < (!prev.2, prev.0, prev.1) {
                        *prev = entry
                    }
                })
                .or_insert(entry);
        }
        Ok(Self { prior, booked })
    }
}
fn leads(
    c: &Connection,
    start: NaiveDate,
    end: NaiveDate,
    days: i64,
    today: NaiveDate,
) -> ApiResult<Vec<Value>> {
    let registrations = indexed(c, prospects::MATCH)?;
    let visits = Visits::load(c, &registrations, today)?;
    let h = History::load(c, today)?;
    let procedures = acquisition::services(&h)?;
    let mut credited = BTreeSet::new();
    let mut list = list(c, prospects::INQUIRY)?;
    list.sort_by(|a, b| {
        (a["received_on"].as_str(), key(a, "id")).cmp(&(b["received_on"].as_str(), key(b, "id")))
    });
    let mut rows = vec![];
    for lead in list {
        let day = date(&lead, "received_on")?;
        let id = integer(&lead, "id")?;
        let found = if let Some(reg) = lead["registration_id"].as_i64() {
            let registration = registrations
                .get(&reg)
                .ok_or_else(|| conflict("Review the inquiry registration."))?;
            if registration["inquiry_id"] != id {
                return Err(conflict("An inquiry has a different registration."));
            }
            Some(integer(registration, "patient_id")?)
        } else {
            None
        };
        let unique = found.is_some_and(|pid| credited.insert(pid));
        if !(start..=end).contains(&day) {
            continue;
        }
        let source = &lead["details"]["source"];
        let mut row = json!({"id":id,"received_on":day,"channel":lead["channel"],"source_id":source["id"],
   "patient_id":found,"status":"unregistered","handled":lead["events"].as_array().into_iter().flatten().any(|e|e["action"]=="contacted"),
   "services":[]});
        if let Some(pid) = found {
            let services = procedures.get(&pid).map(Vec::as_slice).unwrap_or_default();
            let prior = visits.prior.get(&pid).is_some_and(|d| *d < day)
                || services.first().is_some_and(|s| s.0 < day);
            let last = day
                .checked_add_signed(chrono::Duration::days(days - 1))
                .ok_or_else(|| bad("Check the attribution date."))?;
            row["through"] = json!(last);
            let reason = if !unique {
                "duplicate"
            } else if prior {
                "prior"
            } else if let Some(&(date, appt, seen)) = visits.booked.get(&pid) {
                row["visit_day"] = json!(date);
                row["appointment_id"] = json!(appt);
                if date < day || date > last {
                    "outside"
                } else if seen {
                    row["services"] = json!(
                        services
                            .iter()
                            .filter(|(d, _)| *d >= date && *d <= last)
                            .map(|(_, line)| line)
                            .collect::<Vec<_>>()
                    );
                    "seen"
                } else {
                    "booked"
                }
            } else {
                "waiting"
            };
            row["status"] = json!(reason);
        }
        rows.push(row);
    }
    Ok(rows)
}
pub(super) async fn read(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["from", "through", "days"])?;
    let start = past_day(&v, "from")?;
    let end = past_day(&v, "through")?;
    let days = integer(&v, "days")?;
    if start > end || (end - start).num_days() > 731 || !matches!(days, 30 | 60 | 90 | 180 | 365) {
        return Err(bad(
            "Use up to two years and choose a supported 30–365 day observation window.",
        ));
    }
    let today = Local::now().date_naive();
    let c = lock(&db)?;
    let rows = leads(&c, start, end, days, today)?;
    let sources=sources::latest(&c)?.into_iter().map(|(id,s)|json!({"id":id,"kind":s["kind"],"name":if s["kind"]=="patient"{"Patient referral"}else{s["name"].as_str().unwrap_or_default()}})).collect::<Vec<_>>();
    let costs = latest(&c)?
        .into_values()
        .filter(|r| r["void"] != true)
        .map(|r| Ok((date(&r, "day")?, r)))
        .collect::<ApiResult<Vec<_>>>()?
        .into_iter()
        .filter(|(d, _)| *d >= start && *d <= end)
        .map(|(_, r)| r)
        .collect::<Vec<_>>();
    let months = budgets(&c)?
        .into_iter()
        .filter(|((_, day), _)| {
            *day <= end && day.format("%Y-%m").to_string() >= start.format("%Y-%m").to_string()
        })
        .map(|(_, r)| r)
        .collect::<Vec<_>>();
    audit(&c, "marketing_results", SPEND, 0)?;
    Ok(Json(
        json!({"from":start,"through":end,"today":today,"days":days,"leads":rows,"sources":sources,"spend":costs,"budgets":months}),
    ))
}
