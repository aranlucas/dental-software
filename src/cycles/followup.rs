//! Existing collection and installment tasks count toward the same staff
//! workload. Only financial staff see which saved run a task came from.
use super::*;
pub(super) fn routes() -> Router<Db> {
    Router::new().route("/api/cycles/assign", post(assign))
}
fn collect(map: &mut BTreeMap<i64, BTreeSet<i64>>, item: &Value) -> ApiResult<()> {
    if let Some(id) = item["task_id"].as_i64() {
        map.entry(integer(item, "patient_id")?)
            .or_default()
            .insert(id);
    }
    Ok(())
}
pub(super) struct Tracker {
    tasks: BTreeMap<i64, Value>,
    links: BTreeMap<i64, BTreeSet<i64>>,
}
impl Tracker {
    pub(super) fn load(c: &Connection, events: &BTreeMap<i64, Vec<Value>>) -> ApiResult<Self> {
        let mut tasks = BTreeMap::new();
        for t in list(c, "tasks")? {
            tasks.insert(integer(&t, "id")?, t);
        }
        let mut links = BTreeMap::new();
        for v in events.values().flatten() {
            collect(&mut links, v)?;
        }
        for v in list(c, "plan_followups")? {
            collect(&mut links, &v)?;
        }
        for r in list(c, ASSIGN)? {
            for item in r["items"].as_array().into_iter().flatten() {
                collect(&mut links, item)?;
            }
        }
        Ok(Self { tasks, links })
    }
    pub(super) fn work(&self, pid: i64) -> Vec<Value> {
        let mut links=self.links.get(&pid).into_iter().flatten().filter_map(|id|self.tasks.get(id))
      .filter(|t|t["patient_id"]==pid)
      .map(|t|json!({"id":t["id"],"status":t["status"],"assignee":t["assignee"]["name"],"assignee_id":t["assignee"]["id"],"due":t["due_date"],"revision":t["revision"]})).collect::<Vec<_>>();
        links.sort_by(|a, b| {
            let open = |v: &Value| v["status"] == "open";
            open(b).cmp(&open(a)).then_with(|| {
                if open(a) {
                    a["due"].as_str().cmp(&b["due"].as_str())
                } else {
                    b["id"].as_i64().cmp(&a["id"].as_i64())
                }
            })
        });
        links
    }
}
async fn assign(
    State(db): State<Db>,
    h: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&h)?;
    object(
        &v,
        &["items", "assignee_id", "due_date", "request_id", "confirm"],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, replay) = signed_attempt(&tx, ASSIGN, &v)?;
    if let Some(old) = replay {
        return Ok(Json(old));
    }
    let today = Local::now().date_naive();
    let due = canonical_day(text(&v, "due_date")?)?;
    if due < today {
        return Err(bad("Choose today or a later review date."));
    }
    let owner = integer(&v, "assignee_id")?;
    if !team::directory(&tx)?
        .iter()
        .any(|t| t["id"] == owner && matches!(t["role"].as_str(), Some("admin" | "billing")))
    {
        return Err(bad("Choose an active billing team member."));
    }
    let items = v["items"]
        .as_array()
        .filter(|a| (1..=100).contains(&a.len()))
        .ok_or_else(|| bad("Choose one to 100 charts."))?;
    let list = receivables::rows(&tx, today)?;
    let mut map = BTreeMap::new();
    for row in list
        .iter()
        .flat_map(|f| f["members"].as_array().into_iter().flatten())
    {
        map.insert(integer(row, "patient_id")?, row);
    }
    let mut saved = Vec::new();
    for i in items {
        object(i, &["patient_id", "digest"])?;
        let pid = integer(i, "patient_id")?;
        let r = map
            .remove(&pid)
            .ok_or_else(|| bad("Select each current chart only once."))?;
        if r["digest"] != i["digest"] || r["assignable"] != true {
            return Err(conflict(
                "A balance, task or household changed. Refresh receivables and review again.",
            ));
        }
        let t = team::create_task(
            &tx,
            json!({"patient_id":pid,"title":"Review this account with the billing team","assignee_id":owner,"due_date":due}),
        )?;
        saved.push(json!({"patient_id":pid,"task_id":t["id"]}));
    }
    let row = create(
        &tx,
        ASSIGN,
        json!({"items":saved,"assignee_id":owner,"due_date":due,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(row))
}
