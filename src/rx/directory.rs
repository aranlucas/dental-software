use super::*;
pub(super) fn pharmacy(c: &Connection, v: &Value) -> ApiResult<Value> {
    if v["pharmacy_id"].is_null() {
        if !v["pharmacy_revision"].is_null() {
            return Err(bad("Select a pharmacy before specifying its version"));
        }
        return Ok(Value::Null);
    }
    let p = record(c, PHARMACY, integer(v, "pharmacy_id")?)?;
    if p["status"] != "active" || p["revision"] != v["pharmacy_revision"] {
        return Err(conflict(
            "Pharmacy details changed. Choose a current entry.",
        ));
    }
    Ok(
        json!({"id":p["id"],"revision":p["revision"],"name":p["name"],"address":p["address"],"phone":p["phone"],"fax":p["fax"]}),
    )
}
pub(super) fn preferred(c: &Connection, pid: i64) -> ApiResult<Option<Value>> {
    Ok(list(c, PREF)?.into_iter().rfind(|r| r["patient_id"] == pid))
}
pub(super) async fn preference(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "patient_id",
            "pharmacy_id",
            "pharmacy_revision",
            "previous_id",
            "reason",
            "confirm",
            "request_id",
        ],
    )?;
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    let (fingerprint, prior) = signed_attempt(&tx, PREF, &v)?;
    if let Some(saved) = prior {
        return Ok(Json(saved));
    }
    let pid = integer(&v, "patient_id")?;
    record(&tx, "patients", pid)?;
    let preferred = preferred(&tx, pid)?;
    if preferred.as_ref().map(|r| &r["id"]).unwrap_or(&Value::Null) != &v["previous_id"] {
        return Err(conflict(
            "The preferred pharmacy changed. Review the current preference.",
        ));
    }
    let snapshot = pharmacy(&tx, &v)?;
    if preferred
        .as_ref()
        .map(|r| &r["pharmacy"])
        .unwrap_or(&Value::Null)
        == &snapshot
    {
        return Err(bad("Choose a different preference"));
    }
    let out = create(
        &tx,
        PREF,
        json!({"patient_id":pid,"previous_id":v["previous_id"],"pharmacy":snapshot,"reason":text(&v,"reason")?,
        "fingerprint":fingerprint,"request_id":v["request_id"]}),
    )?;
    tx.commit()?;
    Ok(Json(out))
}
pub(super) async fn directory(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(v): Json<Value>,
) -> ApiResult<Json<Value>> {
    origin(&headers)?;
    object(
        &v,
        &[
            "type",
            "id",
            "revision",
            "name",
            "address",
            "phone",
            "fax",
            "medication",
            "status",
            "reason",
        ],
    )?;
    choice(&v, "type", &["pharmacy", "template"])?;
    choice(&v, "status", &["active", "archived"])?;
    let name = line(&v, "name", true)?;
    let pharmacy = v["type"] == "pharmacy";
    let k = if pharmacy { PHARMACY } else { LIBRARY };
    let mut updated = json!({"name":name,"status":v["status"]});
    if pharmacy {
        if v.get("medication").is_some() {
            return Err(bad("Medication fields belong to a template"));
        }
        updated["address"] = json!(line(&v, "address", true)?);
        updated["phone"] = json!(line(&v, "phone", false)?);
        updated["fax"] = json!(line(&v, "fax", false)?);
    } else {
        if ["address", "phone", "fax"]
            .iter()
            .any(|k| v.get(k).is_some())
        {
            return Err(bad("Pharmacy fields belong to a directory entry"));
        }
        updated["medication"] = medication(&v["medication"])?;
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    if list(&tx, k)?.iter().any(|r| {
        r["id"] != v["id"]
            && same(&r["name"], &v["name"])
            && (!pharmacy || same(&r["address"], &v["address"]))
    }) {
        return Err(conflict(
            "This entry already exists. Check archived records.",
        ));
    }
    let saved = if v["id"].is_null() {
        if v["status"] != "active" || !v["revision"].is_null() {
            return Err(bad("Create an active entry"));
        }
        updated["events"] = json!([]);
        create(&tx, k, updated)?
    } else {
        let mut r = record(&tx, k, integer(&v, "id")?)?;
        check_revision(&r, &v)?;
        let mut before = json!({});
        for (key, value) in updated.as_object().unwrap() {
            if r[key] != *value {
                before[key] = r[key].clone();
                r[key] = value.clone();
            }
        }
        if before == json!({}) {
            return Err(bad("No changes to save"));
        }
        transition(
            &tx,
            k,
            &mut r,
            json!({"status":updated["status"],"before":before,"note":text(&v,"reason")?}),
        )?;
        r
    };
    tx.commit()?;
    Ok(Json(saved))
}
