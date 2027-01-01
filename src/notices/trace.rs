//! Live trace across stock and the device register. The evidence distinguishes
//! the physical issue from the placement. They may describe the same unit.
use super::*;
use std::collections::BTreeMap;

fn has(scope: &Value, field: &str, code: &Value) -> bool {
    code.as_str().is_some_and(|s| {
        scope[field].as_array().is_some_and(|codes| {
            codes
                .iter()
                .filter_map(Value::as_str)
                .any(|x| x.eq_ignore_ascii_case(s.trim()))
        })
    })
}
pub(super) fn stock(scope: &Value, v: &Value) -> bool {
    scope["item_id"].is_i64()
        && v["item_id"] == scope["item_id"]
        && has(scope, "batches", &v["batch"])
}
fn matches(scope: &Value, d: &Value) -> bool {
    if d["status"] == "void" {
        return false;
    }
    if stock(scope, d) {
        return true;
    }
    scope["manufacturer"].as_str().is_some_and(|m| {
        !m.is_empty()
            && d["manufacturer"]
                .as_str()
                .is_some_and(|s| m.eq_ignore_ascii_case(s.trim()))
    }) && (has(scope, "batches", &d["batch"]) || has(scope, "serials", &d["serial"]))
}
fn fields(v: &Value, keys: &[&str]) -> Value {
    let mut part = json!({"id":v["id"]});
    for key in keys {
        part[*key] = v[*key].clone();
    }
    part
}
pub(super) struct Sources {
    lots: Vec<Value>,
    issues: Vec<Value>,
    devices: Vec<Value>,
    holds: Vec<Value>,
    pub(super) reviews: Vec<Value>,
}
impl Sources {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            lots: list(c, "supply_lots")?,
            issues: list(c, "supply_moves")?
                .into_iter()
                .filter(|m| m["kind"] == "use")
                .collect(),
            devices: list(c, "implant_devices")?,
            holds: list(c, "supply_holds")?,
            reviews: list(c, REVIEW)?,
        })
    }
    pub(super) fn build(&self, n: &Value) -> ApiResult<Value> {
        let scope = &n["scope"];
        let mut holds = Vec::new();
        if scope["item_id"].is_i64() {
            for batch in scope["batches"]
                .as_array()
                .ok_or_else(|| bad("Missing lot numbers"))?
            {
                let last = self.holds.iter().rfind(|h| {
                    h["item_id"] == scope["item_id"]
                        && h["batch"].as_str().is_some_and(|a| {
                            batch.as_str().is_some_and(|b| a.eq_ignore_ascii_case(b))
                        })
                });
                holds.push(json!({"batch":batch,"last_id":last.map(|l|&l["id"]),"held":last.is_some_and(|l|l["held"]==true)}));
            }
        }
        let mut units = 0i64;
        let mut lots = Vec::new();
        for l in self.lots.iter().filter(|l| stock(scope, l)) {
            units += integer(l, "quantity")?;
            lots.push(fields(
                l,
                &[
                    "location", "batch", "quantity", "unit", "expiry", "revision",
                ],
            ));
        }
        let mut evidence = BTreeMap::<i64, Vec<Value>>::new();
        // Keep original and previously reviewed subjects even after a void or correction.
        if let Some(opening) = n["at_open"].as_array() {
            for g in opening {
                evidence.entry(integer(g, "patient_id")?).or_default();
            }
        }
        let mut previous = BTreeMap::new();
        for r in self
            .reviews
            .iter()
            .filter(|r| r["notice_id"] == n["id"] && r["patient_id"].is_i64())
        {
            let pid = integer(r, "patient_id")?;
            evidence.entry(pid).or_default();
            previous.insert(pid, r);
        }
        let mut issued = 0;
        for m in self.issues.iter().filter(|m| stock(scope, m)) {
            let pid = m["patient_id"].as_i64().unwrap_or(0);
            let mut link = fields(
                m,
                &[
                    "batch",
                    "location",
                    "lot_id",
                    "procedure_id",
                    "appointment_id",
                    "created_at",
                ],
            );
            link["type"] = json!("issue");
            let qty = -integer(m, "change")?;
            issued += qty;
            link["quantity"] = json!(qty);
            evidence.entry(pid).or_default().push(link);
        }
        let mut devices = 0;
        for d in self.devices.iter().filter(|d| matches(scope, d)) {
            let mut link = fields(
                d,
                &[
                    "batch",
                    "serial",
                    "manufacturer",
                    "system",
                    "tooth",
                    "component",
                    "status",
                    "source",
                    "placed_on",
                    "use_id",
                ],
            );
            link["type"] = json!("device");
            evidence
                .entry(integer(d, "patient_id")?)
                .or_default()
                .push(link);
            devices += 1;
        }
        let mut pending = 0;
        let mut groups = Vec::new();
        for (pid, links) in evidence {
            let last = previous.get(&pid);
            let status = match last {
                None => "pending",
                Some(r) if r["evidence"].as_array() != Some(&links) => "changed",
                Some(r) => text(r, "outcome")?,
            };
            let done = matches!(status, "resolved" | "excluded");
            if !done {
                pending += 1;
            }
            groups.push(json!({"patient_id":pid,"evidence":links,"status":status,"done":done,"last_id":last.map(|r|&r["id"])}));
        }
        let mut v = json!({"lots":lots,"holds":holds,"units":units,"issued":issued,"devices":devices,"groups":groups,"pending":pending});
        v["digest"] = json!(sha256_hex(
            &json!([n["id"], n["revision"], n["scope"], v]).to_string()
        ));
        Ok(v)
    }
}
