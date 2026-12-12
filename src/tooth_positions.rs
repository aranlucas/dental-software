//! Independent schematic positioning, not physical measurement or orthodontic prediction.
use super::*;
use serde::Deserialize;
use std::collections::{BTreeMap, HashSet};
const AXES: [&str; 6] = ["shift_m", "shift_o", "shift_b", "rotate", "tip_m", "tip_b"];
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Selection {
    tooth: String,
    revision: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    patient_id: i64,
    operation: String,
    teeth: Vec<Selection>,
    #[serde(default)]
    values: BTreeMap<String, f64>,
    reason: String,
}
fn limit(axis: &str) -> f64 {
    if axis.starts_with("shift_") {
        100.0
    } else {
        180.0
    }
}
fn value_valid(axis: &str, value: f64) -> bool {
    AXES.contains(&axis) && value.is_finite() && value.abs() <= limit(axis)
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    if !teeth::universal(text(v, "tooth")?)
        || integer(v, "revision")? < 1
        || v["coordinate_system"] != "schematic-v1"
    {
        return Err(bad("Invalid tooth position identity or coordinate system"));
    }
    for axis in AXES {
        if !v["position"][axis]
            .as_f64()
            .is_some_and(|n| value_valid(axis, n))
        {
            return Err(bad("Invalid position component"));
        }
    }
    Ok(())
}
pub(super) async fn change(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Change>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    if !["set", "adjust", "reset"].contains(&q.operation.as_str())
        || q.teeth.is_empty()
        || q.teeth.len() > 104
    {
        return Err(bad("Select 1–104 teeth and set, adjust or reset"));
    }
    if q.reason.trim().is_empty() || q.reason.len() > 2000 {
        return Err(bad("A reason of at most 2000 bytes is required"));
    }
    if (q.operation == "reset" && !q.values.is_empty())
        || (q.operation != "reset" && q.values.is_empty())
        || q.values.iter().any(|(axis, n)| !value_valid(axis, *n))
    {
        return Err(bad(
            "Provide bounded position components, or no values for reset",
        ));
    }
    let mut seen = HashSet::new();
    for t in &q.teeth {
        if !teeth::universal(&t.tooth) || t.revision < 0 || !seen.insert(t.tooth.clone()) {
            return Err(bad("Invalid or repeated tooth selection"));
        }
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    record(&tx, "patients", q.patient_id)?;
    let history = list(&tx, "tooth_positions")?;
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let mut result = Vec::new();
    for t in q.teeth {
        let prior = history
            .iter()
            .filter(|p| p["patient_id"] == q.patient_id && p["tooth"] == t.tooth)
            .max_by_key(|p| p["revision"].as_i64().unwrap_or(0));
        let revision = prior.and_then(|p| p["revision"].as_i64()).unwrap_or(0);
        if revision != t.revision {
            return Err(conflict("Tooth position changed; reload before editing"));
        }
        let mut position =
            json!({"shift_m":0.0,"shift_o":0.0,"shift_b":0.0,"rotate":0.0,"tip_m":0.0,"tip_b":0.0});
        if q.operation != "reset" {
            if let Some(p) = prior {
                position = p["position"].clone();
            }
            for (axis, n) in &q.values {
                let next = if q.operation == "adjust" {
                    position[axis]
                        .as_f64()
                        .ok_or_else(|| bad("Stored position is invalid"))?
                        + n
                } else {
                    *n
                };
                if !value_valid(axis, next) {
                    return Err(bad("Result exceeds position limits"));
                }
                position[axis] = json!(next);
            }
        }
        result.push(insert(&tx,"tooth_positions",json!({"patient_id":q.patient_id,"tooth":t.tooth,"revision":revision.checked_add(1).ok_or_else(||bad("Revision limit reached"))?,"supersedes_id":prior.map(|p|p["id"].clone()),"position":position,"coordinate_system":"schematic-v1","operation":q.operation,"reason":q.reason.trim(),"actor":actor}))?);
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(json!({"items":result}))))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(r: ApiResult<T>) -> T {
        r.unwrap_or_else(|e| panic!("{}", e.1))
    }
    async fn apply(
        db: &Db,
        id: i64,
        op: &str,
        teeth: Value,
        values: Value,
    ) -> ApiResult<(StatusCode, Json<Value>)> {
        change(State(db.clone()),HeaderMap::new(),Json(serde_json::from_value(json!({"patient_id":id,"operation":op,"teeth":teeth,"values":values,"reason":"Schematic correction"})).unwrap())).await
    }
    #[tokio::test]
    async fn positioning_is_atomic_revisioned_and_reset_preserves_clinical_records() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Fictional"})));
        let id = p["id"].as_i64().unwrap();
        let finding = ok(insert(
            &c,
            "tooth_findings",
            json!({"patient_id":id,"tooth":"A","finding":"missing","surfaces":"","observed_date":"2020-01-01","note":"Original"}),
        ));
        let db = Arc::new(Mutex::new(c));
        let (_, Json(first)) = ok(apply(
            &db,
            id,
            "set",
            json!([{"tooth":"A","revision":0},{"tooth":"51","revision":0}]),
            json!({"rotate":20,"shift_m":2}),
        )
        .await);
        assert_eq!(first["items"][1]["position"]["rotate"], 20.0);
        // The second tooth is stale; the first insert and its audit entry must roll back.
        let before = ok(lock(&db))
            .query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
            .unwrap();
        assert!(
            apply(
                &db,
                id,
                "adjust",
                json!([{"tooth":"A","revision":1},{"tooth":"51","revision":0}]),
                json!({"rotate":10})
            )
            .await
            .is_err()
        );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "tooth_positions")).len(), 2);
            assert_eq!(
                c.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                before
            );
        }
        let (_, Json(adjusted)) = ok(apply(
            &db,
            id,
            "adjust",
            json!([{"tooth":"A","revision":1}]),
            json!({"rotate":-20}),
        )
        .await);
        assert_eq!(adjusted["items"][0]["position"]["rotate"], 0.0);
        assert_eq!(adjusted["items"][0]["position"]["shift_m"], 2.0);
        assert!(
            apply(
                &db,
                id,
                "adjust",
                json!([{"tooth":"A","revision":2}]),
                json!({"shift_m":100})
            )
            .await
            .is_err()
        );
        let (_, Json(reset)) = ok(apply(
            &db,
            id,
            "reset",
            json!([{"tooth":"A","revision":2}]),
            json!({}),
        )
        .await);
        assert_eq!(reset["items"][0]["revision"], 3);
        assert_eq!(reset["items"][0]["position"]["shift_m"], 0.0);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "tooth_positions")).len(), 4);
        assert_eq!(ok(list(&c, "tooth_findings")), vec![finding]);
    }
    #[tokio::test]
    async fn positioning_rejects_ambiguous_and_out_of_range_requests_without_writes() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Validation fixture"})));
        let id = p["id"].as_i64().unwrap();
        let db = Arc::new(Mutex::new(c));
        for (op, selections, values) in [
            ("set", json!([]), json!({"rotate":0})),
            (
                "set",
                json!([{"tooth":"04","revision":0}]),
                json!({"rotate":0}),
            ),
            (
                "set",
                json!([{"tooth":"4","revision":-1}]),
                json!({"rotate":0}),
            ),
            (
                "set",
                json!([{"tooth":"4","revision":0},{"tooth":"4","revision":0}]),
                json!({"rotate":0}),
            ),
            (
                "set",
                json!([{"tooth":"4","revision":0}]),
                json!({"rotate":181}),
            ),
            ("set", json!([{"tooth":"4","revision":0}]), json!({"x":2})),
            (
                "reset",
                json!([{"tooth":"4","revision":0}]),
                json!({"rotate":0}),
            ),
            ("set", json!([{"tooth":"4","revision":0}]), json!({})),
        ] {
            assert!(apply(&db, id, op, selections, values).await.is_err());
        }
        let c = ok(lock(&db));
        assert!(ok(list(&c, "tooth_positions")).is_empty());
        assert!(!value_valid("rotate", f64::NAN));
        assert!(!value_valid("shift_m", f64::INFINITY));
    }
}
