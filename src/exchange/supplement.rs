//! Keep clinical notes and other treatment details out of billing.
//! The reviewer opts in to report each dated missing or future extraction status.
use super::*;
use std::collections::BTreeMap;

pub(super) struct Statuses(BTreeMap<i64, Vec<Value>>);

impl Statuses {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let mut groups = BTreeMap::<i64, Vec<Value>>::new();
        for record in list(c, "tooth_findings")? {
            groups
                .entry(integer(&record, "patient_id")?)
                .or_default()
                .push(record);
        }
        let mut reviewed = BTreeMap::new();
        for (pid, rows) in groups {
            let mut items = vec![];
            for (tooth, observations) in dentition::current(&rows, pid) {
                let [finding] = observations.as_slice() else {
                    continue;
                };
                if finding["exclude_claim"] == true || !teeth::universal(tooth) {
                    continue;
                }
                let code = match finding["finding"].as_str() {
                    Some("missing") => "M",
                    Some("extraction_planned") => {
                        let procedure = workflow::on_patient(
                            c,
                            pid,
                            "procedures",
                            integer(finding, "status_procedure_id")?,
                        )?;
                        if procedure["tooth"] != tooth
                            || !matches!(procedure["status"].as_str(), Some("planned" | "accepted"))
                        {
                            continue;
                        }
                        "E"
                    }
                    _ => continue,
                };
                items.push(json!({"tooth":tooth,"code":code,"finding_id":finding["id"],"observed_date":date(finding,"observed_date")?}));
            }
            items.sort_by_key(|x| {
                x["tooth"]
                    .as_str()
                    .and_then(|s| s.parse::<u8>().ok())
                    .unwrap_or(100)
            });
            if !items.is_empty() {
                reviewed.insert(pid, items);
            }
        }
        Ok(Self(reviewed))
    }
    pub(super) fn attach(&self, p: &mut Value) -> ApiResult<()> {
        let service = date(p, "service_date")?.to_string();
        if let Some(candidates) = self.0.get(&integer(p, "patient_id")?) {
            let available = candidates
                .iter()
                .filter(|f| {
                    f["observed_date"]
                        .as_str()
                        .is_some_and(|d| d <= service.as_str())
                })
                .collect::<Vec<_>>();
            if !available.is_empty() {
                p["tooth_statuses"] = json!(available);
            }
        }
        Ok(())
    }
}
pub(super) fn selected<'a>(p: &'a Value, v: &Value) -> ApiResult<Vec<&'a Value>> {
    let source = p["tooth_statuses"].as_array();
    if source.is_none() && v.get("tooth_status_ids").is_none() {
        return Ok(vec![]);
    }
    let raw = v["tooth_status_ids"]
        .as_array()
        .filter(|a| a.len() <= 35)
        .ok_or_else(|| bad("Review up to 35 tooth statuses for this claim"))?;
    let mut ids = BTreeSet::new();
    for id in raw {
        if !ids.insert(
            id.as_i64()
                .ok_or_else(|| bad("Choose a dated tooth status"))?,
        ) {
            return Err(bad("Choose each tooth status only once"));
        }
    }
    let mut included = vec![];
    for f in source.into_iter().flatten() {
        if ids.remove(&integer(f, "finding_id")?) {
            if !teeth::universal(text(f, "tooth")?)
                || !matches!(f["code"].as_str(), Some("M" | "E"))
            {
                return Err(bad("Review the charted status"));
            }
            included.push(f);
        }
    }
    if !ids.is_empty() {
        return Err(bad(
            "Only current, eligible observations on this claim can be included",
        ));
    }
    Ok(included)
}
pub(super) fn validate(p: &Value, v: &Value) -> ApiResult<()> {
    selected(p, v)?;
    for (k, n) in [
        ("predetermination", 50),
        ("referral", 50),
        ("claim_note", 80),
    ] {
        if let Some(value) = v.get(k)
            && value != ""
        {
            validation::checked(value.as_str().unwrap_or(""), k, n)?;
        }
    }
    Ok(())
}
