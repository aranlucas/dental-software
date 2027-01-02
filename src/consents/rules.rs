//! Practice-defined requests for signatures at a visit. Rules identify gaps
//! for clinical review. They do not assert consent or authorize treatment.
use super::*;
use std::collections::BTreeMap;

pub(crate) const RULE: &str = "consent_requirements";
fn latest(c: &Connection) -> ApiResult<BTreeMap<i64, Value>> {
    let mut versions = BTreeMap::new();
    for e in list(c, RULE)? {
        versions.insert(integer(&e, "template_id")?, e);
    }
    Ok(versions)
}
pub(super) async fn publish(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = workflow::signed_attempt(&tx, RULE, &v)?;
    if let Some(event) = replay {
        return Ok(Json(event));
    }
    let tpl = integer(&v, "template_id")?;
    let rules = latest(&tx)?;
    let old = rules.get(&tpl);
    if &v["previous_id"] != old.map(|r| &r["id"]).unwrap_or(&Value::Null) {
        return Err(conflict(
            "Review the current requirements for this template.",
        ));
    }
    let reason = text(&v, "reason")?;
    if reason.len() > 800 {
        return Err(bad("Shorten the reason to 800 bytes or fewer."));
    }
    choice(&v, "status", &["active", "retired"])?;
    let def = if v["status"] == "retired" {
        object(
            &v,
            &[
                "template_id",
                "previous_id",
                "status",
                "reason",
                "request_id",
                "confirm",
            ],
        )?;
        old.filter(|r| r["status"] == "active")
            .ok_or_else(|| conflict("Choose an active requirement."))?["definition"]
            .clone()
    } else {
        object(
            &v,
            &[
                "template_id",
                "previous_id",
                "status",
                "reason",
                "request_id",
                "confirm",
                "template_version_id",
                "codes",
                "visit_type_ids",
                "witness_required",
                "latest_required",
                "visit_required",
            ],
        )?;
        let t = record(&tx, "form_templates", tpl)?;
        let version = record(
            &tx,
            "form_template_versions",
            integer(&t, "current_version_id")?,
        )?;
        if t["active"] != true
            || version["kind"] != "consent"
            || version["template_id"] != tpl
            || version["id"] != v["template_version_id"]
        {
            return Err(conflict("Choose a current active consent template."));
        }
        for k in ["witness_required", "latest_required", "visit_required"] {
            if !v[k].is_boolean() {
                return Err(bad("Review the witness, version and visit options."));
            }
        }
        let mut codes = BTreeSet::new();
        for raw in v["codes"]
            .as_array()
            .filter(|l| (1..=100).contains(&l.len()))
            .ok_or_else(|| bad("Enter 1–100 procedure codes."))?
        {
            let code = procedure_catalog::canonical(raw.as_str().unwrap_or(""), false)?;
            if !codes.insert(code) {
                return Err(bad("Enter each procedure code once."));
            }
        }
        let mut types = BTreeMap::new();
        for id in v["visit_type_ids"]
            .as_array()
            .filter(|l| l.len() <= 50)
            .ok_or_else(|| bad("Choose up to 50 visit types."))?
        {
            let id = id.as_i64().ok_or_else(|| bad("Choose a visit type."))?;
            let item = record(&tx, "visit_types", id)?;
            if item["active"] != true || types.insert(id, item["name"].clone()).is_some() {
                return Err(bad("Choose distinct active visit types."));
            }
        }
        let def = json!({"title":version["title"],"template_version_id":version["id"],"version":version["version"],
         "codes":codes,"types":types,"witness_required":v["witness_required"],"latest_required":v["latest_required"],"visit_required":v["visit_required"]});
        if old.is_some_and(|prior| prior["status"] == "active" && prior["definition"] == def) {
            return Err(bad(
                "Change at least one setting to revise this requirement.",
            ));
        }
        def
    };
    let event = workflow::create(
        &tx,
        RULE,
        json!({"template_id":tpl,"definition":def,"status":v["status"],"previous_id":v["previous_id"],
        "version":old.and_then(|r|r["version"].as_i64()).unwrap_or(0)+1,"reason":reason,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(event))
}

pub(crate) struct Policy {
    pub id: i64,
    pub template_id: i64,
    pub current_version: i64,
    pub title: String,
    pub active: bool,
    pub def: Value,
}
impl Policy {
    pub(crate) fn load(c: &Connection) -> ApiResult<Vec<Self>> {
        let mut out = vec![];
        for (template_id, r) in latest(c)? {
            if r["status"] != "active" {
                continue;
            }
            let t = record(c, "form_templates", template_id)?;
            let current_version = integer(&t, "current_version_id")?;
            let version = record(c, "form_template_versions", current_version)?;
            let active = t["active"] == true
                && version["kind"] == "consent"
                && version["template_id"] == template_id;
            out.push(Self {
                id: integer(&r, "id")?,
                template_id,
                current_version,
                title: text(&version, "title")?.into(),
                active,
                def: r["definition"].clone(),
            });
        }
        Ok(out)
    }
    pub(super) fn applies(&self, a: &Value, line: &Value) -> bool {
        let Some(types) = self.def["types"].as_object() else {
            return false;
        };
        if !types.is_empty() && !types.contains_key(&a["visit_type_id"].to_string()) {
            return false;
        }
        let code = line["code"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        self.def["codes"]
            .as_array()
            .is_some_and(|values| values.iter().any(|item| item == &code))
    }
}
impl Policy {
    pub(super) fn evaluate(
        &self,
        a: &Value,
        current: Option<(&Value, &'static str)>,
    ) -> &'static str {
        let Some((f, status)) = current else {
            return if self.active {
                "request missing"
            } else {
                "template inactive"
            };
        };
        if !matches!(
            status,
            "patient signature due" | "signatures recorded" | "provider review due" | "witness due"
        ) {
            return status;
        }
        if !self.active && (f["status"] == "draft" || self.def["latest_required"] == true) {
            return "template inactive";
        }
        if self.def["visit_required"] == true && f["consent"]["visit"]["id"] != a["id"] {
            return "visit link required";
        }
        if self.def["witness_required"] == true && f["consent"]["witness_required"] != true {
            return "witness request missing";
        }
        if (f["status"] == "draft" || self.def["latest_required"] == true)
            && f["template_snapshot"]["id"] != self.current_version
        {
            return "template revised";
        }
        status
    }
}
fn for_patient(c: &Connection, pid: i64, only: Option<i64>) -> ApiResult<Vec<Value>> {
    let patient = record(c, "patients", pid)?;
    let policies = Policy::load(c)?;
    if policies.is_empty() {
        return Ok(vec![]);
    }
    let index = coverage::Index::load(c, pid)?;
    let services = patient_records(c, "procedures", pid)?;
    let today = Local::now().date_naive();
    let mut requests = vec![];
    for a in patient_records(c, "appointments", pid)? {
        if only.is_some_and(|id| a["id"] != id) || !active(&a) || a["status"] == "completed" {
            continue;
        }
        let ahead = (timestamp(&a, "start")?.date() - today).num_days();
        if !(0..=366).contains(&ahead) {
            continue;
        }
        if let Some(report) = index.visit(&a, &patient, &services, &policies)? {
            requests.extend(report.requests);
        }
    }
    requests.sort_by(|a, b| a["start"].as_str().cmp(&b["start"].as_str()));
    Ok(requests)
}

pub(super) async fn requests(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(&v, &["patient_id"])?;
    let c = lock(&db)?;
    let pid = integer(&v, "patient_id")?;
    let rows = for_patient(&c, pid, None)?;
    audit(&c, "review_consent_requirements", "patients", pid)?;
    let person = record(&c, "patients", pid)?;
    Ok(Json(
        json!({"patient_id":pid,"name":person["name"],"dob":person["dob"],"rows":rows}),
    ))
}

pub(super) fn recheck(c: &Connection, v: &Value) -> ApiResult<()> {
    let Some(expected) = v.get("requirement") else {
        return Ok(());
    };
    object(expected, &["id", "digest"])?;
    let id = integer(expected, "id")?;
    let digest = text(expected, "digest")?;
    let pid = integer(v, "patient_id")?;
    let aid = integer(v, "appointment_id")?;
    let mut ids = v["procedure_ids"]
        .as_array()
        .ok_or_else(|| bad("Select planned care."))?
        .iter()
        .filter_map(Value::as_i64)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    let current = for_patient(c, pid, Some(aid))?;
    if !current.iter().any(|r| {
        r["rule_id"] == id
            && r["active"] == true
            && r["digest"] == digest
            && r["template_id"] == v["template_id"]
            && (r["witness_required"] != true || v["witness_required"] == true)
            && !ids.is_empty()
            && r["missing"] == json!(ids)
    }) {
        return Err(conflict(
            "The consent requirement or listed procedures changed. Refresh and review the appointment.",
        ));
    }
    Ok(())
}
