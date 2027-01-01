//! Shared price and usage calculation. Only positive savings consume one
//! use. A limit applies to the group of service codes across the whole term.
use super::*;
#[derive(Default)]
pub(super) struct Usage {
    pub(super) saved: i64,
    pub(super) counts: BTreeMap<String, i64>,
}
pub(super) fn line(
    c: &Connection,
    d: &Value,
    usage: &mut Usage,
    site: &Value,
    day: NaiveDate,
    raw: &str,
    billed: i64,
) -> ApiResult<Value> {
    let code = code(raw)?;
    if !(0..=100_000_000).contains(&billed) {
        return Err(bad("Check the original fee."));
    }
    let cap = d["cap_cents"].as_i64();
    let available = cap.map(|n| (n - usage.saved).max(0));
    let sites = d["sites"]
        .as_array()
        .ok_or_else(|| bad("Missing plan locations."))?;
    let group = d["groups"]
        .as_array()
        .ok_or_else(|| bad("Missing service groups."))?
        .iter()
        .find(|g| {
            g["codes"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x == &code))
        });
    let label = group.and_then(|g| g["label"].as_str()).unwrap_or("");
    let limit = group.and_then(|g| g["limit"].as_i64()).unwrap_or(0);
    let used = *usage.counts.get(label).unwrap_or(&0);
    let percent = |pct: i64| (billed * pct + 5000) / 10_000;
    let (source, discount) = if !sites.is_empty() && !sites.iter().any(|s| s["id"] == *site) {
        ("location", 0)
    } else if available == Some(0) {
        ("cap", 0)
    } else if limit > 0 && used >= limit {
        ("frequency", 0)
    } else if let Some(g) = group {
        let pct = basis(g, "discount_bps")?;
        (if pct == 0 { "excluded" } else { "group" }, percent(pct))
    } else if let Some(price) =
        fee_schedules::select(c, d, &code, day, billed)?["scheduled_cents"].as_i64()
    {
        ("schedule", (billed - price).max(0))
    } else {
        let pct = basis(d, "default_bps")?;
        (
            if pct == 0 { "no_benefit" } else { "standard" },
            percent(pct),
        )
    };
    let saved = discount.min(available.unwrap_or(discount)).min(billed);
    usage.saved += saved;
    if saved > 0 && !label.is_empty() {
        *usage.counts.entry(label.into()).or_default() += 1;
    }
    let remaining = if limit > 0 {
        Some((limit - used - i64::from(saved > 0)).max(0))
    } else {
        None
    };
    Ok(
        json!({"code":code,"fee_cents":billed,"discount_cents":saved,"net_cents":billed-saved,
   "source":source,"label":label,"uses_left":remaining,"capped":discount>saved,"cap_left_cents":cap.map(|n|(n-usage.saved).max(0))}),
    )
}
pub(super) async fn simulate(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["plan_id", "site_id", "service_date", "lines", "price"],
    )?;
    let c = lock(&db)?;
    let id = integer(&v, "plan_id")?;
    let plan = record(&c, PLAN, id)?;
    let d = &plan["definition"];
    choice(&v, "price", &["standard", "additional"])?;
    let price = if v["price"] == "standard" {
        integer(d, "price_cents")?
    } else {
        integer(d, "family_cents")?
    };
    let site = &v["site_id"];
    if !site.is_null() {
        reference(&c, &v, "site_id", "office_sites")?;
    }
    let day = canonical_day(text(&v, "service_date")?)?;
    let mut usage = Usage::default();
    let mut lines = vec![];
    let mut total = 0;
    for row in v["lines"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Enter one to 100 service lines."))?
    {
        object(row, &["code", "fee_cents"])?;
        let billed = integer(row, "fee_cents")?;
        lines.push(line(
            &c,
            d,
            &mut usage,
            site,
            day,
            text(row, "code")?,
            billed,
        )?);
        total += billed;
    }
    audit(&c, "sample_member_prices", PLAN, id)?;
    Ok(Json(
        json!({"plan_id":id,"service_date":day,"site_id":site,"lines":lines,"fees_cents":total,"savings_cents":usage.saved,
   "price_cents":price,"net_cents":total-usage.saved,"difference_cents":usage.saved-price}),
    ))
}
