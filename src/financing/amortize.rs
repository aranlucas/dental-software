//! Illustrative installment terms in whole cents. The input is a nominal
//! annual rate, divided by the number of regular periods in a year. Round
//! each period half up. Interest never earns interest.
use super::*;
use chrono::{Days, Months};
use workflow::optional;
const MAX_PERIODS: i64 = 120;
#[derive(Clone, Copy)]
struct Terms {
    bps: i64,
    yearly: i64,
    grace: i64,
}
impl Terms {
    fn interest(self, principal: i64, period: i64) -> i64 {
        if period <= self.grace {
            return 0;
        }
        let denom = 10_000 * self.yearly;
        (principal * self.bps + denom / 2) / denom
    }
    // Find the smallest level cent payment that amortizes by the target
    // period. Every payment must reduce principal, including after a grace
    // period ends. The final cent differences are handled when building rows.
    fn fixed_payment(self, principal: i64, count: i64) -> i64 {
        let mut lo = 1;
        let mut hi = principal + self.interest(principal, self.grace + 1);
        while lo < hi {
            let cap = lo + (hi - lo) / 2;
            let mut balance = principal;
            for i in 1..=count {
                let paid = (cap - self.interest(balance, i)).min(balance - (count - i));
                if paid <= 0 {
                    break;
                }
                balance -= paid;
                if balance <= 0 {
                    break;
                }
            }
            if balance > 0 { lo = cap + 1 } else { hi = cap }
        }
        lo
    }
}
fn date_for(first: NaiveDate, frequency: &str, index: i64) -> ApiResult<NaiveDate> {
    match frequency {
        "weekly" => first.checked_add_days(Days::new(index as u64 * 7)),
        "biweekly" => first.checked_add_days(Days::new(index as u64 * 14)),
        "monthly" => first.checked_add_months(Months::new(index as u32)),
        "quarterly" => first.checked_add_months(Months::new(index as u32 * 3)),
        _ => None,
    }
    .filter(|d| d.to_string().len() == 10)
    .ok_or_else(|| bad("The last installment would fall outside the supported calendar."))
}
pub(super) fn calculate(
    request: &Value,
    principal: i64,
    valid_through: NaiveDate,
) -> ApiResult<Value> {
    object(
        request,
        &[
            "label",
            "frequency",
            "rate_bps",
            "down_cents",
            "grace",
            "first",
            "count",
            "payment_cents",
        ],
    )?;
    let label = optional(request, "label")?;
    if label.is_empty() || label.chars().count() > 72 || label.chars().any(char::is_control) {
        return Err(bad("Use a short name for each option."));
    }
    if !(1..=100_000_000).contains(&principal) {
        return Err(bad("Select a positive balance within the plan limit."));
    }
    let first = canonical_day(text(request, "first")?)?;
    if first < valid_through {
        return Err(bad(
            "The first installment cannot precede the end of the offer period.",
        ));
    }
    let frequency = text(request, "frequency")?;
    let yearly = match frequency {
        "weekly" => 52,
        "biweekly" => 26,
        "monthly" => 12,
        "quarterly" => 4,
        _ => return Err(bad("Select a regular payment frequency.")),
    };
    let down = integer(request, "down_cents")?;
    let bps = integer(request, "rate_bps")?;
    let grace = integer(request, "grace")?;
    if !(0..principal).contains(&down) {
        return Err(bad(
            "The down payment must be below the selected principal.",
        ));
    }
    if !(0..=5000).contains(&bps) || !(0..MAX_PERIODS).contains(&grace) || bps == 0 && grace != 0 {
        return Err(bad(
            "Use a nominal annual rate from 0 to 50% and delay interest only on interest-bearing options.",
        ));
    }
    let terms = Terms { bps, yearly, grace };
    let financed = principal - down;
    let fixed = !request["count"].is_null();
    if fixed != request["payment_cents"].is_null() {
        return Err(bad(
            "Set the number of installments or the regular payment, one at a time.",
        ));
    }
    let (length, payment) = if fixed {
        let count = integer(request, "count")?;
        if !(1..=MAX_PERIODS.min(financed)).contains(&count) {
            return Err(bad(
                "Choose up to 120 installments with at least one cent of principal each.",
            ));
        }
        (count, terms.fixed_payment(financed, count))
    } else {
        let amount = integer(request, "payment_cents")?;
        if !(1..=100_000_000).contains(&amount) {
            return Err(bad("Use a positive regular payment within the plan limit."));
        }
        (MAX_PERIODS, amount)
    };
    let mut lines = Vec::new();
    let mut balance = financed;
    let mut total_interest = 0;
    for i in 1..=length {
        let fee = terms.interest(balance, i);
        let keep = if fixed { length - i } else { 0 };
        let paid = (payment - fee).min(balance - keep);
        if paid <= 0 {
            return Err(bad(
                "Choose a larger payment so each installment reduces principal.",
            ));
        }
        let due = date_for(first, frequency, i - 1)?;
        lines.push(json!({"number":i,"due_date":due,"opening_cents":balance,"principal_cents":paid,"interest_cents":fee,"amount_cents":paid+fee,"closing_cents":balance-paid}));
        total_interest += fee;
        balance -= paid;
        if balance == 0 {
            break;
        }
    }
    if balance != 0 {
        return Err(bad(
            "The selected payment does not repay the balance within 120 installments.",
        ));
    }
    if grace >= lines.len() as i64 {
        return Err(bad(
            "Delay interest for fewer than the total installments, or use a zero rate.",
        ));
    }
    let last = lines
        .last()
        .ok_or_else(|| bad("Choose a payment amount."))?;
    Ok(
        json!({"label":label,"frequency":frequency,"rate_bps":bps,"periods_per_year":yearly,"grace":grace,
      "first":first,"last":last["due_date"],"count":lines.len(),"down_cents":down,"principal_cents":principal,"financed_cents":financed,
      "interest_cents":total_interest,"total_cents":principal+total_interest,"regular_cents":lines[0]["amount_cents"],"last_cents":last["amount_cents"],"rows":lines}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn terms() -> Value {
        json!({"label":"Example","frequency":"monthly","first":"2024-01-31","down_cents":20000,"rate_bps":1200,"grace":0,"count":12})
    }
    fn calc(v: &Value, n: i64) -> ApiResult<Value> {
        calculate(v, n, NaiveDate::from_ymd_opt(2024, 1, 1).unwrap())
    }
    #[test]
    fn financing_periods_round_to_cents_anchor_month_end_and_conserve_principal() {
        let mut v = terms();
        let s = ok(calc(&v, 120000));
        assert_eq!(s["regular_cents"], 8885);
        assert_eq!(s["last_cents"], 8884);
        assert_eq!(s["interest_cents"], 6619);
        assert_eq!(s["total_cents"], 126619);
        assert_eq!(s["rows"][0]["interest_cents"], 1000);
        assert_eq!(s["rows"][1]["due_date"], "2024-02-29");
        assert_eq!(s["rows"][2]["due_date"], "2024-03-31");
        v["count"] = Value::Null;
        v["payment_cents"] = json!(8885);
        assert_eq!(ok(calc(&v, 120000)), s);
        v["grace"] = json!(1);
        v["payment_cents"] = json!(10000);
        let revised = ok(calc(&v, 120000));
        assert_eq!(revised["rows"][0]["interest_cents"], 0);
        assert_eq!(revised["rows"][1]["interest_cents"], 900);
    }
    #[test]
    fn financing_fixed_count_schedules_reconcile_through_rounding_and_delayed_interest() {
        let mut q = terms();
        q["down_cents"] = json!(0);
        for frequency in ["weekly", "biweekly", "monthly", "quarterly"] {
            q["frequency"] = json!(frequency);
            for amount in [1, 7, 119, 120, 127, 599, 10101, 100_000_000] {
                for count in [1, 3, 9, 60, 119, 120].into_iter().filter(|x| *x <= amount) {
                    for rate in [0, 1, 100, 1855, 5000] {
                        for delay in [0, count / 2, count - 1] {
                            if rate == 0 && delay != 0 {
                                continue;
                            }
                            q["rate_bps"] = json!(rate);
                            q["count"] = json!(count);
                            q["grace"] = json!(delay);
                            let s = ok(calc(&q, amount));
                            let lines = s["rows"].as_array().unwrap();
                            assert_eq!(lines.len(), count as usize);
                            let mut balance = amount;
                            let mut interest = 0;
                            for (i, row) in lines.iter().enumerate() {
                                let principal = ok(integer(row, "principal_cents"));
                                let fee = ok(integer(row, "interest_cents"));
                                assert!(principal > 0);
                                assert_eq!(row["opening_cents"], balance);
                                assert_eq!(row["amount_cents"], principal + fee);
                                if (i as i64) < delay {
                                    assert_eq!(fee, 0)
                                }
                                balance -= principal;
                                interest += fee;
                                assert_eq!(row["closing_cents"], balance);
                            }
                            assert_eq!(balance, 0);
                            assert_eq!(s["total_cents"], amount + interest);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn financing_rejects_negative_amortization_impossible_dates_and_conflicting_modes() {
        for (k, value) in [
            ("first", json!("2023-12-31")),
            ("first", json!("9999-12-31")),
            ("count", json!(121)),
            ("grace", json!(12)),
            ("grace", json!(-1)),
            ("down_cents", json!(120000)),
            ("payment_cents", json!(10000)),
            ("rate_bps", json!(5001)),
            ("frequency", json!("daily")),
        ] {
            let mut v = terms();
            v[k] = value;
            assert!(calc(&v, 120000).is_err(), "{v}");
        }
        let mut v = terms();
        v["count"] = Value::Null;
        for n in [0, 1, 1000, 1001] {
            v["payment_cents"] = json!(n);
            assert!(calc(&v, 120000).is_err())
        }
    }
}
