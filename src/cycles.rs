//! Guarantor billing cycles. Compute a worklist on demand. Staff review each
//! family before preparing statements. Standard cycles do not post to accounts. Overdue adjustments require a separate review.
use super::*;
use chrono::{Datelike, Months};
use std::collections::{BTreeMap, BTreeSet};
use workflow::{create, object, signed_attempt};
pub(super) const PREF: &str = "billing_cycles";
pub(super) const BATCH: &str = "family_statement_runs";
pub(super) const COPY: &str = "family_statements";
pub(super) const EVENT: &str = "family_statement_events";
pub(super) const LOG: &str = "family_statement_updates";
pub(super) const ASSIGN: &str = "receivable_task_runs";
pub(super) const MESSAGE: &str = "statement_messages";
pub(crate) mod late;
mod messages;
pub(super) const RECORDS: &[&str] = &[
    PREF,
    BATCH,
    COPY,
    EVENT,
    LOG,
    ASSIGN,
    MESSAGE,
    late::RULE,
    late::AGREEMENT,
    late::CHARGE,
    late::RUN,
    late::VOID,
];
mod documents;
mod followup;
mod handling;
mod portions;
pub(super) use handling::individual;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(messages::routes())
        .merge(late::routes())
        .merge(documents::routes())
        .merge(receivables::routes())
        .merge(followup::routes())
        .merge(handling::routes())
        .route(
            "/cycle-model.js",
            asset("text/javascript", include_str!("../static/cycle-model.js")),
        )
        .route(
            "/cycles.js",
            asset("text/javascript", include_str!("../static/cycles.js")),
        )
        .route(
            "/cycles.css",
            asset("text/css", include_str!("../static/cycles.css")),
        )
        .route("/api/cycles/board", get(board))
        .route("/api/cycles/preferences", post(save))
}
fn month_day(first: NaiveDate, n: i32) -> ApiResult<NaiveDate> {
    first
        .checked_add_months(Months::new(n.max(0) as u32))
        .ok_or_else(|| bad("The cycle is outside the calendar."))
}
fn cycle(first: NaiveDate, today: NaiveDate) -> ApiResult<(Option<NaiveDate>, NaiveDate)> {
    if today < first {
        return Ok((None, first));
    }
    let mut months =
        (today.year() - first.year()) * 12 + today.month() as i32 - first.month() as i32;
    if month_day(first, months)? > today {
        months -= 1;
    }
    Ok((
        Some(month_day(first, months)?),
        month_day(first, months + 1)?,
    ))
}
fn plus(date: NaiveDate, n: i64) -> ApiResult<NaiveDate> {
    date.checked_add_signed(chrono::Duration::days(n))
        .ok_or_else(|| bad("Select an earlier date."))
}
fn bounded(v: &Value, k: &str, min: i64, max: i64) -> ApiResult<i64> {
    let value = integer(v, k)?;
    if !(min..=max).contains(&value) {
        return Err(bad(
            "Check the minimum amount, due date and statement intervals.",
        ));
    }
    Ok(value)
}
fn settings(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "billing_type",
            "method",
            "starts_on",
            "minimum_cents",
            "interval_days",
            "due_days",
            "activity_days",
            "message",
            "estimate_pending",
            "defer_future",
            "include_notice",
        ],
    )?;
    choice(v, "method", &["mail", "hand", "pause"])?;
    let flag = |k: &str| {
        v.get(k).map_or(Ok(false), |f| {
            f.as_bool()
                .ok_or_else(|| bad("Choose how to handle insurance and payment plans."))
        })
    };
    let pending = flag("estimate_pending")?;
    let future = flag("defer_future")?;
    let include_notice = flag("include_notice")?;
    let name = text(v, "billing_type")?;
    let message = workflow::optional(v, "message")?;
    if name.chars().count() > 50
        || name.chars().any(char::is_control)
        || message.chars().count() > 500
    {
        return Err(bad(
            "Use a billing type of up to 50 characters and a message of up to 500 characters.",
        ));
    }
    let first = canonical_day(text(v, "starts_on")?)?;
    if !(1900..=9998).contains(&first.year()) {
        return Err(bad("Choose a valid first cycle date."));
    }
    Ok(
        json!({"starts_on":first,"billing_type":name,"method":v["method"],
 "minimum_cents":bounded(v,"minimum_cents",1,100_000_000)?,"interval_days":bounded(v,"interval_days",0,90)?,
 "due_days":bounded(v,"due_days",1,180)?,"activity_days":bounded(v,"activity_days",1,365)?,"message":message,"include_notice":include_notice,"estimate_pending":pending,"defer_future":future}),
    )
}
mod receivables;
mod register;
use register::Book;
async fn board(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let day = Local::now().date_naive();
    let book = Book::load(&c, day)?;
    let mut rows = Vec::new();
    for head in book.members.keys() {
        rows.push(book.row(*head)?);
    }
    Ok(Json(json!({"as_of":day,"rows":rows})))
}
async fn save(State(db): State<Db>, h: HeaderMap, Json(v): Json<Value>) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "patient_id",
            "last_id",
            "identity",
            "settings",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, PREF, &v)?;
    if let Some(old) = prior {
        return Ok(Json(old));
    }
    let head = integer(&v, "patient_id")?;
    let settings = settings(&v["settings"])?;
    let book = Book::load(&tx, Local::now().date_naive())?;
    let row = book.row(head)?;
    if row["identity"] != v["identity"] || row["preference_id"] != v["last_id"] {
        return Err(conflict(
            "The family, address or preferences changed. Review the billing setup again.",
        ));
    }
    let saved = create(
        &tx,
        PREF,
        json!({"patient_id":head,"previous_id":row["preference_id"],"settings":settings,"identity":row["identity"],
 "request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn billing_cycles_preserve_the_chosen_month_day_across_february() {
        let day = |y, m, d| NaiveDate::from_ymd_opt(y, m, d).unwrap();
        let first = day(2024, 1, 31);
        let read = |d| cycle(first, d).ok().unwrap();
        assert_eq!(read(day(2023, 12, 30)), (None, first));
        assert_eq!(read(day(2024, 2, 28)), (Some(first), day(2024, 2, 29)));
        assert_eq!(
            read(day(2024, 2, 29)),
            (Some(day(2024, 2, 29)), day(2024, 3, 31))
        );
        assert_eq!(
            read(day(2025, 2, 28)),
            (Some(day(2025, 2, 28)), day(2025, 3, 31))
        );
        assert_eq!(
            read(day(2026, 11, 30)),
            (Some(day(2026, 11, 30)), day(2026, 12, 31))
        );
    }
}
