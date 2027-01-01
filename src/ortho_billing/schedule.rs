//! Cent-accurate estimates for planned orthodontic production and patient installments.
use super::*;
use chrono::Duration;

pub(super) fn cents(v: &Value, key: &str) -> ApiResult<i64> {
    let n = integer(v, key)?;
    if !(0..=100_000_000).contains(&n) {
        return Err(bad("Use an amount from zero to 100,000,000 cents"));
    }
    Ok(n)
}
fn patient_schedule(v: &Value, patient: i64, start: NaiveDate) -> ApiResult<Vec<Value>> {
    let down = cents(v, "down_cents")?;
    if down > patient {
        return Err(bad("The expected down payment exceeds the patient share"));
    }
    let count = integer(v, "payments")?;
    let first = canonical_day(text(v, "first_due")?)?;
    if first < start {
        return Err(bad("Start payments on or after the local case start"));
    }
    choice(v, "frequency", &["monthly", "weekly", "biweekly"])?;
    if patient == down {
        if count != 0 {
            return Err(bad(
                "Use zero installments when there is no remaining patient share",
            ));
        }
        return Ok(if down == 0 {
            vec![]
        } else {
            vec![json!({"number":0,"due_date":start,"amount_cents":down,"kind":"down_payment"})]
        });
    }
    let mut schedule =
        payment_plans::build_schedule(first, text(v, "frequency")?, count, patient, down)?;
    if down > 0 {
        schedule[0]["due_date"] = json!(start);
    }
    for line in &schedule {
        canonical_day(text(line, "due_date")?)?;
    }
    Ok(schedule)
}

pub(super) fn calculate(v: &Value, case: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "start",
            "end",
            "total_cents",
            "placement_cents",
            "removal_cents",
            "visits",
            "primary_cents",
            "secondary_cents",
            "down_cents",
            "first_due",
            "frequency",
            "payments",
        ],
    )?;
    let start = canonical_day(text(v, "start")?)?;
    let end = canonical_day(text(v, "end")?)?;
    let days = (end - start).num_days();
    if days < 1 {
        return Err(bad(
            "The expected removal date must follow placement or transfer",
        ));
    }
    let total = cents(v, "total_cents")?;
    let placement = cents(v, "placement_cents")?;
    let removal = cents(v, "removal_cents")?;
    let primary = cents(v, "primary_cents")?;
    let secondary = cents(v, "secondary_cents")?;
    let visits = integer(v, "visits")?;
    if !(0..=240).contains(&visits) || visits >= days {
        return Err(bad("Use 0–240 visits, allowing one day between stages"));
    }
    let patient = total - primary - secondary;
    let visit_total = total - placement - removal;
    if total == 0 || visit_total < 0 || patient < 0 {
        return Err(bad(
            "Use a positive case fee. Stage amounts and estimated coverage cannot exceed it.",
        ));
    }
    if visit_total > 0 && (visits == 0 || visit_total < visits) {
        return Err(bad(
            "Allocate the visit amount across one or more visits of at least one cent",
        ));
    }
    let transfer = case["is_transfer"] == true;
    if transfer && placement != 0 {
        return Err(bad(
            "A transfer excludes placement at the prior office. Set placement to zero.",
        ));
    }
    let payments = patient_schedule(v, patient, start)?;
    let mut stages = vec![
        json!({"key":"start","title":if transfer{"Transfer"}else{"Placement"},"target":start,"amount_cents":placement}),
    ];
    for i in 1..=visits {
        let target = start + Duration::days((days * i + (visits + 1) / 2) / (visits + 1));
        let amount = visit_total / visits + i64::from(i <= visit_total % visits);
        stages.push(json!({"key":format!("visit-{i}"),"title":format!("Visit {i}"),"target":target,"amount_cents":amount}));
    }
    stages.push(json!({"key":"finish","title":"Removal","target":end,"amount_cents":removal}));
    Ok(
        json!({"terms":v,"patient_cents":patient,"visit_cents":visit_total,"days":days,"is_transfer":transfer,"stages":stages,"payments":payments}),
    )
}
