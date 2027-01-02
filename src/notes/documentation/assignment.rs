//! Open empty drafts for reviewed gaps without suggesting clinical content.
use super::*;
struct Group {
    pid: i64,
    day: NaiveDate,
    visit: Option<i64>,
    provider: Value,
    services: Vec<i64>,
}
impl Group {
    fn start(self, c: &Connection, staff: &Value, template: &Value) -> ApiResult<Value> {
        let answers = vec![""; template["prompts"].as_array().map_or(0, Vec::len)];
        let title = template["name"]
            .as_str()
            .unwrap_or(if self.visit.is_some() {
                "Visit note"
            } else {
                "Procedure note"
            });
        let entry = content(
            c,
            self.pid,
            &json!({"title":title,"template_id":template["id"],"answers":answers,"body":"",
      "service_date":self.day,"provider":self.provider,"appointment_id":self.visit,"procedure_ids":self.services}),
            true,
        )?;
        let draft = create(
            c,
            "note_drafts",
            json!({"patient_id":self.pid,"assignee":staff,"content":entry,"status":"draft","events":[],"from_report":true}),
        )?;
        Ok(
            json!({"draft_id":draft["id"],"patient_id":self.pid,"appointment_id":self.visit,"procedure_ids":self.services}),
        )
    }
}

pub(super) async fn assign(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> Created {
    origin(&headers)?;
    object(
        &v,
        &[
            "period",
            "items",
            "group",
            "assignee_id",
            "template_id",
            "request_id",
            "confirm",
        ],
    )?;
    let (from, through) = dates(&v["period"])?;
    let grouped = v["group"]
        .as_bool()
        .ok_or_else(|| bad("Select how to group care from the same visit"))?;
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=50).contains(&a.len()))
        .ok_or_else(|| bad("Select 1 to 50 missing notes"))?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = workflow::signed_attempt(&tx, ASSIGNMENTS, &v)?;
    if let Some(entry) = prior {
        return Ok((StatusCode::OK, Json(entry)));
    }
    let owner = clinical_links::owner(&tx, integer(&v, "assignee_id")?)?;
    let template = if v["template_id"].is_null() {
        Value::Null
    } else {
        templates::active(&tx, integer(&v, "template_id")?)?
    };
    let current = build(&tx, from, through)?;
    let available: BTreeMap<_, _> = current["care"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| Some(((r["kind"].as_str()?, r["id"].as_i64()?), r)))
        .collect();
    let mut groups = BTreeMap::new();
    let mut selected = BTreeSet::new();
    for request in items {
        object(request, &["kind", "id", "digest"])?;
        let kind = text(request, "kind")?;
        let id = integer(request, "id")?;
        let digest = text(request, "digest")?;
        if !selected.insert((kind, id)) {
            return Err(bad("Select each visit or service once"));
        }
        let r = available
            .get(&(kind, id))
            .filter(|r| r["status"] == "missing" && r["digest"] == digest)
            .ok_or_else(|| {
                conflict("Documentation or patient details changed. Run the report again.")
            })?;
        let pid = integer(r, "patient_id")?;
        let day = date(r, "day")?;
        if day > Local::now().date_naive() {
            return Err(bad("Future visits cannot be documented yet"));
        }
        let origin = if grouped {
            r["visit_id"].as_i64()
        } else {
            None
        };
        let key = match origin {
            Some(a) => (pid, day, "visit", a),
            None => (pid, day, kind, id),
        };
        let group = groups.entry(key).or_insert_with(|| Group {
            pid,
            day,
            provider: r["provider"].clone(),
            visit: None,
            services: vec![],
        });
        if group.provider != r["provider"] {
            return Err(conflict("The provider changed. Run the report again."));
        }
        if kind == "visit" {
            group.visit = Some(id)
        } else {
            group.services.push(id)
        }
    }
    let drafts = groups
        .into_values()
        .map(|g| g.start(&tx, &owner, &template))
        .collect::<ApiResult<Vec<_>>>()?;
    let receipt = create(
        &tx,
        ASSIGNMENTS,
        json!({"period":v["period"],"items":items,"drafts":drafts,"group":grouped,"assignee":owner,"template_id":template["id"],
 "request_id":v["request_id"],"fingerprint":fingerprint}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(receipt)))
}
