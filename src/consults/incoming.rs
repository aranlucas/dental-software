//! The front desk sees the administrative inquiry. Clinical content is kept
//! apart until a clinician checks both the submitted and registered identity.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use workflow::create;
pub(crate) mod files;
pub(crate) const FORM: &str = "professional_submissions";
pub(crate) const DECISION: &str = "professional_reviews";
pub(crate) const PRIVATE: &[&str] = &[FORM, DECISION, files::FILE];

pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/consults/incoming", get(work))
        .route("/api/consults/classify", post(classify))
        .route(
            "/incoming.js",
            asset("text/javascript", include_str!("../../static/incoming.js")),
        )
}
fn short<'a>(v: &'a Value, k: &str, limit: usize) -> ApiResult<&'a str> {
    let t = text(v, k)?;
    if t.chars().count() > limit || t.chars().any(char::is_control) {
        return Err(bad("Use a short single line for each name and service."));
    }
    Ok(t)
}
pub(crate) fn submit(c: &Connection, inquiry: &Value, v: &Value) -> ApiResult<()> {
    object(
        v,
        &[
            "author",
            "specialty",
            "request",
            "teeth",
            "reason",
            "priority",
            "confirmed",
            "files",
        ],
    )?;
    if v["confirmed"] != true {
        return Err(bad(
            "Verify the referring office and permission to share this referral.",
        ));
    }
    let source = &inquiry["details"]["source"];
    let doctor = sources::active(c, integer(source, "version_id")?)?;
    if doctor["kind"] != "doctor" {
        return Err(bad("Use an active professional referral source."));
    }
    choice(v, "priority", &["routine", "urgent"])?;
    let mut unique = BTreeSet::new();
    let numbers = v["teeth"]
        .as_array()
        .ok_or_else(|| bad("Check the submitted teeth."))?;
    for n in numbers {
        let tooth = n
            .as_str()
            .filter(|s| teeth::universal(s))
            .ok_or_else(|| bad("Use Universal tooth identifiers."))?;
        if !unique.insert(tooth) {
            return Err(bad("A tooth was entered twice."));
        }
    }
    let reason = text(v, "reason")?;
    if reason.chars().count() > 5000
        || reason
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
    {
        return Err(bad("Limit the clinical notes to 5,000 characters."));
    }
    let contact = &inquiry["details"]["contact"];
    let form = create(
        c,
        FORM,
        json!({"inquiry_id":inquiry["id"],"source":source,"organization":doctor["organization"],
 "name":contact["name"],"dob":contact["dob"],"office":inquiry["details"]["site"],"received_on":inquiry["received_on"],
 "author":short(v,"author",140)?,"specialty":short(v,"specialty",100)?,"request":short(v,"request",200)?,
 "teeth":numbers,"priority":v["priority"],"reason":reason}),
    )?;
    files::stage(c, &form, &v["files"])
}

