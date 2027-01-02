//! Advance from the original schedule, including when a user changes the
//! current task's due date or finishes it late. A month-end clamp is temporary.
use super::*;
use chrono::{Datelike, Days, Months, NaiveTime};

#[derive(Clone, Copy)]
enum Pattern {
    Once,
    Days,
    Week,
    DayNumber,
    LastDay,
    Ordinal,
    LastWeekday,
    Year,
}
pub(super) struct Rule {
    pub(super) first: NaiveDate,
    until: Option<NaiveDate>,
    pattern: Pattern,
    every: u32,
    weekdays: BTreeSet<u32>,
}
fn calendar_date(raw: &str) -> ApiResult<NaiveDate> {
    let t = canonical_day(raw)?;
    if !(1..=9999).contains(&t.year()) {
        return Err(bad("Use a four digit, positive calendar year."));
    }
    Ok(t)
}
fn last(start: NaiveDate) -> Option<NaiveDate> {
    start
        .with_day(1)?
        .checked_add_months(Months::new(1))?
        .pred_opt()
}
fn weekday(day: NaiveDate) -> u32 {
    day.weekday().number_from_monday()
}
fn add(day: NaiveDate, n: u32) -> Option<NaiveDate> {
    day.checked_add_days(Days::new(n.into()))
}
impl Rule {
    pub(super) fn parse(v: &Value) -> ApiResult<Self> {
        object(
            v,
            &["first", "time", "until", "pattern", "every", "weekdays"],
        )?;
        let first = calendar_date(text(v, "first")?)?;
        let time = text(v, "time")?;
        if time.len() != 5
            || !NaiveTime::parse_from_str(time, "%H:%M")
                .is_ok_and(|t| t.format("%H:%M").to_string() == time)
        {
            return Err(bad("Choose the due time in local HH:MM format."));
        }
        let until = match optional(v, "until")? {
            "" => None,
            value => Some(calendar_date(value)?),
        };
        if until.is_some_and(|day| day < first) {
            return Err(bad(
                "The end date must be on or after the first occurrence.",
            ));
        }
        let pattern = match v["pattern"].as_str() {
            Some("once") => Pattern::Once,
            Some("daily") => Pattern::Days,
            Some("weekly") => Pattern::Week,
            Some("monthly") => Pattern::DayNumber,
            Some("month_end") => Pattern::LastDay,
            Some("ordinal") => Pattern::Ordinal,
            Some("last_weekday") => Pattern::LastWeekday,
            Some("yearly") => Pattern::Year,
            _ => return Err(bad("Choose a supported task schedule.")),
        };
        let every = u32::try_from(integer(v, "every")?)
            .ok()
            .filter(|step| (1..=365).contains(step))
            .ok_or_else(|| bad("Choose an interval from 1 to 365."))?;
        let mut weekdays = BTreeSet::new();
        for d in v["weekdays"]
            .as_array()
            .ok_or_else(|| bad("Check the selected weekdays."))?
        {
            let n = d
                .as_u64()
                .filter(|n| (1..=7).contains(n))
                .ok_or_else(|| bad("Choose weekdays from Monday through Sunday."))?
                as u32;
            if !weekdays.insert(n) {
                return Err(bad("Select each weekday only once."));
            }
        }
        if !matches!(pattern, Pattern::Week) && !weekdays.is_empty() {
            return Err(bad("Select weekdays only for weekly schedules."));
        }
        match pattern {
            Pattern::Once if every != 1 || until.is_some() => {
                return Err(bad("A one-time task has no end date or repeat interval."));
            }
            Pattern::Week if !weekdays.contains(&weekday(first)) => {
                return Err(bad(
                    "Include the first date's weekday in the weekly schedule.",
                ));
            }
            Pattern::LastDay if last(first) != Some(first) => {
                return Err(bad("Choose the last day of a month as the first date."));
            }
            Pattern::Ordinal if first.day() > 28 => {
                return Err(bad(
                    "Use a first through fourth weekday or choose the last weekday option.",
                ));
            }
            Pattern::LastWeekday if last(first).is_none_or(|d| d.day() - first.day() >= 7) => {
                return Err(bad(
                    "The first date must be the last occurrence of that weekday in its month.",
                ));
            }
            _ => {}
        }
        Ok(Self {
            first,
            until,
            pattern,
            every,
            weekdays,
        })
    }
    fn following(&self, on: NaiveDate) -> Option<NaiveDate> {
        match self.pattern {
            Pattern::Once => None,
            Pattern::Days => add(on, self.every),
            Pattern::Week => {
                let current = weekday(on);
                if let Some(later) = self.weekdays.range(current + 1..).next() {
                    return add(on, later - current);
                }
                let next = self.weekdays.first()?;
                add(on, 7 * self.every + next - current)
            }
            Pattern::DayNumber
            | Pattern::Year
            | Pattern::Ordinal
            | Pattern::LastDay
            | Pattern::LastWeekday => {
                let step = if matches!(self.pattern, Pattern::Year) {
                    self.every * 12
                } else {
                    self.every
                };
                let first = on.with_day(1)?.checked_add_months(Months::new(step))?;
                let end = last(first)?;
                let day = match self.pattern {
                    Pattern::LastDay => end.day(),
                    Pattern::Ordinal => {
                        1 + (weekday(self.first) + 7 - weekday(first)) % 7
                            + (self.first.day0() / 7) * 7
                    }
                    Pattern::LastWeekday => {
                        end.day() - (weekday(end) + 7 - weekday(self.first)) % 7
                    }
                    _ => self.first.day().min(end.day()),
                };
                first.with_day(day)
            }
        }
    }
    pub(super) fn next(&self, on: NaiveDate) -> Option<NaiveDate> {
        self.following(on)
            .filter(|d| *d > on && d.year() <= 9999 && self.until.is_none_or(|last| *d <= last))
    }
    pub(super) fn preview(&self) -> Vec<NaiveDate> {
        std::iter::successors(Some(self.first), |d| self.next(*d))
            .take(12)
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn examples(first: &str, pattern: &str, every: u32, days: Vec<i64>, want: &[&str]) {
        let model =
            json!({"first":first,"pattern":pattern,"every":every,"time":"12:10","weekdays":days});
        let rule = Rule::parse(&model).ok().unwrap();
        let actual = rule
            .preview()
            .into_iter()
            .take(want.len())
            .map(|d| d.to_string())
            .collect::<Vec<_>>();
        assert_eq!(actual, want);
    }
    #[test]
    fn tasklists_dates_retain_clamps_ordinal_weekdays_and_leap_day() {
        examples(
            "2028-01-31",
            "monthly",
            1,
            vec![],
            &["2028-01-31", "2028-02-29", "2028-03-31"],
        );
        examples(
            "2028-02-29",
            "yearly",
            1,
            vec![],
            &[
                "2028-02-29",
                "2029-02-28",
                "2030-02-28",
                "2031-02-28",
                "2032-02-29",
            ],
        );
        examples(
            "2027-02-28",
            "month_end",
            1,
            vec![],
            &["2027-02-28", "2027-03-31", "2027-04-30"],
        );
        examples(
            "2027-01-08",
            "ordinal",
            2,
            vec![],
            &["2027-01-08", "2027-03-12", "2027-05-14"],
        );
        examples(
            "2027-01-29",
            "last_weekday",
            1,
            vec![],
            &["2027-01-29", "2027-02-26", "2027-03-26", "2027-04-30"],
        );
        examples(
            "2027-01-01",
            "weekly",
            2,
            vec![1, 5, 7],
            &["2027-01-01", "2027-01-03", "2027-01-11", "2027-01-15"],
        );
        examples("9999-12-31", "daily", 1, vec![], &["9999-12-31"]);
    }
}
