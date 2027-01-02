//! Conservative, read-only matching of an individual/family dental calendar
//! benefit and (only when unambiguous) its remaining individual amount.
//! Never infer a network, service year, percentage or procedure coverage.
use super::*;
type Group = (String, String, String);
type Rows<'a> = Vec<(usize, &'a Value)>;

fn group_key(b: &Value) -> Group {
    let s = |key: &str| b[key].as_str().unwrap_or_default().trim().to_owned();
    (s("network"), s("insurance_type"), s("plan"))
}
fn candidate(b: &Value) -> bool {
    matches!(b["code"].as_str(), Some("F" | "C"))
        && matches!(b["network"].as_str(), Some("Y" | "N"))
        && matches!(b["level"].as_str(), Some("IND" | "FAM"))
        && b["services"] == json!(["35"])
        && b["amount_cents"]
            .as_i64()
            .is_some_and(|n| (0..=100_000_000).contains(&n))
        && b["rate_basis_points"].is_null()
        && b["quantity_kind"] == ""
        && b["quantity"] == ""
        && b["authorization"] == ""
        && b["notes"] == json!([])
        && b["qualified"] == false
}
fn unique(rows: &Rows<'_>, period: &str) -> Result<(usize, i64), &'static str> {
    let mut entries = rows.iter().filter(|(_, b)| b["period"] == period);
    let Some((idx, b)) = entries.next() else {
        return Err(if period == "23" {
            "No calendar-year amount."
        } else {
            "No matching remaining amount."
        });
    };
    if entries.next().is_some() {
        return Err("Multiple amounts for this period. Review the response manually.");
    }
    if !candidate(b) {
        return Err("Review additional qualifiers, notes or limits with the payer.");
    }
    Ok((*idx, b["amount_cents"].as_i64().unwrap()))
}

fn outside(
    b: &Value,
    rows: &Rows<'_>,
    deductible: bool,
    annual: i64,
) -> Result<Value, &'static str> {
    if rows
        .iter()
        .any(|(_, e)| !matches!(e["period"].as_str(), Some("23" | "29")))
    {
        return Err("Several periods could apply to the remaining amount.");
    }
    let (idx, left) = unique(rows, "29")?;
    if left > annual {
        return Err("The remaining amount exceeds the calendar-year amount.");
    }
    if b["review_claims"] != 0
        || b["earlier_period_entries"] != 0
        || b["different_subscriber"] == true
        || b["review_external"].as_i64().is_some_and(|n| n != 0)
    {
        return Err("Resolve subscriber, claim and prior period warnings first.");
    }
    if b["claims"]
        .as_array()
        .is_none_or(|l| l.iter().any(|v| v["pending"] == true))
    {
        return Err("Resolve this member’s pending claims before using the remaining amount.");
    }
    let individual = &b["individual"];
    if deductible && individual["unknown_deductibles"] != 0 {
        return Err("A paid claim is missing a deductible breakdown.");
    }
    let (total_key, external_key) = if deductible {
        ("met_cents", "deductible_cents")
    } else {
        ("used_cents", "used_cents")
    };
    let current = b["outside"][external_key].as_i64().unwrap_or_default();
    // The existing year's individual total already contains this outside
    // entry, paid claims and possibly another enrollment for the same member.
    // Only replace this entry. Leave all other usage intact.
    let accounted = individual[total_key]
        .as_i64()
        .ok_or("Review current usage.")?
        - current;
    if accounted < 0 || annual - left < accounted {
        return Err("The payer amount conflicts with recorded payments or other usage.");
    }
    let proposed = annual - left - accounted;
    Ok(
        json!({"remaining_line":idx,"remaining_cents":left,"accounted_cents":accounted,"before_cents":current,
               "after_cents":proposed,"changed":current!=proposed}),
    )
}

