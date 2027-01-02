//! Resolve the clinical owner and recipient at the time a record is signed.
//! Keep only the relevant identity and authority on the clinical history.
use super::*;
use workflow::{check_revision, object, on_patient};
pub(super) fn owner(c: &Connection, id: i64) -> ApiResult<Value> {
    let p = team::directory(c)?
        .into_iter()
        .find(|r| r["id"] == id)
        .ok_or_else(|| bad("Choose an active clinical owner."))?;
    if !auth::permissions::clinical_owner(c, id, text(&p, "role")?)? {
        return Err(bad(
            "Choose an active owner with clinical editing permission.",
        ));
    }
    Ok(p)
}
pub(super) fn recipient(c: &Connection, pid: i64, v: &Value, day: NaiveDate) -> ApiResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    object(v, &["id", "revision", "permission"])?;
    let row = on_patient(c, pid, "patient_contacts", integer(v, "id")?)?;
    check_revision(&row, v)?;
    if !matches!(v["permission"].as_str(), Some("guardian" | "caregiver"))
        || !row["permissions"]
            .as_array()
            .is_some_and(|a| a.contains(&v["permission"]))
        || !relatives::in_effect(&row)?
        || date(&row, "starts_on")? > day
        || (!row["ends_on"].is_null() && date(&row, "ends_on")? < day)
    {
        return Err(conflict(
            "Review the current contact and their recorded authority on the contact date.",
        ));
    }
    if let Some(id) = row["relative_id"].as_i64() {
        let p = record(c, "patients", id)?;
        if p["status"] != "active" || p["name"] != row["name"] {
            return Err(conflict(
                "The related person's chart changed. Review the named contact first.",
            ));
        }
    }
    Ok(
        json!({"id":row["id"],"name":row["name"],"revision":row["revision"],"permission":v["permission"]}),
    )
}
pub(super) fn identity(c: &Connection, v: &Value) -> ApiResult<Value> {
    let p = record(c, "patients", integer(v, "patient_id")?)?;
    if p["status"] != "active" || v["identity"] != json!({"name":p["name"],"dob":p["dob"]}) {
        return Err(conflict(
            "Review the active patient and current identity before signing.",
        ));
    }
    Ok(p)
}
pub(super) fn visit(
    c: &Connection,
    pid: i64,
    v: &Value,
    after: &str,
    source_id: &Value,
) -> ApiResult<Value> {
    if v.is_null() {
        return Ok(Value::Null);
    }
    object(v, &["id", "provider", "start", "status"])?;
    let r = on_patient(c, pid, "appointments", integer(v, "id")?)?;
    if r["id"] == *source_id
        || !active(&r)
        || text(&r, "start")? < after
        || ["start", "provider", "status"]
            .iter()
            .any(|k| v[*k] != r[*k])
    {
        return Err(conflict(
            "Review a current visit after the original encounter.",
        ));
    }
    Ok(v.clone())
}
