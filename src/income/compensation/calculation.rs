use super::*;
use history::key;

fn rounded(n: i128) -> ApiResult<i64> {
    let total = (n.abs() + 5_000) / 10_000 * n.signum();
    i64::try_from(total).map_err(|_| bad("Choose a shorter period to reduce the total."))
}
/// Keep the exact numerator through the tiers. Differences between rounded
/// cumulative earnings give penny-exact rows that sum to the printed share.
/// A negative period uses the first rate on the entire negative amount.
fn earned(terms: &Value, base: i64) -> ApiResult<(i64, Vec<Value>)> {
    let tiers = terms["tiers"]
        .as_array()
        .ok_or_else(|| bad("Missing rate tiers."))?;
    let mut bands = vec![];
    let mut numerator = 0i128;
    let mut total = 0;
    for (i, t) in tiers.iter().enumerate() {
        let start = integer(t, "from_cents")?;
        let upper = tiers
            .get(i + 1)
            .map(|r| integer(r, "from_cents"))
            .transpose()?;
        let rate = integer(t, "rate_bps")?;
        let slice = if base < 0 && i == 0 {
            base
        } else {
            (base.min(upper.unwrap_or(base)) - start).max(0)
        };
        numerator += i128::from(slice) * i128::from(rate);
        let next = rounded(numerator)?;
        bands.push(json!({"from_cents":start,"to_cents":upper,"rate_bps":rate,"base_cents":slice,"earned_cents":next-total}));
        total = next;
    }
    Ok((total, bands))
}
fn days(
    q: &Value,
    suggested: &BTreeSet<NaiveDate>,
    from: NaiveDate,
    through: NaiveDate,
) -> ApiResult<BTreeSet<NaiveDate>> {
    if q["days"].is_null() {
        if !optional(q, "day_reason")?.is_empty() {
            return Err(bad(
                "Enter the reviewed dates with the working-day explanation.",
            ));
        }
        return Ok(suggested.clone());
    }
    limited(q, "day_reason", 500)?;
    let mut reviewed = BTreeSet::new();
    for d in q["days"]
        .as_array()
        .filter(|a| a.len() <= 366)
        .ok_or_else(|| bad("Use up to 366 working dates."))?
    {
        let day = canonical_day(d.as_str().unwrap_or(""))?;
        if day < from || day > through || !reviewed.insert(day) {
            return Err(bad("Use distinct working dates within this period."));
        }
    }
    Ok(reviewed)
}
pub(super) fn build(c: &Connection, p: &Value, q: &Value) -> ApiResult<Value> {
    object(
        q,
        &[
            "from",
            "through",
            "profile_id",
            "days",
            "day_reason",
            "adjustment_cents",
            "adjustment_note",
        ],
    )?;
    let from = past_day(q, "from")?;
    let through = past_day(q, "through")?;
    if from > through || (through - from).num_days() >= 366 {
        return Err(bad("Select 1 to 366 past or current days."));
    }
    let name = text(p, "provider")?;
    let terms = &p["terms"];
    let adjustment = bounded(q, "adjustment_cents", -100_000_000, 100_000_000)?;
    let reason = if adjustment != 0 {
        limited(q, "adjustment_note", 500)?
    } else {
        if !optional(q, "adjustment_note")?.is_empty() {
            return Err(bad("Enter a nonzero pay adjustment with its reason."));
        }
        ""
    };
    let excluded = terms["exclude_codes"]
        .as_array()
        .ok_or_else(|| bad("Review the profile exclusions."))?
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    let mut activity = sources::collect(c, name, from, through)?;
    if activity.rows.len() > 20_000 {
        return Err(bad(
            "Choose a shorter period with at most 20,000 source events.",
        ));
    }
    let reviewed = days(q, &activity.working, from, through)?;
    let mut gross = 0;
    let mut adjustments = 0;
    let mut patient = 0;
    let mut insurance = 0;
    let mut lab = 0;
    let mut excluded_count = 0;
    for line in &mut activity.rows {
        if let Some(code) = line["code"].as_str()
            && excluded.contains(code.to_ascii_uppercase().as_str())
        {
            line["excluded"] = json!(true);
            excluded_count += 1;
            continue;
        }
        let n = integer(line, "amount_cents")?;
        match text(line, "kind")? {
            "production" => gross += n,
            "adjustment" => adjustments += n,
            "patient" => patient += n,
            "insurance" => insurance += n,
            "lab" => lab += n,
            _ => return Err(bad("Unrecognized compensation source.")),
        };
    }
    let net = gross + adjustments;
    let applied = patient + insurance;
    let base = match text(terms, "basis")? {
        "gross" => gross,
        "net" => net,
        "applied" => applied,
        _ => return Err(bad("Review this provider’s calculation method.")),
    };
    let (share, bands) = earned(terms, base)?;
    let guarantee = integer(terms, "daily_cents")? * reviewed.len() as i64;
    let protected = if guarantee > 0 {
        guarantee.max(share)
    } else {
        share
    };
    let deduction = rounded(i128::from(lab) * i128::from(key(terms, "lab_bps")))?;
    let estimate = protected - deduction + adjustment;
    let mut sheet = json!({"profile_id":p["id"],"version":p["version"],"provider":name,"from":from,"through":through,
        "terms":terms,"days":reviewed,"suggested_days":activity.working,"day_reason":optional(q,"day_reason")?,
        "items":activity.rows,"excluded_count":excluded_count,"gross_cents":gross,"offsets_cents":adjustments,
        "net_cents":net,"patient_cents":patient,"insurance_cents":insurance,"applied_cents":applied,
        "base_cents":base,"bands":bands,"share_cents":share,"guarantee_cents":guarantee,"protected_cents":protected,
        "lab_cents":lab,"lab_deduction_cents":deduction,"adjustment_cents":adjustment,"adjustment_note":reason,"estimate_cents":estimate});
    sheet["digest"] = json!(sha256_hex(&sheet.to_string()));
    Ok(sheet)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compensation_rounds_once_and_preserves_signed_periods() {
        let terms = json!({"tiers":[{"from_cents":0,"rate_bps":5000},{"from_cents":1,"rate_bps":5000},{"from_cents":11,"rate_bps":2500}]});
        for (base, total) in [
            (-3, -2),
            (-1, -1),
            (0, 0),
            (1, 1),
            (2, 1),
            (10, 5),
            (11, 6),
            (12, 6),
            (15, 7),
            (31, 11),
        ] {
            let Ok((share, bands)) = earned(&terms, base) else {
                panic!("Calculation failed")
            };
            assert_eq!(share, total);
            assert_eq!(
                bands.iter().map(|b| key(b, "earned_cents")).sum::<i64>(),
                total
            );
            assert_eq!(
                bands.iter().map(|b| key(b, "base_cents")).sum::<i64>(),
                base
            );
        }
    }
}
