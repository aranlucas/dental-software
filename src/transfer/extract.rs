use super::*;
const CHARGES: &[&str] = &["external_id", "line_id", "aging_date", "amount"];
const CARE: &[&str] = &[
    "external_id",
    "record_id",
    "type",
    "description",
    "code",
    "tooth",
    "surfaces",
    "fee",
    "priority",
    "provider",
    "operatory",
    "start",
    "end",
    "confirmation",
    "due_date",
    "interval_months",
    "service_ids",
    "recall_id",
];
const HISTORY: &[&str] = &[
    "external_id",
    "record_id",
    "record_type",
    "service_date",
    "source",
    "provider",
    "description",
    "tooth",
    "surfaces",
    "code",
    "body",
];
fn external(id: i64) -> String {
    format!("P{id}")
}
fn dollars(cents: i64) -> String {
    let n = cents.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if cents < 0 { "-" } else { "" },
        n / 100,
        n % 100
    )
}
fn fits(v: &Value, max: usize) -> bool {
    v.as_object().is_some_and(|r| {
        r.iter().all(|(k, v)| {
            if k == "body" {
                return v
                    .as_str()
                    .is_none_or(|s| s.len() < 10000 && !s.contains('\0'));
            }
            v.as_str()
                .is_none_or(|s| s.len() <= max && !s.chars().any(char::is_control))
        })
    })
}
fn roster(c: &Connection, patients: &[Value], out: &mut Output) -> ApiResult<()> {
    let mut rows = vec![];
    for p in patients {
        let id = integer(p, "id")?;
        let mut r = json!({"external_id":external(id)});
        if let Some(head) = p["guarantor_id"].as_i64() {
            r["guarantor_id"] = json!(external(head));
        }
        for &key in &migration::KEYS[2..] {
            if let Some(s) = p[key].as_str().filter(|x| !x.trim().is_empty()) {
                r[key] = json!(s)
            }
        }
        if migration::clean(c, &r).is_err() {
            out.warn("patients",id,"Check roster fields before import. The current chart fails new patient validation.");
        }
        rows.push(r);
    }
    rows.sort_by_key(|r| r["guarantor_id"].is_string());
    csv::save(out, "01-roster", migration::KEYS, &rows, false)
}
fn balances(
    c: &Connection,
    today: NaiveDate,
    out: &mut Output,
    totals: &mut Value,
) -> ApiResult<()> {
    let mut cents = 0_i64;
    let mut lines = BTreeMap::new();
    for row in list(c, "ledger")? {
        if accounts::ledger_day(&row)? > today {
            continue;
        }
        let id = integer(&row, "id")?;
        let n = integer(&row, "amount_cents")?;
        cents = cents
            .checked_add(n)
            .ok_or_else(|| bad("Balance total overflow"))?;
        lines.insert(
            id,
            (
                integer(&row, "patient_id")?,
                n,
                accounts::aging_key(&row)
                    .map(str::to_owned)
                    .unwrap_or(accounts::ledger_day(&row)?.to_string()),
            ),
        );
    }
    for alloc in list(c, "allocations")? {
        if !accounts::allocation_active(&alloc, today)? {
            continue;
        }
        let debit = integer(&alloc, "charge_id")?;
        let credit = integer(&alloc, "credit_id")?;
        let n = integer(&alloc, "amount_cents")?;
        let pid = integer(&alloc, "patient_id")?;
        if !lines.contains_key(&debit) || !lines.contains_key(&credit) {
            continue;
        }
        for (key, sign) in [(debit, 1), (credit, -1)] {
            let entry = lines
                .get_mut(&key)
                .ok_or_else(|| bad("Unknown allocation entry"))?;
            if n <= 0 || entry.0 != pid || entry.1 * sign < n {
                return Err(conflict("Check the ledger allocations before export"));
            }
            entry.1 -= sign * n;
        }
    }
    let mut rows = vec![];
    let (mut debits, mut credits) = (0_i64, 0_i64);
    for (id, (pid, n, aging)) in lines {
        if n == 0 {
            continue;
        }
        debits += n.max(0);
        credits += (-n).max(0);
        rows.push(json!({"external_id":external(pid),"line_id":format!("L{id}"),"aging_date":aging,"amount":dollars(n)}))
    }
    rows.sort_by(|a, b| a["external_id"].as_str().cmp(&b["external_id"].as_str()));
    if debits - credits != cents {
        return Err(conflict(
            "The remaining entries do not reconcile to the ledger",
        ));
    }
    totals["account"] = json!({"debits":debits,"credits":credits,"net":cents,"lines":rows.len()});
    csv::save(out, "02-openings", CHARGES, &rows, true)
}
fn services(line: &Value, open: &BTreeMap<i64, i64>, pid: i64) -> Option<String> {
    line["procedure_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|id| {
            let n = id.as_i64()?;
            (open.get(&n) == Some(&pid)).then(|| format!("T{n}"))
        })
        .collect::<Option<Vec<_>>>()
        .map(|items| items.join("|"))
}
fn care(c: &Connection, patients: &[Value], out: &mut Output, totals: &mut Value) -> ApiResult<()> {
    let mut rows = vec![];
    let active = patients
        .iter()
        .filter(|p| matches!(p["status"].as_str(), Some("active" | "prospective") | None))
        .filter_map(|p| p["id"].as_i64())
        .collect::<BTreeSet<_>>();
    let mut procedures = BTreeMap::new();
    let mut recalls = BTreeMap::new();
    let now = Local::now().naive_local();
    for kind in ["procedures", "recalls", "appointments"] {
        for item in list(c, kind)? {
            let id = integer(&item, "id")?;
            let pid = integer(&item, "patient_id")?;
            let status = text(&item, "status")?;
            let mut line = json!({"external_id":external(pid)});
            match kind {
                "procedures" => {
                    if status == "proposed" {
                        out.warn(
                            kind,
                            id,
                            "Treatment held in an unresolved option. Decide or review separately.",
                        );
                        continue;
                    }
                    if !matches!(status, "planned" | "accepted") {
                        continue;
                    }
                    line["record_id"] = json!(format!("T{id}"));
                    line["type"] = json!(status);
                    for key in [
                        "description",
                        "code",
                        "tooth",
                        "surfaces",
                        "priority",
                        "provider",
                    ] {
                        line[key] = item[key].clone()
                    }
                    line["fee"] = json!(dollars(integer(&item, "fee_cents")?));
                }
                "recalls" => {
                    if !matches!(status, "due" | "scheduled") {
                        continue;
                    }
                    line["record_id"] = json!(format!("R{id}"));
                    line["type"] = json!("recall");
                    line["description"] = item["kind"].clone();
                    line["due_date"] = item["due_date"].clone();
                    line["interval_months"] = item["interval_months"].clone();
                    if !item["recare"].is_null() {
                        out.warn(kind,id,"Only the current due date and month interval transfer. Check automatic enrollment and any hold.")
                    }
                }
                _ => {
                    if status != "scheduled" {
                        continue;
                    }
                    if timestamp(&item, "start")? <= now {
                        out.warn(
                            kind,
                            id,
                            "This visit is past its start. Reconcile attendance before migration.",
                        );
                        continue;
                    }
                    line["record_id"] = json!(format!("V{id}"));
                    line["type"] = json!("appointment");
                    line["description"] = item["reason"].clone();
                    for key in ["provider", "operatory", "start", "end", "confirmation"] {
                        line[key] = item[key].clone()
                    }
                    if let Some(r) = item["recall_id"].as_i64() {
                        if recalls.get(&r) != Some(&pid) {
                            out.warn(
                                kind,
                                id,
                                "The linked recall is unavailable in the conversion.",
                            );
                            continue;
                        }
                        line["recall_id"] = json!(format!("R{r}"));
                    }
                }
            }
            if !active.contains(&pid) {
                out.warn(
                    kind,
                    id,
                    "Active care on an inactive chart requires a separate review.",
                );
                continue;
            }
            if kind != "procedures" {
                let Some(ids) = services(&item, &procedures, pid) else {
                    out.warn(
                        kind,
                        id,
                        "An attached service cannot be transferred as active treatment.",
                    );
                    continue;
                };
                line["service_ids"] = json!(ids);
            }
            if !fits(&line, 500) {
                out.warn(
                    kind,
                    id,
                    "Care fields exceed conversion limits. Review in structured data.",
                );
                continue;
            }
            if kind == "procedures" {
                procedures.insert(id, pid);
            }
            if kind == "recalls" {
                recalls.insert(id, pid);
            }
            rows.push(line);
        }
    }
    totals["care"] = json!({"treatments":procedures.len(),"recalls":recalls.len(),"visits":rows.len()-procedures.len()-recalls.len()});
    csv::save(out, "03-care", CARE, &rows, false)
}
fn history(c: &Connection, out: &mut Output, totals: &mut Value) -> ApiResult<()> {
    let mut rows = vec![];
    let mut previous = BTreeMap::new();
    for review in list(c, prior::REVIEW)? {
        previous.insert(
            integer(&review, "prior_id")?,
            text(&review, "status")?.to_owned(),
        );
    }
    for kind in [
        "procedures",
        "appointments",
        "notes",
        "signed_notes",
        prior::ENTRY,
    ] {
        for item in list(c, kind)? {
            let id = integer(&item, "id")?;
            let pid = integer(&item, "patient_id")?;
            let mut row = json!({"external_id":external(pid),"record_id":format!("H{id}"),"source":"Enamel","provider":item["provider"]});
            let key = match kind {
                "procedures" if item["status"] == "completed" => {
                    row["record_type"] = json!("procedure");
                    for k in ["description", "code", "tooth", "surfaces"] {
                        row[k] = item[k].clone()
                    }
                    "completed_at"
                }
                "appointments" if item["status"] == "completed" => {
                    row["record_type"] = json!("visit");
                    row["description"] = item["reason"].clone();
                    "start"
                }
                "notes" | "signed_notes" => {
                    row["record_type"] = json!("note");
                    row["description"] = json!(item["title"].as_str().unwrap_or("Clinical note"));
                    row["body"] = item["body"].clone();
                    if kind == "signed_notes" {
                        "service_date"
                    } else {
                        "created_at"
                    }
                }
                prior::ENTRY => {
                    if !previous.get(&id).is_some_and(|x| x == "reviewed") {
                        out.warn(
                            kind,
                            id,
                            "Only reviewed, current prior care is eligible for history conversion.",
                        );
                        continue;
                    }
                    for k in [
                        "record_type",
                        "description",
                        "source",
                        "tooth",
                        "surfaces",
                        "code",
                        "body",
                    ] {
                        row[k] = item[k].clone()
                    }
                    "service_date"
                }
                _ => continue,
            };
            let Some(day) = item[key].as_str().and_then(clinical_history::clinical_day) else {
                out.warn(kind, id, "Check the historical date.");
                continue;
            };
            row["service_date"] = json!(day);
            if !fits(&row, 300) {
                out.warn(
                    kind,
                    id,
                    "Historical fields exceed conversion limits. Review in structured data.",
                );
                continue;
            }
            rows.push(row);
        }
    }
    totals["history"] = json!(rows.len());
    csv::save(out, "04-history", HISTORY, &rows, false)
}
fn structured(c: &Connection, out: &mut Output, totals: &mut Value) -> ApiResult<()> {
    let mut q = c.prepare("SELECT kind,data FROM records ORDER BY kind,id")?;
    let mut files = BTreeMap::<String, (usize, Vec<u8>)>::new();
    let mut size = 0;
    let mut input = q.query([])?;
    while let Some(r) = input.next()? {
        let kind = r.get::<_, String>(0)?;
        let data = r.get::<_, String>(1)?;
        size += data.len() + 1;
        if size > LIMIT {
            return Err(bad(
                "Structured records exceed 64 MiB. Use a practice backup.",
            ));
        }
        let entry = files.entry(kind).or_default();
        entry.0 += 1;
        entry.1.extend_from_slice(data.as_bytes());
        entry.1.push(b'\n');
    }
    let mut changes = vec![];
    let mut n = 0;
    let mut query =
        c.prepare("SELECT id,appointment_id,patient_id,data FROM appointment_changes ORDER BY id")?;
    let mut history = query.query([])?;
    while let Some(r) = history.next()? {
        let value: Value = serde_json::from_str(&r.get::<_, String>(3)?)
            .map_err(|_| bad("Check appointment change data"))?;
        let line=json!({"id":r.get::<_,i64>(0)?,"patient_id":r.get::<_,i64>(2)?,"appointment_id":r.get::<_,i64>(1)?,"data":value}).to_string();
        changes.extend_from_slice(line.as_bytes());
        changes.push(b'\n');
        n += 1;
        if changes.len() + size > LIMIT {
            return Err(bad(
                "Structured records exceed 64 MiB. Use a practice backup.",
            ));
        }
    }
    totals["collections"] = json!(files.len());
    totals["change_history"] = json!(n);
    if n > 0 {
        out.add("structured/appointment_changes.jsonl".into(), n, changes)?;
    }
    for (name, (count, data)) in files {
        out.add(format!("structured/{name}.jsonl"), count, data)?;
    }
    Ok(())
}
pub(super) fn tables(
    c: &Connection,
    today: NaiveDate,
    chosen: &BTreeSet<&str>,
    out: &mut Output,
    totals: &mut Value,
) -> ApiResult<()> {
    let patients = list(c, "patients")?;
    if chosen.contains("roster") {
        roster(c, &patients, out)?;
        totals["roster"] = json!(patients.len());
    }
    if chosen.contains("balances") {
        balances(c, today, out, totals)?
    }
    if chosen.contains("care") {
        care(c, &patients, out, totals)?
    }
    if chosen.contains("history") {
        history(c, out, totals)?
    }
    if chosen.contains("structured") {
        structured(c, out, totals)?
    }
    if out.files.is_empty() && out.warnings.is_empty() {
        return Err(bad("The selected sections have no data"));
    }
    Ok(())
}
