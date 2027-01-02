//! A clock-in owns its work location until clock-out, including breaks.
//! Privileged office reports aggregate by site ID, never by a matching
//! free-text location. Unassigned historic records stay unassigned.
use super::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn resolve(c: &Connection, v: &Value) -> ApiResult<Value> {
    let chosen = &v["workplace"];
    if chosen.is_null() {
        return Ok(Value::Null);
    }
    let s = office::picker::check_site(c, chosen)?;
    Ok(json!({"id":s["id"],"revision":s["revision"],"name":s["name"],"code":s["code"]}))
}
#[derive(Default)]
struct Total {
    scheduled: i64,
    work: i64,
    unpaid: i64,
    paid_breaks: i64,
    leave: i64,
    approved: i64,
    shifts: usize,
    closed: usize,
    open: usize,
}
impl Total {
    fn value(&self) -> Value {
        json!({"scheduled_seconds":self.scheduled,"work_seconds":self.work,"unpaid_seconds":self.unpaid,
          "paid_break_seconds":self.paid_breaks,"leave_seconds":self.leave,"paid_seconds":self.work+self.leave,
          "approved_seconds":self.approved,"unapproved_seconds":self.work+self.leave-self.approved,
          "difference_seconds":self.work-self.scheduled,"scheduled_shifts":self.shifts,"closed_entries":self.closed,"open_entries":self.open})
    }
}
#[derive(Default)]
struct Rows {
    totals: BTreeMap<(i64, i64, NaiveDate), Total>,
    people: BTreeMap<i64, String>,
    sites: BTreeMap<i64, String>,
    approved: BTreeSet<(i64, NaiveDate)>,
}
impl Rows {
    fn add(&mut self, kind: &str, v: &Value, day: NaiveDate) -> ApiResult<()> {
        let staff = integer(v, "staff_id")?;
        let site = v["workplace"]["id"].as_i64().unwrap_or(0);
        self.people
            .entry(staff)
            .or_insert_with(|| v["name"].as_str().unwrap_or("Staff").to_string());
        let approved = self.approved.contains(&(staff, day));
        let group = self.totals.entry((site, staff, day)).or_default();
        match kind {
            "staff_shifts" => {
                group.scheduled += integer(v, "duration_seconds")?;
                group.shifts += 1;
            }
            "time_entries" if clock::running(v) => {
                group.open += 1;
            }
            "time_entries" => {
                let work = integer(v, "paid_seconds")?;
                let unpaid = integer(v, "unpaid_seconds")?;
                group.closed += 1;
                group.work += work;
                group.unpaid += unpaid;
                group.paid_breaks += integer(v, "break_seconds")? - unpaid;
                if approved {
                    group.approved += work;
                }
            }
            "staff_leave" => {
                let seconds = integer(v, "paid_minutes_per_day")? * 60;
                group.leave += seconds;
                if approved {
                    group.approved += seconds;
                }
            }
            _ => return Err(bad("Unknown staff time record.")),
        }
        Ok(())
    }
    fn finish(self, from: NaiveDate, to: NaiveDate) -> Value {
        let days: Vec<_> = self
            .totals
            .into_iter()
            .map(|((site, staff, day), total)| {
                let mut row = total.value();
                row["day"] = json!(day);
                row["staff_id"] = json!(staff);
                row["name"] = json!(self.people.get(&staff));
                row["site_id"] = json!(site);
                row["office"] = json!(
                    self.sites
                        .get(&site)
                        .map(String::as_str)
                        .unwrap_or("Unassigned")
                );
                row
            })
            .collect();
        json!({"from":from,"to":to,"rows":days})
    }
}
pub(super) async fn report(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    if actor()?.role != "admin" {
        return Err(forbidden());
    }
    object(&v, &["from", "to"])?;
    let (from, to) = period(text(&v, "from")?, text(&v, "to")?)?;
    let c = lock(&db)?;
    let mut rows = Rows::default();
    for site in list(&c, "office_sites")? {
        rows.sites
            .insert(integer(&site, "id")?, text(&site, "name")?.to_owned());
    }
    for card in list(&c, "time_periods")?
        .into_iter()
        .filter(|v| v["status"] == "approved")
    {
        let start = date(&card, "from")?.max(from);
        let stop = date(&card, "to")?.min(to);
        for i in 0..=(stop - start).num_days() {
            rows.approved
                .insert((integer(&card, "staff_id")?, start + Duration::days(i)));
        }
    }
    for k in ["staff_shifts", "time_entries", "staff_leave"] {
        for row in list(&c, k)? {
            match k {
                "staff_leave" if row["status"] == "approved" && hits(&row, from, to)? => {
                    let first = date(&row, "from")?.max(from);
                    let last = date(&row, "to")?.min(to);
                    for i in 0..=(last - first).num_days() {
                        rows.add(k, &row, first + Duration::days(i))?;
                    }
                }
                "staff_shifts" if row["status"] == "scheduled" && in_range(&row, from, to)? => {
                    rows.add(k, &row, date(&row, "day")?)?
                }
                "time_entries" if row["status"] != "void" && in_range(&row, from, to)? => {
                    rows.add(k, &row, date(&row, "day")?)?
                }
                _ => {}
            }
        }
    }
    Ok(Json(rows.finish(from, to)))
}
