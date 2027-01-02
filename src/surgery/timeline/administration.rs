//! Document administrations already performed. Aggregate compatible entries
//! in integer millionths of their original unit. Gas settings are intervals,
//! never summed or extrapolated into an amount delivered.
use super::*;
pub(in crate::surgery) mod panels;
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .merge(panels::routes())
        .route("/api/surgery/administration", post(sign))
        .route(
            "/surgery-agents.js",
            asset(
                "text/javascript",
                include_str!("../../../static/surgery-agents.js"),
            ),
        )
}
const SCALE: i64 = 1_000_000;
pub(in crate::surgery) const UNITS: &[&str] = &[
    "mg",
    "mcg",
    "g",
    "mL",
    "L",
    "units",
    "cartridge",
    "tablet",
    "puff",
    "drop",
    "ampule",
];
pub(in crate::surgery) const SETTINGS: &[&str] = &["%", "L/min"];
fn number(s: &str) -> ApiResult<i64> {
    let (a, b) = s.split_once('.').unwrap_or((s, ""));
    if a.is_empty()
        || a.len() > 6
        || b.len() > 6
        || s.ends_with('.')
        || !a.bytes().chain(b.bytes()).all(|x| x.is_ascii_digit())
    {
        return Err(bad(
            "Use a positive decimal, up to six digits on each side of the point.",
        ));
    }
    let value = a.parse::<i64>().unwrap() * SCALE + format!("{b:0<6}").parse::<i64>().unwrap();
    if value == 0 {
        return Err(bad("Enter a positive recorded amount."));
    }
    Ok(value)
}
fn decimal(value: i64) -> String {
    format!("{}.{:06}", value / SCALE, value % SCALE)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .into()
}
fn label<'a>(v: &'a Value, k: &str, max: usize, required: bool) -> ApiResult<&'a str> {
    let value = input(v, k, max, required)?;
    if value.chars().any(|c| c.is_control()) {
        return Err(bad("Use a single line for each administration field."));
    }
    Ok(value)
}
fn stock(c: &Connection, case: &Value, v: &Value) -> ApiResult<Value> {
    if v["use_id"].is_null() {
        return Ok(Value::Null);
    }
    let m = on_patient(
        c,
        integer(case, "patient_id")?,
        "supply_moves",
        integer(v, "use_id")?,
    )?;
    if m["kind"] != "use"
        || integer(&m, "change")? >= 0
        || m["appointment_id"] != case["appointment_id"]
    {
        return Err(bad(
            "Choose a material use recorded for this patient and visit.",
        ));
    }
    let lot = record(c, "supply_lots", integer(&m, "lot_id")?)?;
    Ok(
        json!({"id":m["id"],"name":m["name"],"batch":m["batch"],"sku":lot["sku"],"expiry":lot["expiry"],"lot_id":m["lot_id"]}),
    )
}
fn definition(v: &Value) -> ApiResult<Value> {
    choice(v, "category", &["medication", "local", "fluid", "gas"])?;
    let gas = text(v, "category")? == "gas";
    choice(v, "unit", if gas { SETTINGS } else { UNITS })?;
    Ok(
        json!({"category":text(v,"category")?,"unit":text(v,"unit")?,"name":label(v,"name",150,true)?,
       "formulation":label(v,"formulation",200,!gas)?,"route":label(v,"route",120,true)?}),
    )
}
fn agent(v: &Value) -> ApiResult<Value> {
    object(
        v,
        &[
            "name",
            "category",
            "formulation",
            "amount",
            "unit",
            "route",
            "site",
            "provider",
            "lot",
            "expiry",
        ],
    )?;
    let mut out = definition(v)?;
    for (k, max, required) in [
        ("amount", 13, true),
        ("site", 200, false),
        ("provider", 150, true),
        ("lot", 120, false),
        ("expiry", 10, false),
    ] {
        out[k] = json!(label(v, k, max, required)?);
    }
    let value = number(text(&out, "amount")?)?;
    if out["unit"] == "%" && value > 100 * SCALE {
        return Err(bad("Check the percentage scale."));
    }
    if let Some(expiry) = out["expiry"].as_str().filter(|s| !s.is_empty()) {
        canonical_day(expiry)?;
        if out["lot"] == "" {
            return Err(bad("Include the recorded lot with its expiration date."));
        }
    }
    Ok(out)
}
fn header(r: &Value) -> String {
    let a = &r["agent"];
    let mut rows = vec![format!(
        "{} · {} · {} {}",
        r["at"].as_str().unwrap().replace('T', " "),
        a["name"].as_str().unwrap(),
        a["amount"].as_str().unwrap(),
        a["unit"].as_str().unwrap()
    )];
    if a["category"] == "gas" {
        if let Some(end) = r["until"].as_str() {
            rows.push(format!(
                "Stopped · {} · {} min",
                end.replace('T', " "),
                r["minutes"]
            ));
        } else {
            rows.push("End time not recorded".to_string());
        }
    }
    rows.push(format!(
        "Route · {} · Administered by {}",
        a["route"].as_str().unwrap(),
        a["provider"].as_str().unwrap()
    ));
    for (k, name) in [
        ("formulation", "Formulation"),
        ("site", "Site"),
        ("lot", "Lot"),
        ("expiry", "Expiry"),
    ] {
        if let Some(s) = a[k].as_str().filter(|s| !s.is_empty()) {
            rows.push(format!("{name} · {s}"));
        }
    }
    if let Some(id) = r["stock"]["id"].as_i64() {
        rows.push(format!(
            "Material use #{id} · {} · Lot {}",
            r["stock"]["name"].as_str().unwrap_or_default(),
            r["stock"]["batch"].as_str().unwrap_or_default()
        ));
    }
    if let Some(s) = r["notes"].as_str().filter(|s| !s.is_empty()) {
        rows.push(s.into());
    }
    if let Some(name) = r["panel"]["title"].as_str() {
        rows.push(format!(
            "Panel · {name} · Version {}",
            r["panel"]["version"]
        ));
    }
    rows.join("\n")
}
fn details(
    c: &Connection,
    case: &Value,
    v: &Value,
    items: &BTreeMap<i64, Value>,
    prior: Option<&Value>,
) -> ApiResult<Value> {
    let a = agent(&v["agent"])?;
    let gas = a["category"] == "gas";
    let title = match text(&a, "category")? {
        "gas" => "Gas setting",
        "local" => "Local anesthetic",
        "fluid" => "Fluid recorded",
        _ => "Medication recorded",
    };
    let when = checked_time(case, text(v, "at")?)?;
    let mut entry = json!({"title":title,"action":"administration","at":text(v,"at")?,"service_date":when.date(),"agent":a,"notes":input(v,"notes",2000,false)?,
    "stock":stock(c,case,v)?});
    entry["panel"] = panels::selected(c, v, &a)?;
    if !entry["stock"].is_null()
        && (a["lot"] != "" && a["lot"] != entry["stock"]["batch"]
            || a["expiry"] != "" && a["expiry"] != entry["stock"]["expiry"])
    {
        return Err(conflict(
            "The lot or expiration date differs from the linked material use.",
        ));
    }
    if !v["until"].is_null() {
        if !gas {
            return Err(bad("Record an end time only for a gas setting."));
        }
        let end = checked_time(case, text(v, "until")?)?;
        if end <= when {
            return Err(bad("Use a stop time after the recorded start."));
        }
        entry["until"] = json!(text(v, "until")?);
        entry["minutes"] = json!((end - when).num_minutes());
    }
    if !v["repeat_id"].is_null() {
        let earlier = items
            .get(&integer(v, "repeat_id")?)
            .ok_or_else(|| conflict("The selected administration changed."))?;
        if prior.is_some()
            || earlier["action"] != "administration"
            || timestamp(earlier, "at")? >= when
            || ["category", "name", "unit", "formulation", "route"]
                .iter()
                .any(|key| earlier["agent"][*key] != a[*key])
        {
            return Err(bad(
                "A repeat must have the same agent, formulation, route and unit at a later recorded time.",
            ));
        }
        entry["repeat_id"] = v["repeat_id"].clone();
    }
    entry["surgery_summary"] = json!(header(&entry));
    Ok(entry)
}
fn close_gas(case: &Value, v: &Value, old: &Value) -> ApiResult<Value> {
    if old["action"] != "administration"
        || old["agent"]["category"] != "gas"
        || old["until"].is_string()
    {
        return Err(conflict("Select a gas setting with no recorded end time."));
    }
    let when = timestamp(old, "at")?;
    let end = checked_time(case, text(v, "until")?)?;
    if end <= when {
        return Err(bad("Record a stop after the gas start."));
    }
    let mut entry = json!({});
    for key in [
        "title",
        "action",
        "at",
        "service_date",
        "agent",
        "notes",
        "stock",
        "panel",
        "repeat_id",
    ] {
        entry[key] = old[key].clone();
    }
    entry["until"] = json!(text(v, "until")?);
    entry["minutes"] = json!((end - when).num_minutes());
    entry["ended"] = json!(true);
    entry["surgery_summary"] = json!(header(&entry));
    Ok(entry)
}
pub(super) fn totals(items: &BTreeMap<i64, Value>) -> ApiResult<Value> {
    let mut amounts = BTreeMap::<Vec<String>, (i64, i64)>::new();
    let mut given = BTreeSet::new();
    let mut gases = BTreeMap::<String, Vec<(&str, Option<&str>)>>::new();
    let mut pending = 0;
    for row in items.values().filter(|r| r["action"] == "administration") {
        let r = &row["agent"];
        let time = text(row, "at")?;
        let name = text(r, "name")?;
        if r["category"] == "gas" {
            let stop = row["until"].as_str();
            if stop.is_none() {
                pending += 1;
            }
            gases
                .entry(name.to_lowercase())
                .or_default()
                .push((time, stop));
        } else {
            let key = ["name", "category", "formulation", "unit", "route"]
                .iter()
                .map(|k| text(r, k).map(str::to_owned))
                .collect::<ApiResult<Vec<_>>>()?;
            if !given.insert((time, key.clone(), optional(r, "site")?)) {
                return Err(conflict(
                    "This agent, unit, site and minute are already documented. Review the original entry.",
                ));
            }
            let sum = amounts.entry(key).or_default();
            sum.0 = sum
                .0
                .checked_add(number(text(r, "amount")?)?)
                .ok_or_else(|| bad("Recorded total is too large."))?;
            sum.1 += 1;
        }
    }
    for rows in gases.values_mut() {
        rows.sort_unstable();
        if rows
            .windows(2)
            .any(|pair| pair[0].1.is_none_or(|t| t > pair[1].0))
        {
            return Err(conflict(
                "Recorded settings for the same gas cannot overlap. Review end times.",
            ));
        }
    }
    let totals=amounts.iter().map(|(key,(value,count))|json!({"name":key[0],"category":key[1],"formulation":key[2],"unit":key[3],"route":key[4],"count":count,"total":decimal(*value)})).collect::<Vec<_>>();
    Ok(json!({"amounts":totals,"open_gases":pending}))
}
async fn sign(
    State(db): State<Db>,
    h: HeaderMap,
    Json(mut v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let ending = v["action"] == "stop";
    let mut keys = vec![
        "case_id",
        "evaluation_id",
        "revision",
        "patient_id",
        "identity",
        "action",
        "supersedes_id",
        "until",
        "request_id",
        "confirm",
    ];
    if !ending {
        if v["action"] != "administration" {
            return Err(bad("Choose an administration to record."));
        }
        keys.extend([
            "panel",
            "agent",
            "at",
            "reason",
            "notes",
            "repeat_id",
            "use_id",
        ]);
    }
    object(&v, &keys)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    auth::permissions::guard(&tx, EVENT, None, &v)?;
    let (fp, replay) = signed_attempt(&tx, EVENT, &v)?;
    if let Some(r) = replay {
        return Ok(Json(r));
    }
    let mut case = active_case(&tx, &v)?;
    checked_patient(&tx, &case, &v)?;
    let items = active_entries(&tx, &case)?;
    if ending {
        v["action"] = json!("administration");
        v["reason"] = json!("Recorded gas end time");
    }
    let previous = change(&items, &v)?;
    let mut entry = if ending {
        close_gas(
            &case,
            &v,
            previous.ok_or_else(|| bad("Choose an active gas setting."))?,
        )?
    } else {
        details(&tx, &case, &v, &items, previous)?
    };
    stamp(&mut entry, &case, &v, fp)?;
    let saved = append(&tx, &mut case, items, entry)?;
    tx.commit()?;
    Ok(Json(saved))
}
