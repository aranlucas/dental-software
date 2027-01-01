//! Project each alternative independently. Consume hypothetical uses by
//! phase and line order, with fresh counters in a later activated term.
use super::*;
use workflow::on_patient;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/memberships/estimate", post(preview))
        .route(
            "/member-pricing.js",
            asset(
                "text/javascript",
                include_str!("../../static/member-pricing.js"),
            ),
        )
}
fn quote(c: &Connection, pid: i64, lines: &Value, visits: &Value) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let rows = lines
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Choose 1–100 estimated services."))?;
    let days = visits
        .as_array()
        .filter(|a| (1..=20).contains(&a.len()))
        .ok_or_else(|| bad("Set dates for 1–20 phases."))?;
    let mut phase = 0;
    let mut total = 0;
    let mut savings = 0;
    let mut dated = today;
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    let mut schedule = vec![];
    let mut matched = false;
    let mut usage = savings::Usage::default();
    let mut term = None;
    let mut site = Value::Null;
    let mut last = None;
    for l in rows {
        let n = integer(l, "phase")?;
        if n < 1 || n < phase || n > phase + 1 || n as usize > days.len() {
            return Err(bad("Review the phase order and dates."));
        }
        if phase != n {
            phase = n;
            let visit = &days[n as usize - 1];
            object(visit, &["phase", "day", "site_id"])?;
            if integer(visit, "phase")? != phase {
                return Err(bad("Supply each phase once in order."));
            }
            let day = canonical_day(text(visit, "day")?)?;
            if day < dated || day > today + chrono::Duration::days(730) {
                return Err(conflict(
                    "Use dates from today through the next two years, in phase order.",
                ));
            }
            dated = day;
            if agreements::insured(c, pid, day, day)? {
                return Err(conflict(
                    "Insurance overlaps this phase. Review coverage before estimating self-pay savings.",
                ));
            }
            site = if visit["site_id"].is_null() {
                office::home_tag(c, &json!(pid), day)?.unwrap_or(Value::Null)
            } else {
                let s = record(c, "office_sites", integer(visit, "site_id")?)?;
                if s["active"] != true {
                    return Err(conflict("Choose an active office."));
                }
                office::tag(&s, "estimate")
            };
            term = benefits::current(c, pid, day)?;
            let mut row =
                json!({"phase":phase,"day":day,"office":site["name"],"site_id":site["id"]});
            if let Some(t) = term.as_ref() {
                matched = true;
                let id = integer(t, "id")?;
                if last != Some(id) {
                    usage = benefits::remaining(c, t)?;
                    last = Some(id);
                }
                let plan = record(c, PLAN, integer(t, "plan_id")?)?;
                row["membership"] = json!({"name":plan["definition"]["name"],"edition":plan["edition"],"through":t["through"],"term_id":id});
            }
            schedule.push(row);
        }
        let id = integer(l, "procedure_id")?;
        if !seen.insert(id) {
            return Err(bad("Use each service only once."));
        }
        let mut p = on_patient(c, pid, "procedures", id)?;
        if !matches!(p["status"].as_str(), Some("planned" | "proposed"))
            || [
                "code",
                "description",
                "fee_cents",
                "tooth",
                "surfaces",
                "provider",
            ]
            .iter()
            .any(|k| l.get(*k).is_some() && l[*k] != p[*k])
        {
            return Err(conflict(
                "A procedure or fee has changed. Review the option again.",
            ));
        }
        let fee = integer(&p, "fee_cents")?;
        p["service_location"] = site.clone();
        let benefit = if let Some(t) = term.as_ref() {
            benefits::benefit(c, t, dated, &p, &mut usage)?
        } else {
            json!({"fee_cents":fee,"code":p["code"],"net_cents":fee,"discount_cents":0,"source":"no_term"})
        };
        savings += integer(&benefit, "discount_cents")?;
        total += fee;
        if total > 100_000_000 {
            return Err(bad("An option cannot exceed $1,000,000."));
        }
        out.push(json!({"procedure_id":id,"phase":phase,"description":p["description"],"tooth":p["tooth"],"surfaces":p["surfaces"],"provider":p["provider"],"line":benefit}));
    }
    if days.len() != phase as usize {
        return Err(bad("Only include dates for these services."));
    }
    if !matched {
        return Err(conflict(
            "No activated membership applies on these dates. Choose a date within a member term.",
        ));
    }
    let mut result = json!({"visits":visits,"schedule":schedule,"lines":out,"total_cents":total,"savings_cents":savings,"patient_cents":total-savings});
    result["digest"] = json!(sha256_hex(&json!([pid, result]).to_string()));
    Ok(result)
}
async fn preview(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id", "lines", "visits"])?;
    let pid = integer(&v, "patient_id")?;
    let c = lock(&db)?;
    record(&c, "patients", pid)?;
    for row in v["lines"].as_array().into_iter().flatten() {
        object(row, &["phase", "fee_cents", "procedure_id"])?;
        integer(row, "fee_cents")?;
    }
    let result = quote(&c, pid, &v["lines"], &v["visits"])?;
    audit(&c, "preview_member_prices", "patients", pid)?;
    Ok(Json(result))
}
pub(crate) fn resolve(c: &Connection, pid: i64, input: &Value, o: &Value) -> ApiResult<Value> {
    object(input, &["visits", "digest"])?;
    let r = quote(c, pid, &o["lines"], &input["visits"])?;
    if r["digest"] != input["digest"] {
        return Err(conflict(
            "Prices or available membership benefits changed. Review this option again.",
        ));
    }
    Ok(r)
}
pub(crate) fn fresh(c: &Connection, pid: i64, o: &Value) -> ApiResult<bool> {
    let Some(q) = o.get("membership") else {
        return Ok(true);
    };
    match quote(c, pid, &o["lines"], &q["visits"]) {
        Ok(now) => Ok(*q == now),
        Err(e)
            if matches!(
                e.0,
                StatusCode::CONFLICT | StatusCode::NOT_FOUND | StatusCode::UNPROCESSABLE_ENTITY
            ) =>
        {
            Ok(false)
        }
        Err(e) => Err(e),
    }
}
/// Only dates and publication names are needed to offer this choice on a
/// clinical case. Agreement prices and other household members stay private.
pub(crate) fn terms(c: &Connection) -> ApiResult<Value> {
    let today = Local::now().date_naive();
    let mut output = vec![];
    for t in list(c, TERM)?.iter().filter(|x| x["status"] == "enrolled") {
        if date(t, "through")? < today {
            continue;
        }
        let p = record(c, PLAN, integer(t, "plan_id")?)?;
        output.push(json!({"patient_id":t["patient_id"],"start":t["start"],"through":t["through"],"name":p["definition"]["name"]}));
    }
    Ok(json!(output))
}
pub(crate) fn portal(q: &Value) -> Value {
    let schedule=q["schedule"].as_array().into_iter().flatten().map(|s|json!({"phase":s["phase"],"day":s["day"],"office":s["office"],"plan":s["membership"]["name"]})).collect::<Vec<_>>();
    let lines=q["lines"].as_array().into_iter().flatten().map(|l|json!({"discount_cents":l["line"]["discount_cents"],"net_cents":l["line"]["net_cents"]})).collect::<Vec<_>>();
    json!({"savings_cents":q["savings_cents"],"patient_cents":q["patient_cents"],"phases":schedule,"lines":lines})
}
