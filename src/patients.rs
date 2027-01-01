//! Independent patient demographics and direct-guarantor family model.
//! These are Enamel rules, not a vendor API compatibility implementation.
use super::*;
use std::collections::HashSet;

const TEXT_FIELDS: &[(&str, usize)] = &[
    ("first_name", 200),
    ("last_name", 200),
    ("preferred_name", 200),
    ("address", 500),
    ("address2", 500),
    ("city", 200),
    ("region", 200),
    ("postal_code", 50),
    ("home_phone", 100),
    ("work_phone", 100),
    ("mobile_phone", 100),
    ("language", 100),
    ("contact_preference", 100),
    ("recall_preference", 100),
    ("primary_provider", 200),
    ("secondary_provider", 200),
];

pub(super) fn defaults(v: &mut Value) {
    if let Some(fields) = v.as_object_mut() {
        for (key, _) in TEXT_FIELDS {
            fields.entry((*key).to_string()).or_insert(json!(""));
        }
        fields
            .entry("consent_text".to_string())
            .or_insert(json!("unknown"));
        fields
            .entry("status".to_string())
            .or_insert(json!("active"));
        fields
            .entry("guarantor_id".to_string())
            .or_insert(Value::Null);
    }
}

pub(super) fn normalize(v: &mut Value) {
    if let Some(fields) = v.as_object_mut() {
        for key in TEXT_FIELDS
            .iter()
            .map(|(key, _)| *key)
            .chain(["status", "consent_text"])
        {
            if let Some(Value::String(value)) = fields.get_mut(key) {
                *value = value.trim().to_string();
            }
        }
    }
}

pub(super) fn validate(c: &Connection, v: &Value, id: i64) -> ApiResult<()> {
    if !v.is_object() {
        return Err(bad("Patient must be an object"));
    }
    for (key, max) in TEXT_FIELDS {
        if !v[*key].as_str().is_some_and(|value| value.len() <= *max) {
            return Err(bad(&format!("{key} must be text of at most {max} bytes")));
        }
    }
    choice(
        v,
        "status",
        &["active", "inactive", "archived", "deceased", "prospective"],
    )?;
    choice(v, "consent_text", &["unknown", "yes", "no"])?;
    if v["guarantor_id"].is_null() {
        return Ok(());
    }
    let target = integer(v, "guarantor_id")?;
    if target == id {
        return Err(conflict(
            "Use a null guarantor for a self-guaranteeing patient",
        ));
    }
    let head = record(c, "patients", target)
        .map_err(|_| bad("Guarantor must reference an existing patient"))?;
    // Walk historical chains defensively, even though new families must have one direct head.
    let mut visited = HashSet::new();
    if id > 0 {
        visited.insert(id);
    }
    let mut cursor = head.clone();
    loop {
        let current = integer(&cursor, "id")?;
        if !visited.insert(current) {
            return Err(conflict("Guarantor assignment would create a family cycle"));
        }
        if cursor["guarantor_id"].is_null() {
            break;
        }
        cursor = record(c, "patients", integer(&cursor, "guarantor_id")?)?;
    }
    if !head["guarantor_id"].is_null() {
        return Err(conflict("Guarantor must be a family head, not a dependent"));
    }
    if id > 0
        && list(c, "patients")?
            .iter()
            .any(|patient| patient["guarantor_id"].as_i64() == Some(id))
    {
        return Err(conflict(
            "Transfer current dependents before assigning this family head to another guarantor",
        ));
    }
    Ok(())
}

pub(super) async fn family(
    State(db): State<Db>,
    Path(patient_id): Path<i64>,
) -> ApiResult<Json<Value>> {
    let c = lock(&db)?;
    let patient = record(&c, "patients", patient_id)?;
    let head_id = patient["guarantor_id"].as_i64().unwrap_or(patient_id);
    let mut guarantor = record(&c, "patients", head_id)?;
    defaults(&mut guarantor);
    redact_patient(&mut guarantor);
    let mut members = Vec::new();
    for mut item in list(&c, "patients")? {
        if item["id"].as_i64() == Some(head_id) || item["guarantor_id"].as_i64() == Some(head_id) {
            defaults(&mut item);
            redact_patient(&mut item);
            members.push(item);
        }
    }
    let ids: HashSet<i64> = members
        .iter()
        .filter_map(|item| item["id"].as_i64())
        .collect();
    let mut balance = 0i64;
    for line in list(&c, "ledger")? {
        if line["patient_id"]
            .as_i64()
            .is_some_and(|id| ids.contains(&id))
        {
            balance = balance
                .checked_add(integer(&line, "amount_cents")?)
                .ok_or_else(|| bad("Family balance exceeds supported range"))?;
        }
    }
    audit(&c, "read_family", "patients", patient_id)?;
    Ok(Json(
        json!({"guarantor":guarantor,"members":members,"balance_cents":balance}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(value: ApiResult<T>) -> T {
        value.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn fixture() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        c
    }
    fn patient(c: &Connection, name: &str, head: Option<i64>) -> Value {
        ok(insert(
            c,
            "patients",
            json!({"name":name,"guarantor_id":head}),
        ))
    }
    #[test]
    fn demographics_reject_wrong_types_unknown_enums_and_oversized_fields() {
        let c = fixture();
        for (key, value) in [
            ("first_name", json!(1)),
            ("mobile_phone", json!({})),
            ("status", json!("unknown")),
            ("consent_text", json!(true)),
            ("postal_code", json!("X".repeat(51))),
        ] {
            let mut v = json!({"name":"Example"});
            defaults(&mut v);
            v[key] = value;
            assert!(validate(&c, &v, 0).is_err(), "{key} should be invalid");
        }
    }
    #[test]
    fn family_requires_head_and_prevents_cycles_and_implicit_family_moves() {
        let c = fixture();
        let a = patient(&c, "A", None);
        let aid = a["id"].as_i64().unwrap();
        let b = patient(&c, "B", Some(aid));
        let bid = b["id"].as_i64().unwrap();
        let other = patient(&c, "Other", None);
        let mut candidate = json!({"name":"C","guarantor_id":bid});
        defaults(&mut candidate);
        assert!(validate(&c, &candidate, 0).is_err());
        let mut changed = a.clone();
        defaults(&mut changed);
        changed["guarantor_id"] = json!(bid);
        assert!(validate(&c, &changed, aid).is_err());
        changed["guarantor_id"] = other["id"].clone();
        assert!(validate(&c, &changed, aid).is_err());
        changed["guarantor_id"] = Value::Null;
        assert!(validate(&c, &changed, aid).is_ok());
    }
    #[tokio::test]
    async fn family_balance_includes_head_and_dependents_only() {
        let c = fixture();
        let head = patient(&c, "Head", None);
        let id = head["id"].as_i64().unwrap();
        let dependent = patient(&c, "Child", Some(id));
        let other = patient(&c, "Other", None);
        for (patient, kind, amount) in [
            (&head, "charge", 1000),
            (&dependent, "payment", 300),
            (&other, "charge", 9000),
        ] {
            ok(insert(
                &c,
                "ledger",
                json!({"patient_id":patient["id"],"kind":kind,"description":"Example","amount_cents":amount}),
            ));
        }
        let db = Arc::new(Mutex::new(c));
        let Json(result) = ok(family(State(db), Path(dependent["id"].as_i64().unwrap())).await);
        assert_eq!(result["balance_cents"], 700);
        assert_eq!(result["members"].as_array().unwrap().len(), 2);
        assert_eq!(result["guarantor"]["id"], id);
    }
}
