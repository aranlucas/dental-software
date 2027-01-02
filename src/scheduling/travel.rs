//! Symmetric office-to-office travel intervals shared by the calendar,
//! appointment checks, held slots and both availability searches.
//! Use each provider's occupied segments, including the visiting provider.
use super::*;
use std::collections::BTreeMap;
use workflow::{create, object, signed_attempt};

pub(crate) const RULE: &str = "office_travel_rules";
pub(crate) fn routes() -> Router<Db> {
    Router::new()
        .route(
            "/travel.js",
            asset("text/javascript", include_str!("../../static/travel.js")),
        )
        .route(
            "/travel.css",
            asset("text/css", include_str!("../../static/travel.css")),
        )
        .route("/api/office/travel/review", post(review))
        .route("/api/office/travel/save", post(publish))
}
type Pair = (i64, i64);
fn pair(a: i64, b: i64) -> Pair {
    (a.min(b), a.max(b))
}
pub(crate) struct Plan {
    gaps: BTreeMap<Pair, i64>,
    maximum: i64,
    rooms: Vec<Value>,
    prior: BTreeMap<Pair, Value>,
}
impl Plan {
    pub(crate) fn load(c: &Connection) -> ApiResult<Self> {
        let mut gaps = BTreeMap::new();
        let mut prior = BTreeMap::new();
        for rule in list(c, RULE)? {
            let p = pair(integer(&rule, "first_id")?, integer(&rule, "second_id")?);
            gaps.insert(p, integer(&rule, "minutes")?);
            prior.insert(p, rule);
        }
        let maximum = gaps.values().copied().max().unwrap_or(0);
        let rooms = if maximum > 0 {
            list(c, "room_placements")?
        } else {
            vec![]
        };
        Ok(Self {
            gaps,
            maximum,
            rooms,
            prior,
        })
    }
    pub(crate) fn active(&self) -> bool {
        self.maximum > 0
    }
    pub(crate) fn near(
        &self,
        a: NaiveDateTime,
        b: NaiveDateTime,
        x: NaiveDateTime,
        y: NaiveDateTime,
    ) -> bool {
        let allowance = Duration::minutes(self.maximum);
        a - y < allowance && x - b < allowance
    }
    fn site(&self, a: &Value) -> ApiResult<Option<i64>> {
        Ok(office::placement(
            &self.rooms,
            text(a, "operatory")?,
            timestamp(a, "start")?.date(),
        )?
        .and_then(|p| p["site_id"].as_i64()))
    }
    fn between(&self, a: &Value, b: &Value) -> ApiResult<Option<i64>> {
        let (Some(x), Some(y)) = (self.site(a)?, self.site(b)?) else {
            return Ok(None);
        };
        Ok(self.gaps.get(&pair(x, y)).copied().filter(|v| *v > 0))
    }
    pub(crate) fn missing(&self, a: &Value, b: &Value) -> ApiResult<Option<i64>> {
        if !self.active() || !shares_provider(a, b) {
            return Ok(None);
        }
        if !self.near(
            timestamp(a, "start")?,
            timestamp(a, "end")?,
            timestamp(b, "start")?,
            timestamp(b, "end")?,
        ) {
            return Ok(None);
        }
        let Some(minutes) = self.between(a, b)? else {
            return Ok(None);
        };
        if insufficient(a, b, minutes)? {
            return Ok(Some(minutes));
        }
        Ok(None)
    }
}
fn insufficient(a: &Value, b: &Value, minutes: i64) -> ApiResult<bool> {
    let gap = Duration::minutes(minutes);
    for key in ["provider", "secondary_provider"] {
        let Some(p) = a[key]
            .as_str()
            .filter(|s| !s.is_empty() && has_provider(b, s))
        else {
            continue;
        };
        let left = provider_segments(a, p)?;
        let right = provider_segments(b, p)?;
        let (mut i, mut j) = (0, 0);
        while i < left.len() && j < right.len() {
            if left[i].0 - right[j].1 < gap && right[j].0 - left[i].1 < gap {
                return Ok(true);
            }
            if left[i].1 <= right[j].1 {
                i += 1
            } else {
                j += 1
            }
        }
    }
    Ok(false)
}
pub(crate) fn check(c: &Connection, v: &Value, appointments: &[Value], id: i64) -> ApiResult<()> {
    let plan = Plan::load(c)?;
    let now = Local::now().naive_local();
    let past = timestamp(v, "end")? <= now;
    if !plan.active() || now - timestamp(v, "end")? >= Duration::minutes(plan.maximum) {
        return Ok(());
    }
    let holds = openings::reservations(c)?;
    for existing in appointments
        .iter()
        .filter(|a| a["id"] != id && active(a))
        .chain(holds.iter())
    {
        if past && timestamp(existing, "end")? <= now {
            continue;
        }
        if let Some(minutes) = plan.missing(v, existing)? {
            return Err(conflict(&format!(
                "Allow at least {minutes} minutes for provider travel between these offices. Check bookings and held times."
            )));
        }
    }
    Ok(())
}
// Review current and future bookings and live holds together. A recent
// appointment may still constrain the next trip, including across midnight.
fn conflicts(c: &Connection, plan: &Plan) -> ApiResult<Value> {
    if !plan.active() {
        return Ok(json!({"total":0,"matches":[]}));
    }
    let now = Local::now().naive_local();
    let mut appointments = vec![];
    for (held, rows) in [
        (false, list(c, "appointments")?),
        (true, openings::reservations(c)?),
    ] {
        for row in rows {
            if !held && !active(&row) {
                continue;
            }
            let end = timestamp(&row, "end")?;
            if now - end >= Duration::minutes(plan.maximum) {
                continue;
            }
            let Some(site) = plan.site(&row)? else {
                continue;
            };
            if !plan.gaps.keys().any(|(a, b)| *a == site || *b == site) {
                continue;
            }
            appointments.push((timestamp(&row, "start")?, end, site, held, row));
        }
    }
    appointments.sort_by_key(|a| a.0);
    let mut matches = vec![];
    let mut total = 0;
    let label = |held: bool, a: &Value| json!({"held":held,"id":if held{Value::Null}else{a["id"].clone()},"operatory":a["operatory"],"start":a["start"],"end":a["end"]});
    for (i, (_, end, site, held, a)) in appointments.iter().enumerate() {
        for (start, other_end, other_site, other_held, b) in &appointments[i + 1..] {
            if *start - *end >= Duration::minutes(plan.maximum) {
                break;
            }
            if (*end <= now && *other_end <= now) || !shares_provider(a, b) {
                continue;
            }
            let Some(minutes) = plan.gaps.get(&pair(*site, *other_site)).filter(|m| **m > 0) else {
                continue;
            };
            if !insufficient(a, b, *minutes)? {
                continue;
            }
            total += 1;
            if matches.len() < 20 {
                matches.push(
                    json!({"first":label(*held,a),"second":label(*other_held,b),"minutes":minutes}),
                );
            }
        }
    }
    Ok(json!({"total":total,"matches":matches}))
}
pub(crate) fn check_placement(c: &Connection) -> ApiResult<()> {
    let plan = Plan::load(c)?;
    if plan.active() && conflicts(c, &plan)?["total"] != 0 {
        return Err(conflict(
            "Assigning this room would leave too little travel time between booked or held appointments.",
        ));
    }
    Ok(())
}
fn proposal(c: &Connection, v: &Value) -> ApiResult<Value> {
    object(v, &["first_id", "second_id", "minutes"])?;
    let first = integer(v, "first_id")?;
    let second = integer(v, "second_id")?;
    let minutes = integer(v, "minutes")?;
    if first == second || !(0..=360).contains(&minutes) || minutes % 5 != 0 {
        return Err(bad(
            "Choose two different offices and a travel interval of 0–360 minutes in 5-minute steps.",
        ));
    }
    let first_site = record(c, "office_sites", first)?;
    let second_site = record(c, "office_sites", second)?;
    if first_site["active"] != true || second_site["active"] != true {
        return Err(conflict("Choose two active offices."));
    }
    let mut plan = Plan::load(c)?;
    let pair = pair(first, second);
    let last = plan.prior.get(&pair);
    let previous = plan.gaps.get(&pair).copied().unwrap_or_default();
    if minutes == previous {
        return Err(bad("Choose a different travel time."));
    }
    plan.gaps = BTreeMap::from([(pair, minutes)]);
    plan.maximum = minutes;
    plan.rooms = list(c, "room_placements")?;
    let issues = conflicts(c, &plan)?;
    let mut info = json!({"first":office::tag(&first_site,"travel"),"second":office::tag(&second_site,"travel"),
        "first_revision":first_site["revision"],"second_revision":second_site["revision"],"minutes":minutes,"previous_minutes":previous,
        "last_id":last.map(|r|&r["id"]),"conflicts":issues});
    info["stamp"] = json!(sha256_hex(&info.to_string()));
    Ok(info)
}
async fn review(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let c = lock(&db)?;
    Ok(Json(proposal(&c, &v)?))
}
async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&h)?;
    object(&v, &["request_id", "confirm", "reason", "draft", "stamp"])?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, RULE, &v)?;
    if let Some(prior) = replay {
        return Ok((StatusCode::OK, Json(prior)));
    }
    let view = proposal(&tx, &v["draft"])?;
    if view["conflicts"]["total"] != 0 {
        return Err(conflict(
            "Review the booked or held times that need to move before setting this interval.",
        ));
    }
    if v["stamp"] != view["stamp"] {
        return Err(conflict(
            "Office or travel settings changed. Review the proposed interval again.",
        ));
    }
    if text(&v, "reason")?.chars().count() > 1000 {
        return Err(bad("Limit the reason to 1,000 characters."));
    }
    let out = create(
        &tx,
        RULE,
        json!({"first_id":view["first"]["id"],"second_id":view["second"]["id"],"first":view["first"]["name"],"second":view["second"]["name"],
        "minutes":view["minutes"],"previous_minutes":view["previous_minutes"],"last_id":view["last_id"],"reason":text(&v,"reason")?,
        "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(out)))
}
