use super::*;
pub(super) const FIELDS: &[&str] = &[
    "name",
    "dob",
    "age",
    "status",
    "phone",
    "email",
    "address",
    "city",
    "postal_code",
    "language",
    "text",
    "contact",
    "provider",
    "site",
    "family",
    "joined",
    "first",
    "last",
    "next",
    "next_provider",
    "missed",
    "recall",
    "recall_kind",
    "last_contact",
    "tasks",
    "coverage",
    "balance",
    "planned",
    "accepted",
    "completed",
];
const FILTERS: &[&str] = &[
    "search",
    "status",
    "provider",
    "site_id",
    "family",
    "contact",
    "city",
    "postal_code",
    "language",
    "text",
    "birthday",
    "age_min",
    "age_max",
    "visits",
    "first_from",
    "first_to",
    "last_from",
    "last_to",
    "next_from",
    "next_to",
    "joined_from",
    "joined_to",
    "recall",
    "recall_from",
    "recall_to",
    "next_provider",
    "open_tasks",
    "last_contact_from",
    "last_contact_to",
    "balance_min",
    "balance_max",
    "coverage",
    "plan_id",
    "code",
    "service",
    "code_from",
    "code_to",
];
fn allowed(role: &str, key: &str) -> ApiResult<()> {
    let kind = match key {
        "coverage" | "plan_id" => "enrollments",
        "balance" | "balance_min" | "balance_max" => "ledger",
        "planned" | "accepted" | "completed" | "service" | "code" | "code_from" | "code_to" => {
            "procedures"
        }
        _ => return Ok(()),
    };
    if !auth::can_read_kind(role, kind) {
        return Err(ApiError(
            StatusCode::FORBIDDEN,
            "These list fields are not available to this staff role".into(),
        ));
    }
    Ok(())
}
pub(super) fn check(role: &str, v: &Value) -> ApiResult<()> {
    object(v, &["columns", "filters", "sort", "descending"])?;
    let f = &v["filters"];
    object(f, FILTERS)?;
    let mut seen = BTreeSet::new();
    for col in v["columns"]
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| bad("Choose report columns"))?
    {
        let key = col
            .as_str()
            .filter(|s| FIELDS.contains(s) && seen.insert(*s))
            .ok_or_else(|| bad("Select each column once"))?;
        allowed(role, key)?;
    }
    if !seen.contains("name") || !seen.contains(text(v, "sort")?) || !v["descending"].is_boolean() {
        return Err(bad(
            "Include the patient name and sort using a displayed column",
        ));
    }
    for (key, val) in f.as_object().unwrap() {
        let key = key.as_str();
        allowed(role, key)?;
        match key {
            "age_min" | "age_max" => number(f, key, 0, 150)?,
            "birthday" => number(f, key, 1, 12)?,
            "site_id" => number(f, key, 0, i64::MAX)?,
            "plan_id" => number(f, key, 1, i64::MAX)?,
            "balance_min" | "balance_max" => number(f, key, -10_000_000_000, 10_000_000_000)?,
            "status" => choice(
                f,
                key,
                &["active", "inactive", "prospective", "archived", "deceased"],
            )?,
            "contact" => choice(
                f,
                key,
                &[
                    "phone",
                    "email",
                    "no_phone",
                    "no_email",
                    "neither",
                    "address",
                    "no_address",
                ],
            )?,
            "family" => choice(f, key, &["head", "dependent"])?,
            "open_tasks" => choice(f, key, &["yes", "no"])?,
            "text" => choice(f, key, &["yes", "no", "unknown"])?,
            "coverage" => choice(f, key, &["yes", "no"])?,
            "service" => choice(f, key, &["planned", "accepted", "completed", "outstanding"])?,
            "visits" => choice(
                f,
                key,
                &["never", "unbooked", "booked", "missed", "returning"],
            )?,
            "recall" => choice(
                f,
                key,
                &["overdue", "due_today", "open", "scheduled", "none"],
            )?,
            k if k.ends_with("_from") || k.ends_with("_to") => {
                canonical_day(text(f, k)?)?;
            }
            _ => {
                let s = text(f, key)?;
                if s.len() > 240 || s.chars().any(char::is_control) || val != s {
                    return Err(bad("Use short, single-line filters"));
                }
            }
        }
    }
    for key in [
        "first",
        "last",
        "next",
        "joined",
        "recall",
        "last_contact",
        "code",
    ] {
        if f[format!("{key}_from")]
            .as_str()
            .zip(f[format!("{key}_to")].as_str())
            .is_some_and(|(a, b)| a > b)
        {
            return Err(bad("A date range ends before it starts"));
        }
    }
    for key in ["age", "balance"] {
        if f[format!("{key}_min")]
            .as_i64()
            .zip(f[format!("{key}_max")].as_i64())
            .is_some_and(|(a, b)| a > b)
        {
            return Err(bad("The minimum exceeds the maximum"));
        }
    }
    Ok(())
}
fn number(v: &Value, k: &str, min: i64, max: i64) -> ApiResult<()> {
    if !(min..=max).contains(&integer(v, k)?) {
        return Err(bad(&format!("Check {k}")));
    }
    Ok(())
}
fn within(f: &Value, key: &str, day: Option<&str>) -> bool {
    let from = f[format!("{key}_from")].as_str();
    let to = f[format!("{key}_to")].as_str();
    (from.is_none() && to.is_none())
        || day.is_some_and(|date| from.is_none_or(|d| d <= date) && to.is_none_or(|d| d >= date))
}
fn number_match(f: &Value, key: &str, n: Option<i64>) -> bool {
    let low = f[format!("{key}_min")].as_i64();
    let high = f[format!("{key}_max")].as_i64();
    (low.is_none() && high.is_none())
        || n.is_some_and(|x| low.is_none_or(|i| i <= x) && high.is_none_or(|i| i >= x))
}
fn choice_match(f: &Value, key: &str, actual: &str) -> bool {
    f[key]
        .as_str()
        .is_none_or(|s| s.eq_ignore_ascii_case(actual))
}
fn present(row: &Value, k: &str) -> bool {
    row[k].as_str().is_some_and(|s| !s.trim().is_empty())
}
fn matches_row(r: &Value, f: &Value, today: &str) -> bool {
    for key in [
        "status",
        "family",
        "provider",
        "city",
        "language",
        "text",
        "next_provider",
    ] {
        if !choice_match(f, key, r[key].as_str().unwrap_or("")) {
            return false;
        }
    }
    if f["site_id"].is_i64() && f["site_id"] != r["site_id"] {
        return false;
    }
    if let Some(prefix) = f["postal_code"].as_str()
        && !r["postal_code"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .starts_with(&prefix.to_lowercase())
    {
        return false;
    }
    if let Some(term) = f["search"].as_str() {
        let term = term.to_lowercase();
        if r["id"].as_i64() != term.parse::<i64>().ok()
            && !["name", "email", "phone", "preferred_name"]
                .iter()
                .any(|&k| r[k].as_str().unwrap_or("").to_lowercase().contains(&term))
        {
            return false;
        }
    }
    if !number_match(f, "age", r["age"].as_i64())
        || !number_match(f, "balance", r["balance"].as_i64())
    {
        return false;
    }
    if f["birthday"].is_i64() && f["birthday"] != r["birthday"] {
        return false;
    }
    for key in ["first", "last", "next", "joined", "recall", "last_contact"] {
        if !within(f, key, r[key].as_str()) {
            return false;
        }
    }
    let phone = present(r, "phone");
    let email = present(r, "email");
    let ok = match f["contact"].as_str() {
        Some("phone") => phone,
        Some("email") => email,
        Some("neither") => !phone && !email,
        Some("no_phone") => !phone,
        Some("no_email") => !email,
        Some("address") => present(r, "street"),
        Some("no_address") => !present(r, "street"),
        _ => true,
    };
    if !ok {
        return false;
    }
    let visits = match f["visits"].as_str() {
        Some("never") => r["first"].is_null(),
        Some("returning") => r["last"].is_string(),
        Some("booked") => r["next"].is_string(),
        Some("unbooked") => r["next"].is_null(),
        Some("missed") => r["missed"] != 0,
        _ => true,
    };
    if !visits {
        return false;
    }
    let recall = r["recall"].as_str();
    let due = match f["recall"].as_str() {
        Some("open") => recall.is_some(),
        Some("overdue") => recall.is_some_and(|d| d < today),
        Some("due_today") => recall == Some(today),
        Some("scheduled") => r["scheduled"] == true,
        Some("none") => recall.is_none() && r["scheduled"] != true,
        _ => true,
    };
    if !due {
        return false;
    }
    if !choice_match(f, "open_tasks", if r["tasks"] == 0 { "no" } else { "yes" }) {
        return false;
    }
    if !choice_match(
        f,
        "coverage",
        if present(r, "coverage") { "yes" } else { "no" },
    ) {
        return false;
    }
    if let Some(id) = f["plan_id"].as_i64()
        && !r["plans"]
            .as_array()
            .is_some_and(|a| a.iter().any(|n| *n == id))
    {
        return false;
    }
    !["service", "code", "code_from", "code_to"]
        .iter()
        .any(|k| f.get(*k).is_some())
        || r["has_service"] == true
}
fn fields(patient: &Value, today: NaiveDate) -> ApiResult<Value> {
    let birth = patient["dob"].as_str().and_then(|s| canonical_day(s).ok());
    let phone = ["mobile_phone", "phone", "home_phone", "work_phone"]
        .iter()
        .find_map(|k| patient[*k].as_str().filter(|s| !s.trim().is_empty()))
        .unwrap_or("");
    let address = ["address", "address2", "city", "region", "postal_code"]
        .iter()
        .filter_map(|k| patient[*k].as_str().filter(|s| !s.trim().is_empty()))
        .collect::<Vec<_>>()
        .join(", ");
    let joined = patient["created_at"]
        .as_str()
        .and_then(clinical_history::clinical_day);
    Ok(
        json!({"id":integer(patient,"id")?,"name":text(patient,"name")?,"preferred_name":patient["preferred_name"],"status":patient["status"].as_str().unwrap_or("active"),
  "phone":phone,"email":patient["email"],"address":address,"street":patient["address"],"city":patient["city"],"postal_code":patient["postal_code"],"language":patient["language"],
  "text":patient["consent_text"].as_str().unwrap_or("unknown"),"contact":patient["contact_preference"],"dob":patient["dob"],"age":birth.and_then(|d|today.years_since(d)),"birthday":birth.map(|d|d.month()),
  "family":if patient["guarantor_id"].is_i64(){"dependent"}else{"head"},"provider":patient["primary_provider"],"joined":joined,
  "site_id":0,"site":"Unassigned","tasks":0,"scheduled":false,"missed":0,"balance":0,"coverage":"","plans":[],"planned":0,"accepted":0,"completed":0}),
    )
}
fn increment(r: &mut Value, k: &str, n: i64) -> ApiResult<()> {
    r[k] = json!(
        integer(r, k)?
            .checked_add(n)
            .ok_or_else(|| bad("Report value overflow"))?
    );
    Ok(())
}
fn fill(
    c: &Connection,
    role: &str,
    f: &Value,
    rows: &mut BTreeMap<i64, Value>,
    now: NaiveDateTime,
) -> ApiResult<()> {
    let mut sites = BTreeMap::new();
    for site in list(c, "office_sites")? {
        sites.insert(integer(&site, "id")?, site["name"].clone());
    }
    let mut plans = BTreeMap::new();
    if auth::can_read_kind(role, "enrollments") {
        for plan in list(c, "insurance_plans")? {
            plans.insert(
                integer(&plan, "id")?,
                format!(
                    "{} · {}",
                    text(&plan, "carrier")?,
                    text(&plan, "plan_name")?
                ),
            );
        }
    }
    for kind in [
        "patient_sites",
        "appointments",
        "recalls",
        "tasks",
        "communications",
        "enrollments",
        "ledger",
        "procedures",
    ] {
        if !auth::can_read_kind(role, kind) {
            continue;
        }
        for record in list(c, kind)? {
            let Some(r) = record["patient_id"]
                .as_i64()
                .and_then(|pid| rows.get_mut(&pid))
            else {
                continue;
            };
            let status = record["status"].as_str().unwrap_or("");
            match kind {
                "patient_sites" if date(&record, "effective")? <= now.date() => {
                    let id = record["site_id"].as_i64().unwrap_or(0);
                    r["site_id"] = json!(id);
                    r["site"] = sites.get(&id).cloned().unwrap_or(json!("Unassigned"));
                }
                "appointments" => {
                    let start = timestamp(&record, "start")?;
                    let day = start.date().to_string();
                    if status == "completed" && start <= now {
                        if r["first"].as_str().is_none_or(|d| d > day.as_str()) {
                            r["first"] = json!(day)
                        }
                        if r["last"].as_str().is_none_or(|d| d < day.as_str()) {
                            r["last"] = json!(day)
                        }
                    } else if status == "broken" {
                        increment(r, "missed", 1)?
                    } else if matches!(status, "scheduled" | "arrived" | "seated")
                        && timestamp(&record, "end")? > now
                        && r["next_start"]
                            .as_str()
                            .is_none_or(|s| s > record["start"].as_str().unwrap_or_default())
                    {
                        r["next_start"] = record["start"].clone();
                        r["next"] = json!(day);
                        r["next_provider"] = record["provider"].clone();
                    }
                }
                "recalls" => {
                    if status == "scheduled" {
                        r["scheduled"] = json!(true)
                    }
                    if status == "due" {
                        let day = text(&record, "due_date")?;
                        if r["recall"].as_str().is_none_or(|s| s > day) {
                            r["recall"] = json!(day);
                            r["recall_kind"] = record["kind"].clone();
                        }
                    }
                }
                "tasks" if status != "done" => increment(r, "tasks", 1)?,
                "communications" => {
                    if let Some(day) = record["created_at"]
                        .as_str()
                        .and_then(clinical_history::clinical_day)
                        .map(|d| d.to_string())
                        && r["last_contact"].as_str().is_none_or(|s| s < day.as_str())
                    {
                        r["last_contact"] = json!(day)
                    }
                }
                "ledger" if accounts::ledger_day(&record)? <= now.date() => {
                    increment(r, "balance", integer(&record, "amount_cents")?)?
                }
                "enrollments" if finance::coverage_contains(&record, now.date())? => {
                    let plan = integer(&record, "plan_id")?;
                    if let Some(name) = plans.get(&plan) {
                        let old = r["coverage"].as_str().unwrap_or("");
                        r["coverage"] = if old.is_empty() {
                            json!(name)
                        } else {
                            json!(format!("{old}, {name}"))
                        };
                        r["plans"].as_array_mut().unwrap().push(json!(plan));
                    }
                }
                "procedures" if matches!(status, "planned" | "accepted" | "completed") => {
                    increment(r, status, 1)?;
                    let day = record[if status == "completed" {
                        "completed_at"
                    } else {
                        "created_at"
                    }]
                    .as_str()
                    .and_then(clinical_history::clinical_day)
                    .map(|d| d.to_string());
                    let phase = match f["service"].as_str() {
                        Some("outstanding") => status != "completed",
                        Some(state) => state == status,
                        None => true,
                    };
                    if phase
                        && choice_match(f, "code", record["code"].as_str().unwrap_or(""))
                        && within(f, "code", day.as_deref())
                    {
                        r["has_service"] = json!(true)
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
fn compare(a: &Value, b: &Value) -> std::cmp::Ordering {
    if a.is_null() || b.is_null() {
        return a.is_null().cmp(&b.is_null());
    }
    if let (Some(left), Some(right)) = (a.as_i64(), b.as_i64()) {
        return left.cmp(&right);
    }
    a.as_str()
        .unwrap_or_default()
        .to_lowercase()
        .cmp(&b.as_str().unwrap_or_default().to_lowercase())
}
pub(super) fn build(c: &Connection, role: &str, v: &Value) -> ApiResult<Value> {
    check(role, v)?;
    let now = Local::now().naive_local();
    let today = now.date().to_string();
    let mut patients = BTreeMap::new();
    for p in list(c, "patients")? {
        patients.insert(integer(&p, "id")?, fields(&p, now.date())?);
    }
    fill(c, role, &v["filters"], &mut patients, now)?;
    let mut rows = vec![];
    let mut status = vec![];
    for row in patients
        .into_values()
        .filter(|r| matches_row(r, &v["filters"], &today))
    {
        let mut item = json!({"id":row["id"],"eligible":matches!(row["status"].as_str(),Some("active"|"prospective"))});
        for col in v["columns"].as_array().unwrap() {
            let k = col.as_str().unwrap();
            item[k] = row[k].clone();
        }
        status.push(json!([row["id"], row["status"], row["text"], row["tasks"]]));
        rows.push(item);
    }
    let sort = text(v, "sort")?;
    rows.sort_by(|a, b| {
        let ordering = compare(&a[sort], &b[sort]);
        let primary = if v["descending"] == true && !a[sort].is_null() && !b[sort].is_null() {
            ordering.reverse()
        } else {
            ordering
        };
        primary
            .then_with(|| compare(&a["name"], &b["name"]))
            .then_with(|| compare(&a["id"], &b["id"]))
    });
    let digest = sha256_hex(&json!([v, role, today, rows, status]).to_string());
    Ok(json!({"day":today,"digest":digest,"columns":v["columns"],"total":rows.len(),"rows":rows}))
}