struct Index {
    files: BTreeMap<i64, Vec<Value>>,
    sources: BTreeMap<i64, Value>,
    decisions: BTreeMap<i64, Value>,
}
impl Index {
    fn load(c: &Connection) -> ApiResult<Self> {
        Ok(Self {
            files: files::grouped(c)?,
            sources: sources::latest(c)?,
            decisions: list(c, DECISION)?
                .into_iter()
                .map(|r| Ok((integer(&r, "form_id")?, r)))
                .collect::<ApiResult<_>>()?,
        })
    }
    fn row(&self, c: &Connection, f: &Value) -> ApiResult<Value> {
        let i = record(c, prospects::INQUIRY, integer(f, "inquiry_id")?)?;
        let chart = if i["status"] == "registered" {
            let reg = record(c, prospects::MATCH, integer(&i, "registration_id")?)?;
            if reg["inquiry_id"] != i["id"] {
                return Err(conflict("Check the inquiry registration."));
            }
            let p = record(c, "patients", integer(&reg, "patient_id")?)?;
            json!({"patient_id":p["id"],"name":p["name"],"dob":p["dob"],"status":p["status"],"registration_id":reg["id"]})
        } else {
            Value::Null
        };
        let source=self.sources.get(&integer(&f["source"],"id")?).filter(|s|s["active"]==true&&s["kind"]=="doctor")
 .map(|s|json!({"version_id":s["id"],"name":s["name"],"phone":s["phone"],"organization":s["organization"]}));
        let decision = self.decisions.get(&integer(f, "id")?);
        let mut row = json!({"form":f,"files":self.files.get(&integer(f,"id")?).map(Vec::as_slice).unwrap_or_default(),"status":i["status"],"registration":chart,"current_source":source,
 "decision":decision,"revision":i["revision"]});
        row["digest"] = json!(sha256_hex(&row.to_string()));
        Ok(row)
    }
}
async fn work(State(db): State<Db>) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let ix = Index::load(&c)?;
    let rows = list(&c, FORM)?
        .into_iter()
        .rev()
        .map(|r| ix.row(&c, &r))
        .collect::<ApiResult<Vec<_>>>()?;
    audit(&c, "read_incoming", FORM, 0)?;
    Ok(Json(json!({"items":rows})))
}
fn promote(c: &Connection, row: &Value, v: &Value) -> ApiResult<Value> {
    let f = &row["form"];
    let p = &row["registration"];
    if p.is_null() || !matches!(p["status"].as_str(), Some("active" | "prospective")) {
        return Err(conflict(
            "Register the inquiry to an available chart before recording a referral.",
        ));
    }
    if p["patient_id"] != v["patient_id"]
        || p["name"] != text(v, "patient_name")?
        || p["dob"] != text(v, "dob")?
    {
        return Err(bad(
            "Verify the registered chart, full name and date of birth.",
        ));
    }
    let source = &row["current_source"];
    if source.is_null() {
        return Err(conflict(
            "Review the referring professional in the source directory.",
        ));
    }
    let directory = sources::clinical(
        c,
        &json!({"source_version_id":source["version_id"],"phone":source["phone"],"contact":source["name"]}),
    )?;
    let teeth = f["teeth"]
        .as_array()
        .ok_or_else(|| bad("Check the original referral teeth."))?;
    let tooth = if teeth.len() == 1 {
        teeth[0].clone()
    } else {
        json!("")
    };
    let info = format!("{}\n{}", text(f, "request")?, text(f, "reason")?);
    let priority = if f["priority"] == "urgent" {
        "urgent"
    } else {
        "normal"
    };
    create(
        c,
        "referrals",
        json!({"patient_id":p["patient_id"],"direction":"incoming","directory":directory,
 "contact":source["name"],"phone":source["phone"],"specialty":f["specialty"],"tooth":tooth,
 "reason":info,"due_date":canonical_day(text(v,"due_date")?)?,"status":"open","events":[],
 "origin":{"form_id":f["id"],"author":f["author"],"received_on":f["received_on"],"teeth":teeth},
 "followup":{"priority":priority,"reports":[]}}),
    )
}
async fn classify(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &[
            "form_id",
            "digest",
            "outcome",
            "patient_id",
            "patient_name",
            "dob",
            "due_date",
            "note",
            "include",
            "confirm_files",
            "request_id",
            "confirm",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, DECISION, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    choice(&v, "outcome", &["record", "dismiss"])?;
    let f = record(&tx, FORM, integer(&v, "form_id")?)?;
    let row = Index::load(&tx)?.row(&tx, &f)?;
    if !row["decision"].is_null() || row["digest"] != v["digest"] {
        return Err(conflict(
            "The intake or registration changed. Review the latest information.",
        ));
    }
    let note = text(&v, "note")?;
    let referral = if v["outcome"] == "record" {
        promote(&tx, &row, &v)?
    } else {
        if !v["patient_id"].is_null()
            || ["patient_name", "dob", "due_date"]
                .iter()
                .any(|k| v.get(k).is_some())
        {
            return Err(bad("Dismiss this submission without any chart details."));
        }
        Value::Null
    };
    let files = files::resolve(&tx, &row, &v, &referral)?;
    let decision = create(
        &tx,
        DECISION,
        json!({"form_id":f["id"],"inquiry_id":f["inquiry_id"],"outcome":v["outcome"],
 "referral_id":referral["id"],"files":files,"note":note,"digest":row["digest"],"request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok(Json(decision))
}