fn fields(group: &Rows<'_>, b: &Value) -> Vec<Value> {
    let mut fields = vec![];
    for (level, code, key, cap, name) in [
        (
            "IND",
            "F",
            "maximum",
            "annual_max_cents",
            "Individual annual maximum",
        ),
        (
            "IND",
            "C",
            "deductible",
            "deductible_cents",
            "Individual deductible",
        ),
        (
            "FAM",
            "F",
            "family_maximum",
            "annual_max_cents",
            "Family annual maximum",
        ),
        (
            "FAM",
            "C",
            "family_deductible",
            "deductible_cents",
            "Family deductible",
        ),
    ] {
        let rows: Rows<'_> = group
            .iter()
            .copied()
            .filter(|(_, e)| e["level"] == level && e["code"] == code)
            .collect();
        if rows.is_empty() {
            continue;
        }
        let old = if level == "IND" {
            &b["individual"][cap]
        } else {
            &b["family"][cap]
        };
        let mut line =
            json!({"key":key,"label":name,"before_cents":old,"shared":true,"changed":false});
        match unique(&rows, "23") {
            Err(message) => {
                line["issue"] = json!(message);
                fields.push(line);
            }
            Ok((num, annual)) => {
                let changed = *old != annual;
                line["annual_line"] = json!(num);
                line["after_cents"] = json!(annual);
                line["changed"] = json!(changed);
                fields.push(line);
                if level == "IND" && rows.iter().any(|(_, e)| e["period"] == "29") {
                    let deductible = code == "C";
                    let mut usage = outside(b, &rows, deductible, annual)
                        .unwrap_or_else(|s| json!({"issue":s,"changed":false}));
                    usage["annual_line"] = json!(num);
                    usage["annual_cents"] = json!(annual);
                    usage["shared"] = json!(false);
                    usage["key"] = json!(if deductible {
                        "outside_met"
                    } else {
                        "outside_used"
                    });
                    usage["label"] = json!(if deductible {
                        "Deductible met elsewhere"
                    } else {
                        "Benefits used elsewhere"
                    });
                    if changed {
                        usage["requires"] = json!(key);
                    }
                    fields.push(usage);
                }
            }
        }
    }
    fields
}

pub(super) fn options(reply: &Value, b: &Value) -> ApiResult<Value> {
    let mut groups: BTreeMap<Group, Rows<'_>> = BTreeMap::new();
    let mut manual = Vec::new();
    for (i, eb) in reply["benefits"]
        .as_array()
        .ok_or_else(|| bad("Review the 271 response."))?
        .iter()
        .enumerate()
    {
        if !matches!(eb["code"].as_str(), Some("F" | "C")) {
            continue;
        }
        let num = i + 1;
        let key = group_key(eb);
        if eb["services"] != json!(["35"])
            || !matches!(eb["level"].as_str(), Some("IND" | "FAM"))
            || !matches!(key.0.as_str(), "Y" | "N")
        {
            manual.push(num);
            continue;
        }
        groups.entry(key).or_default().push((num, eb));
    }
    let options=groups.into_iter().enumerate().map(|(index,((network,kind,name),rows))|{
        let fields=fields(&rows,b);
        let lines=rows.iter().map(|(i,x)|json!({"index":i,"eb":x})).collect::<Vec<_>>();
        json!({"id":index+1,"network":network,"insurance_type":kind,"plan":name,"fields":fields,"lines":lines})
    }).collect::<Vec<_>>();
    Ok(json!({"groups":options,"manual":manual}))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn payer(remaining: i64) -> Value {
        json!({"level":"IND","services":["35"],"code":"F","network":"Y","period":"29","amount_cents":remaining,
          "qualified":false,"quantity_kind":"","quantity":"","authorization":"","notes":[]})
    }
    fn prior() -> Value {
        json!({"individual":{"used_cents":47000,"met_cents":4200,"unknown_deductibles":0},
       "outside":{"used_cents":21000,"deductible_cents":1000},"claims":[{"pending":false}],"earlier_period_entries":0,
       "review_claims":0,"different_subscriber":false})
    }
    #[test]
    fn payer_benefits_subtract_internal_and_other_known_usage_and_replace_only_external_amounts() {
        let b = prior();
        let limit = payer(135000);
        let w = outside(&b, &vec![(5, &limit)], false, 180000).unwrap();
        assert_eq!(w["accounted_cents"], 26000);
        assert_eq!(w["after_cents"], 19000);
        let d = payer(2400);
        let w = outside(&b, &vec![(8, &d)], true, 6500).unwrap();
        assert_eq!(w["accounted_cents"], 3200);
        assert_eq!(w["after_cents"], 900);
        let inconsistent = payer(175000);
        assert!(outside(&b, &vec![(5, &inconsistent)], false, 180000).is_err());
        assert!(outside(&b, &vec![(5, &inconsistent)], false, 0).is_err());
    }
    #[test]
    fn payer_benefits_hold_remaining_when_claims_are_pending_or_deductible_is_unknown() {
        let mut b = prior();
        let line = payer(1000);
        let rows = vec![(3, &line)];
        b["claims"][0]["pending"] = json!(true);
        assert!(outside(&b, &rows, false, 180000).is_err());
        b["claims"][0]["pending"] = json!(false);
        b["individual"]["unknown_deductibles"] = json!(1);
        assert!(outside(&b, &rows, true, 7500).is_err());
        assert!(outside(&b, &rows, false, 180000).is_ok());
    }
}
