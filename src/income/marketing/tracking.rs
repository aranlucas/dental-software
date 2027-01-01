//! Give each active booking to the latest preceding patient campaign across
//! all runs. Filter the comparison period only after matching those bookings.
//! The timestamp for an outside success is when staff recorded the outcome.
use super::*;
use campaigns::{DRAFT, EVENT, RUN};
use chrono::{DateTime, Duration};
use history::{History, indexed, key};
use std::collections::BTreeSet;

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/marketing/engagement", post(read))
        .route(
            "/campaign-metrics.js",
            asset(
                "text/javascript",
                include_str!("../../../static/campaign-metrics.js"),
            ),
        )
        .route(
            "/campaign-tracking.js",
            asset(
                "text/javascript",
                include_str!("../../../static/campaign-tracking.js"),
            ),
        )
}
type Pair = (i64, i64);
type Stamp = DateTime<Utc>;
fn stamp(v: &Value) -> Option<Stamp> {
    DateTime::parse_from_rfc3339(v["created_at"].as_str()?)
        .ok()
        .map(|t| t.to_utc())
}
#[derive(Default)]
struct Deliveries {
    latest: BTreeMap<Pair, Value>,
    history: BTreeMap<i64, BTreeMap<(Stamp, i64), i64>>,
}
impl Deliveries {
    fn load(c: &Connection) -> ApiResult<Self> {
        let mut out = Self::default();
        for e in list(c, EVENT)? {
            let run = integer(&e, "run_id")?;
            let pid = integer(&e, "patient_id")?;
            out.latest.insert((run, pid), e);
        }
        for (&(run, pid), e) in &out.latest {
            if !matches!(e["stage"].as_str(), Some("posted" | "delivered")) {
                continue;
            }
            let at = stamp(e).ok_or_else(|| conflict("Review a campaign event date."))?;
            out.history
                .entry(pid)
                .or_default()
                .insert((at, integer(e, "id")?), run);
        }
        Ok(out)
    }
    fn credit(&self, pid: i64, booked: Stamp, span: Duration) -> Option<(i64, i64)> {
        let (&(sent, _), &run) = self.history.get(&pid)?.range(..(booked, 0)).next_back()?;
        let elapsed = booked - sent;
        (elapsed <= span).then_some((run, elapsed.num_days()))
    }
}
fn imported(c: &Connection) -> ApiResult<BTreeSet<i64>> {
    let mut ids = BTreeSet::new();
    for batch in list(c, migration::CARE_RUNS)? {
        for r in batch["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["type"] == "appointment")
        {
            ids.insert(integer(r, "target_id")?);
        }
    }
    Ok(ids)
}
fn bookings(
    c: &Connection,
    h: &History,
    events: &Deliveries,
    span: Duration,
) -> ApiResult<BTreeMap<Pair, Vec<Value>>> {
    let mut by_run = BTreeMap::<Pair, Vec<Value>>::new();
    let imported = imported(c)?;
    let mut lines = BTreeMap::new();
    for (pid, care) in acquisition::services(h)? {
        for (_, entry) in care {
            lines.insert((pid, integer(&entry, "procedure_id")?), entry);
        }
    }
    for visit in list(c, "appointments")?.into_iter().filter(active) {
        let pid = integer(&visit, "patient_id")?;
        if imported.contains(&integer(&visit, "id")?) {
            continue;
        }
        let Some(booked) = stamp(&visit) else {
            continue;
        };
        let Some((run, delay)) = events.credit(pid, booked, span) else {
            continue;
        };
        let start = timestamp(&visit, "start")?.date();
        // Exclude back-entered historical visits from new bookings.
        if start < booked.with_timezone(&Local).date_naive() {
            continue;
        }
        let done = visit["status"] == "completed" && start <= h.through;
        let mut fees = 0;
        let mut cash = 0;
        let mut count = 0;
        if done {
            for p in visit["procedure_ids"].as_array().into_iter().flatten() {
                let id = p
                    .as_i64()
                    .ok_or_else(|| conflict("Check a completed appointment service."))?;
                if h.services
                    .get(&id)
                    .is_none_or(|p| p["completed_visit_id"] != visit["id"])
                {
                    continue;
                }
                let line = lines.remove(&(pid, id)).ok_or_else(|| {
                    conflict("Check the completed appointment for duplicate or missing services.")
                })?;
                fees += integer(&line, "gross_cents")?;
                cash += integer(&line, "patient_cents")? + integer(&line, "insurer_cents")?;
                count += 1;
            }
        }
        by_run.entry((run, pid)).or_default().push(json!({
         "appointment_id":visit["id"],"booked_at":booked,"delay":delay,"start":visit["start"],
         "completed":done,"services":count,"fees_cents":fees,"applied_cents":cash
        }));
    }
    Ok(by_run)
}
#[derive(Default)]
struct Thread {
    seen: Option<Stamp>,
    reply: Option<Stamp>,
    replies: usize,
}
fn conversations(c: &Connection) -> ApiResult<BTreeMap<Pair, Thread>> {
    let mut out = BTreeMap::<Pair, Thread>::new();
    for r in list(c, mailbox::EVENT)?
        .into_iter()
        .filter(|r| r["action"] == "patient_seen")
    {
        let thread = out
            .entry((integer(&r, "patient_id")?, integer(&r, "thread_id")?))
            .or_default();
        if thread.seen.is_none() {
            thread.seen = stamp(&r);
        }
    }
    for m in list(c, "communications")?.into_iter().filter(|m| {
        m["channel"] == "portal" && m["direction"] == "inbound" && m["thread_id"].is_i64()
    }) {
        let thread = out
            .entry((integer(&m, "patient_id")?, integer(&m, "thread_id")?))
            .or_default();
        if thread.reply.is_none() {
            thread.reply = stamp(&m);
        }
        thread.replies += 1;
    }
    Ok(out)
}

fn build(c: &Connection, from: NaiveDate, through: NaiveDate, days: i64) -> ApiResult<Value> {
    let now = Utc::now();
    let span = Duration::days(days);
    let h = History::load(c, now.with_timezone(&Local).date_naive())?;
    let drafts = indexed(c, DRAFT)?;
    let sources = indexed(c, sources::SOURCE)?;
    let events = Deliveries::load(c)?;
    let mut visits = bookings(c, &h, &events, span)?;
    let threads = conversations(c)?;
    let mut rows = vec![];
    for run in list(c, RUN)? {
        let approved = stamp(&run)
            .ok_or_else(|| conflict("Review the approved campaign date."))?
            .with_timezone(&Local)
            .date_naive();
        if !(from..=through).contains(&approved) {
            continue;
        }
        let id = integer(&run, "id")?;
        let draft = drafts
            .get(&integer(&run, "draft_id")?)
            .ok_or_else(|| conflict("Review the campaign version."))?;
        let m = &draft["message"];
        let source = sources.get(&key(m, "source_version_id"));
        let idle = if now.timestamp() < integer(&run, "opens")? {
            "scheduled"
        } else if now.timestamp() >= integer(&run, "expires")? {
            "expired"
        } else {
            "waiting"
        };
        for keyrow in run["approved"].as_array().into_iter().flatten() {
            let pid = integer(keyrow, "patient_id")?;
            let pair = (id, pid);
            let event = events.latest.get(&pair).unwrap_or(&Value::Null);
            let stage = event["stage"].as_str().unwrap_or(idle);
            let read = event["message_id"]
                .as_i64()
                .and_then(|mid| threads.get(&(pid, mid)));
            let until = stamp(event)
                .filter(|_| matches!(stage, "posted" | "delivered"))
                .map(|at| at + span);
            rows.push(json!({
            "run_id":id,"date":approved,"draft_id":draft["id"],"version":draft["number"],
            "title":m["title"],"purpose":m["purpose"],"source_id":source.map(sources::root),"source":source.map(|s| &s["name"]),
            "site_id":m["scope"]["filters"]["site_id"],"patient_id":pid,"channel":keyrow["channel"],"stage":stage,"event_at":event["created_at"],
            "seen":read.and_then(|r|r.seen),"reply":read.and_then(|r|r.reply),"replies":read.map_or(0,|r|r.replies),
            "window_ends":until,"open":until.is_some_and(|end|end>=now),
            "visits":visits.remove(&pair).unwrap_or_default()
           }));
        }
    }
    Ok(json!({"from":from,"through":through,"days":days,"as_of":now,"rows":rows}))
}
async fn read(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(&v, &["from", "through", "days"])?;
    let from = past_day(&v, "from")?;
    let through = past_day(&v, "through")?;
    let days = integer(&v, "days")?;
    if from > through || (through - from).num_days() > 365 || !matches!(days, 7 | 14 | 30 | 60 | 90)
    {
        return Err(bad(
            "Use up to 366 approval dates and choose a booking window.",
        ));
    }
    let c = lock(&db)?;
    let result = build(&c, from, through, days)?;
    audit(&c, "campaign_metrics", RUN, 0)?;
    Ok(Json(result))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn campaign_tracking_credits_last_message_across_filters_with_exact_elapsed_limit() {
        let t = Utc::now();
        let span = Duration::days(7);
        let mut events = Deliveries::default();
        events.history.insert(
            1,
            BTreeMap::from([((t - span, 2), 31), ((t, 3), 32), ((t, 4), 33)]),
        );
        assert_eq!(events.credit(1, t - span, span), None);
        assert_eq!(events.credit(1, t, span), Some((31, 7)));
        assert_eq!(
            events.credit(1, t + Duration::milliseconds(1), span),
            Some((33, 0))
        );
        assert_eq!(events.credit(1, t + span, span), Some((33, 7)));
        assert_eq!(
            events.credit(1, t + span + Duration::milliseconds(1), span),
            None
        );
        assert_eq!(events.credit(4, t, span), None);
    }
}
