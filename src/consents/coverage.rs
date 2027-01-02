//! Show a minimal, tooth-searchable consent history. The signed answers
//! and drawings remain in Forms. Visit checks use the frozen service list.
use super::*;
use std::collections::BTreeMap;
pub(crate) const HISTORY: &str = "procedure_consents";

struct Instance {
    form: Value,
    root: i64,
    events: Vec<Value>,
}
pub(crate) struct Index {
    entries: Vec<Instance>,
    replaced: BTreeSet<i64>,
    withdrawn: BTreeMap<i64, i64>,
}
pub(crate) struct Report {
    pub text: String,
    pub warning: bool,
    pub evidence: Value,
    pub requests: Vec<Value>,
}
impl Index {
    pub(crate) fn load(c: &Connection, pid: i64) -> ApiResult<Self> {
        let mut events = BTreeMap::<i64, Vec<Value>>::new();
        let mut withdrawn = BTreeMap::new();
        for event in patient_records(c, ACTION, pid)? {
            if event["status"] == "withdrawn" {
                withdrawn.insert(integer(&event, "root_id")?, integer(&event, "id")?);
            }
            events
                .entry(integer(&event, "form_id")?)
                .or_default()
                .push(event);
        }
        let mut entries = vec![];
        let mut replaced = BTreeSet::new();
        for form in patient_records(c, "patient_forms", pid)? {
            if form.get("consent").is_none() {
                continue;
            }
            if let Some(prior) = form["correction"]["source_id"].as_i64() {
                replaced.insert(prior);
            }
            let id = integer(&form, "id")?;
            entries.push(Instance {
                root: signatures::root(c, &form)?,
                events: events.remove(&id).unwrap_or_default(),
                form,
            });
        }
        Ok(Self {
            entries,
            replaced,
            withdrawn,
        })
    }
    fn status(&self, i: &Instance) -> ApiResult<&'static str> {
        let f = &i.form;
        if self.withdrawn.contains_key(&i.root) {
            return Ok("withdrawn");
        }
        if self.replaced.contains(&integer(f, "id")?) {
            return Ok("correction on file");
        }
        if f["status"] == "cancelled" {
            return Ok("draft closed");
        }
        if f["status"] == "draft" {
            return Ok(
                if date(&f["consent"], "sign_by")? < Local::now().date_naive() {
                    "signing deadline passed"
                } else {
                    "patient signature due"
                },
            );
        }
        if forms::verify(f).is_err() {
            return Ok("signature check failed");
        }
        let signed = signatures::active_signatures(&i.events);
        if signed.iter().any(|x| x["form_sha256"] != f["sha256"]) {
            return Ok("staff signature changed");
        }
        if !signed.iter().any(|e| e["status"] == "provider") {
            return Ok("provider review due");
        }
        if f["consent"]["witness_required"] == true
            && !signed.iter().any(|e| e["status"] == "witness")
        {
            return Ok("witness due");
        }
        Ok("signatures recorded")
    }
    pub(crate) fn timeline(&self) -> ApiResult<Vec<Value>> {
        let mut out = vec![];
        for i in &self.entries {
            let f = &i.form;
            if f["status"] != "final" {
                continue;
            }
            let ctx = &f["consent"];
            let services = ctx["services"]
                .as_array()
                .ok_or_else(|| bad("Invalid procedure consent."))?;
            let mut teeth = BTreeSet::new();
            let service_summary = services
                .iter()
                .map(|p| {
                    if let Some(tooth) = p["tooth"].as_str().filter(|s| !s.is_empty()) {
                        teeth.insert(tooth);
                    }
                    ["code", "description", "tooth", "surfaces", "provider"]
                        .iter()
                        .filter_map(|k| p[*k].as_str())
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                })
                .collect::<Vec<_>>()
                .join("\n");
            let status = self.status(i)?;
            let signer = if f["signature"]["signer_role"] == "guardian" {
                "Guardian signature"
            } else {
                "Patient signature"
            };
            let mut item = json!({"id":f["id"],"form_id":f["id"],"patient_id":f["patient_id"],"title":f["template_snapshot"]["title"],
             "version":f["template_snapshot"]["version"],"tooth_numbers":teeth,"service_summary":service_summary,
             "appointment_id":ctx["visit"]["id"],"case_id":ctx["case"]["id"],"correction_of":f["correction"]["source_id"],
             "status":status,"created_at":f["finalized_at"],"action":signer,"source":f["signature"]["signer_role"]});
            out.push(item.clone());
            for e in &i.events {
                let label = match e["status"].as_str() {
                    Some("withdrawn") => "Consent withdrawn",
                    Some("provider") => "Provider review",
                    Some("witness") => "Witness signature",
                    Some("retracted") => "Staff signature retracted",
                    _ => continue,
                };
                item["id"] = e["id"].clone();
                item["created_at"] = e["created_at"].clone();
                item["action"] = json!(label);
                item["source"] = e["recorded_by"]["name"].clone();
                item["retracts"] = e["retracts"].clone();
                out.push(item.clone());
            }
        }
        Ok(out)
    }

    pub(crate) fn visit(
        &self,
        a: &Value,
        patient: &Value,
        services: &[Value],
        policies: &[rules::Policy],
    ) -> ApiResult<Option<Report>> {
        let attached = a["procedure_ids"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut latest = BTreeMap::new();
        // A second change to a mismatched service must reopen an exception,
        // even when the warning text is unchanged. Only this digest is kept.
        let current = services
            .iter()
            .filter(|s| attached.contains(&s["id"]))
            .map(|s| {
                json!([
                    s["id"],
                    s["status"],
                    s["code"],
                    s["description"],
                    s["tooth"],
                    s["surfaces"],
                    s["provider"]
                ])
            })
            .collect::<Vec<_>>();
        let mut evidence = vec![json!([
            patient["name"],
            patient["dob"],
            patient["status"],
            attached,
            current
        ])];
        for i in &self.entries {
            let f = &i.form;
            let ctx = &f["consent"];
            let visit = &ctx["visit"];
            let items = ctx["services"]
                .as_array()
                .ok_or_else(|| bad("Invalid procedure consent."))?;
            let specific = visit["id"] == a["id"];
            if !specific && !items.iter().any(|p| attached.contains(&p["id"])) {
                continue;
            }
            let mut status = self.status(i)?;
            if !matches!(
                status,
                "withdrawn" | "correction on file" | "signature check failed" | "draft closed"
            ) {
                if patient["status"] != "active"
                    || ["name", "dob"]
                        .iter()
                        .any(|k| patient[*k] != f["patient_snapshot"][*k])
                {
                    status = "patient details changed";
                } else if !visit.is_null()
                    && (!specific
                        || ["start", "provider"].iter().any(|k| visit[*k] != a[*k])
                        || items.iter().any(|p| !attached.contains(&p["id"])))
                {
                    status = "visit changed";
                } else if items
                    .iter()
                    .filter(|p| attached.contains(&p["id"]))
                    .any(|line| {
                        !services.iter().any(|s| {
                            s["id"] == line["id"]
                                && matches!(s["status"].as_str(), Some("planned" | "accepted"))
                                && ["provider", "code", "description", "tooth", "surfaces"]
                                    .iter()
                                    .all(|k| s[*k] == line[*k])
                        })
                    })
                {
                    status = "procedure changed";
                }
            }
            let form_id = integer(f, "id")?;
            let tpl = integer(f, "template_id")?;
            for line in items
                .iter()
                .filter(|p| specific || attached.contains(&p["id"]))
            {
                latest.insert((tpl, integer(line, "id")?), (form_id, status));
            }
            evidence.push(json!([
                form_id,
                f["revision"],
                f["sha256"],
                status,
                i.events.last().map(|e| &e["id"]),
                self.withdrawn.get(&i.root)
            ]));
        }
        let mut requests = vec![];
        let mut gaps = vec![];
        let by_id = self
            .entries
            .iter()
            .filter_map(|i| Some((i.form["id"].as_i64()?, &i.form)))
            .collect::<BTreeMap<_, _>>();
        for policy in policies {
            let mut lines = vec![];
            let mut missing = vec![];
            for item in services.iter().filter(|s| {
                attached.contains(&s["id"])
                    && matches!(s["status"].as_str(), Some("planned" | "accepted"))
                    && policy.applies(a, s)
            }) {
                let service_id = integer(item, "id")?;
                let selected = latest.get(&(policy.template_id, service_id));
                let current =
                    selected.and_then(|(id, status)| by_id.get(id).map(|f| (*f, *status)));
                let status = policy.evaluate(a, current);
                if status == "request missing" && patient["status"] == "active" {
                    missing.push(service_id);
                }
                if selected.is_none_or(|(_, prior)| *prior != status) {
                    gaps.push(format!(
                        "{} · {} #{} · {status}",
                        policy.title,
                        text(item, "code")?,
                        service_id
                    ));
                }
                lines.push(json!({"id":service_id,"code":item["code"],"description":item["description"],
                   "tooth":item["tooth"],"surfaces":item["surfaces"],"provider":item["provider"],"status":status,"form_id":selected.map(|s|s.0)}));
            }
            if !lines.is_empty() {
                evidence.push(json!([
                    policy.id,
                    policy.current_version,
                    policy.active,
                    lines
                ]));
                missing.sort_unstable();
                let mut item = json!({"rule_id":policy.id,"template_id":policy.template_id,"title":policy.title,
                    "template_version_id":policy.current_version,"patient_id":patient["id"],
                    "appointment_id":a["id"],"start":a["start"],"provider":a["provider"],"lines":lines,"missing":missing,
                    "witness_required":policy.def["witness_required"],"active":policy.active});
                item["digest"] = json!(sha256_hex(
                    &json!([patient["name"], patient["dob"], a["visit_type_id"], item]).to_string()
                ));
                requests.push(item);
            }
        }
        if latest.is_empty() && requests.is_empty() {
            return Ok(None);
        }
        let selected = latest.values().copied().collect::<BTreeSet<_>>();
        let warning = !gaps.is_empty()
            || selected
                .iter()
                .any(|(_, state)| *state != "signatures recorded");
        let text = selected
            .iter()
            .map(|(id, state)| format!("Form #{id} · {state}"))
            .chain(gaps)
            .collect::<Vec<_>>()
            .join(" / ");
        Ok(Some(Report {
            text,
            warning,
            evidence: json!(evidence),
            requests,
        }))
    }
}
