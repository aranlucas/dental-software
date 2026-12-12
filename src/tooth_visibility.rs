//! Chart visibility is independent of clinical absence and positioning.
use super::*;
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Change {
    patient_id: i64,
    tooth: String,
    revision: i64,
    hidden: bool,
    reason: String,
}
pub(super) fn validate(v: &Value) -> ApiResult<()> {
    if !teeth::universal(text(v, "tooth")?)
        || integer(v, "revision")? < 1
        || !v["hidden"].is_boolean()
    {
        return Err(bad("Invalid tooth visibility"));
    }
    Ok(())
}
pub(super) async fn change(
    State(db): State<Db>,
    headers: HeaderMap,
    Json(q): Json<Change>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    origin(&headers)?;
    if !teeth::universal(&q.tooth)
        || q.revision < 0
        || q.reason.trim().is_empty()
        || q.reason.len() > 2000
    {
        return Err(bad(
            "Valid tooth, revision and reason (up to 2000 bytes) required",
        ));
    }
    let mut c = lock(&db)?;
    let tx = c.transaction()?;
    record(&tx, "patients", q.patient_id)?;
    let history = list(&tx, "tooth_visibility")?;
    let prior = history
        .iter()
        .filter(|v| v["patient_id"] == q.patient_id && v["tooth"] == q.tooth)
        .max_by_key(|v| v["revision"].as_i64().unwrap_or(0));
    let revision = prior.and_then(|v| v["revision"].as_i64()).unwrap_or(0);
    if revision != q.revision {
        return Err(conflict("Tooth visibility changed; reload before editing"));
    }
    let actor = auth::current_actor().map(|a| json!({"id":a.id,"name":a.name,"role":a.role}));
    let item = insert(
        &tx,
        "tooth_visibility",
        json!({"patient_id":q.patient_id,"tooth":q.tooth,"revision":revision.checked_add(1).ok_or_else(||bad("Revision limit reached"))?,"supersedes_id":prior.map(|v|v["id"].clone()),"hidden":q.hidden,"reason":q.reason.trim(),"actor":actor}),
    )?;
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(item)))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(v: ApiResult<T>) -> T {
        v.unwrap_or_else(|e| panic!("{}", e.1))
    }
    #[tokio::test]
    async fn visibility_history_is_independent_and_stale_edits_do_not_write() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        let p = ok(insert(&c, "patients", json!({"name":"Visibility fixture"})));
        let id = p["id"].as_i64().unwrap();
        let finding = ok(insert(
            &c,
            "tooth_findings",
            json!({"patient_id":id,"tooth":"4","finding":"missing","surfaces":"","observed_date":"2020-01-01","note":"Keep"}),
        ));
        let db = Arc::new(Mutex::new(c));
        let request = |revision, hidden| Change {
            patient_id: id,
            tooth: "4".into(),
            revision,
            hidden,
            reason: "Display preference".into(),
        };
        let (_, Json(first)) =
            ok(change(State(db.clone()), HeaderMap::new(), Json(request(0, true))).await);
        assert_eq!(first["hidden"], true);
        let reset_request:tooth_positions::Change=serde_json::from_value(json!({"patient_id":id,"operation":"reset","teeth":[{"tooth":"4","revision":0}],"reason":"Reset only positioning"})).unwrap();
        let _ =
            ok(
                tooth_positions::change(State(db.clone()), HeaderMap::new(), Json(reset_request))
                    .await,
            );
        {
            let c = ok(lock(&db));
            assert_eq!(ok(list(&c, "tooth_visibility")), vec![first.clone()]);
        }

        assert!(
            change(State(db.clone()), HeaderMap::new(), Json(request(0, false)))
                .await
                .is_err()
        );
        let (_, Json(last)) =
            ok(change(State(db.clone()), HeaderMap::new(), Json(request(1, false))).await);
        assert_eq!(last["revision"], 2);
        assert_eq!(last["supersedes_id"], first["id"]);
        let c = ok(lock(&db));
        assert_eq!(ok(list(&c, "tooth_visibility")).len(), 2);
        assert_eq!(ok(list(&c, "tooth_findings")), vec![finding]);
        assert_eq!(ok(list(&c, "tooth_positions")).len(), 1);
    }
}
