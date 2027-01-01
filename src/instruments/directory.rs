//! Every load references the exact machine, cycle type and pack definitions
//! reviewed by staff. A change in the directory cannot rewrite a load.
use super::*;
pub(super) const ENTRY: &str = "instrument_catalog";
pub(super) fn key(row: &Value) -> i64 {
    row["entry_id"]
        .as_i64()
        .or_else(|| row["id"].as_i64())
        .unwrap_or(0)
}
pub(super) struct Directory(BTreeMap<i64, Value>);
impl Directory {
    pub(super) fn load(c: &Connection) -> ApiResult<Self> {
        let rows = list(c, ENTRY)?.into_iter().map(|r| (key(&r), r)).collect();
        Ok(Self(rows))
    }
    pub(super) fn current(&self, version: i64, kind: &str) -> ApiResult<&Value> {
        self.0
            .values()
            .find(|r| r["id"] == version && r["archived"] == false && r["details"]["kind"] == kind)
            .ok_or_else(|| {
                conflict("The equipment entry changed or is inactive. Refresh the directory.")
            })
    }
    pub(super) fn pack(&self, id: i64) -> ApiResult<&Value> {
        let pack = self.current(id, "pack")?;
        for item in pack["details"]["contents"].as_array().into_iter().flatten() {
            self.current(integer(item, "item_id")?, "item")?;
        }
        Ok(pack)
    }
}
pub(super) fn site(c: &Connection, details: &Value) -> ApiResult<Value> {
    if details["site_id"].is_null() {
        return Ok(Value::Null);
    }
    let site = record(c, "office_sites", integer(details, "site_id")?)?;
    if site["active"] != true {
        return Err(conflict("Select an active office for this machine."));
    }
    Ok(json!({"id":site["id"],"name":site["name"],"code":site["code"]}))
}
fn fields(c: &Connection, catalog: &Directory, input: &Value) -> ApiResult<Value> {
    let kind = text(input, "kind")?;
    let code = identifier(text(input, "code")?)?;
    let name = line(input, "name", 64)?;
    let mut row = json!({"kind":kind,"code":code,"name":name});
    match kind {
        "item" => object(input, &["kind", "name", "code"])?,
        "device" => {
            object(input, &["kind", "name", "code", "serial", "site_id"])?;
            row["serial"] = json!(line(input, "serial", 64)?);
            row["site_id"] = site(c, input)?["id"].clone();
        }
        "program" => {
            object(input, &["kind", "name", "code", "test"])?;
            row["test"] = json!(
                input["test"]
                    .as_bool()
                    .ok_or_else(|| bad("Identify test cycle types explicitly."))?
            );
        }
        "pack" => {
            object(input, &["kind", "name", "code", "contents"])?;
            let items = input["contents"]
                .as_array()
                .filter(|r| (1..=40).contains(&r.len()))
                .ok_or_else(|| bad("List 1–40 different instruments for the pack."))?;
            let mut seen = BTreeSet::new();
            for r in items {
                object(r, &["item_id", "quantity"])?;
                let id = integer(r, "item_id")?;
                catalog.current(id, "item")?;
                if !seen.insert(id) || !(1..=100).contains(&integer(r, "quantity")?) {
                    return Err(bad("Enter each instrument once with a count of 1–100."));
                }
            }
            row["contents"] = input["contents"].clone();
        }
        _ => return Err(bad("Choose a machine, cycle type, instrument or pack.")),
    }
    Ok(row)
}
async fn save(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "previous_id",
            "details",
            "archived",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fp, prior) = signed_attempt(&tx, ENTRY, &v)?;
    if let Some(row) = prior {
        return Ok(Json(row));
    }
    let catalog = Directory::load(&tx)?;
    let prev = if !v["previous_id"].is_null() {
        Some(
            catalog
                .0
                .values()
                .find(|r| r["id"] == v["previous_id"])
                .ok_or_else(|| conflict("Refresh the current directory version."))?,
        )
    } else {
        None
    };
    let archive = v["archived"]
        .as_bool()
        .ok_or_else(|| bad("Choose the directory status."))?;
    let details = if archive {
        if !v["details"].is_null() {
            return Err(bad("Retire a version without changing its details."));
        }
        prev.filter(|r| r["archived"] == false)
            .ok_or_else(|| conflict("Choose a current, active entry."))?["details"]
            .clone()
    } else {
        fields(&tx, &catalog, &v["details"])?
    };
    let root = prev.map(key);
    if let Some(old) = prev {
        let d = &old["details"];
        if ["kind", "code", "serial", "test"]
            .iter()
            .any(|k| d[*k] != details[*k])
        {
            return Err(bad(
                "Keep the same category, code, serial and cycle purpose. Create a new entry for a replacement.",
            ));
        }
        if d == &details && old["archived"] == archive {
            return Err(bad("Change the details or the directory status."));
        }
    }
    let serial = |v: &Value| {
        v["serial"]
            .as_str()
            .map(|s| s.split_whitespace().collect::<String>().to_lowercase())
    };
    if catalog.0.iter().any(|(id, r)| {
        Some(*id) != root
            && (r["details"]["code"] == details["code"]
                || (details["kind"] == "device" && serial(&r["details"]) == serial(&details)))
    }) {
        return Err(conflict(
            "Each directory code and machine serial must be unique, including retired records.",
        ));
    }
    let saved = create(
        &tx,
        ENTRY,
        json!({"entry_id":root,"details":details,"archived":archive,"previous_id":v["previous_id"],"reason":text(&v,"reason")?,"request_id":v["request_id"],"fingerprint":fp}),
    )?;
    tx.commit()?;
    Ok(Json(saved))
}
pub(super) fn routes() -> Router<Db> {
    Router::new()
        .route("/api/instruments/directory", post(save))
        .route(
            "/instrument-directory.js",
            asset(
                "text/javascript",
                include_str!("../../static/instrument-directory.js"),
            ),
        )
}
