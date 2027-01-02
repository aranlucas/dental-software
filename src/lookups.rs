//! Shared hot-path record lookups. Index only fields used in these queries.
//! A compound index with row id as the implicit last column also preserves
//! insertion order, including the first response to a repeated request.
use super::*;
const REQUEST: &str = "SELECT data FROM records
 WHERE kind=?1 AND json_type(data,'$.request_id')='text'
 AND json_extract(data,'$.request_id')=?2 ORDER BY id LIMIT 1";
const PATIENT: &str = "SELECT data FROM records
 WHERE kind=?1 AND json_type(data,'$.patient_id')='integer'
 AND json_extract(data,'$.patient_id')=?2 ORDER BY id";

pub(super) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch(
        "CREATE INDEX records_request ON records(kind,json_extract(data,'$.request_id'))
    WHERE json_type(data,'$.request_id')='text';
    CREATE INDEX records_patient ON records(kind,json_extract(data,'$.patient_id'))
    WHERE json_type(data,'$.patient_id')='integer';",
    )?;
    Ok(())
}

fn read_data(row: &rusqlite::Row<'_>) -> ApiResult<Value> {
    let invalid = || bad("Stored record is invalid");
    let rusqlite::types::ValueRef::Text(text) = row.get_ref(0)? else {
        return Err(invalid());
    };
    serde_json::from_slice(text).map_err(|_| invalid())
}
pub(super) fn request(c: &Connection, k: &str, key: &str) -> ApiResult<Option<Value>> {
    let mut query = c.prepare_cached(REQUEST)?;
    let mut items = query.query(params![k, key])?;
    items.next()?.map(read_data).transpose()
}

pub(super) fn record(c: &Connection, k: &str, id: i64) -> ApiResult<Value> {
    let mut query = c.prepare_cached("SELECT data FROM records WHERE kind=? AND id=?")?;
    let mut items = query.query(params![k, id])?;
    items
        .next()?
        .map(read_data)
        .transpose()?
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, format!("{k} record not found")))
}

fn rows(c: &Connection, sql: &str, args: impl rusqlite::Params) -> ApiResult<Vec<Value>> {
    let mut query = c.prepare_cached(sql)?;
    let mut items = query.query(args)?;
    let mut values = Vec::new();
    while let Some(row) = items.next()? {
        values.push(read_data(row)?);
    }
    Ok(values)
}
pub(super) fn patient_records(c: &Connection, k: &str, pid: i64) -> ApiResult<Vec<Value>> {
    rows(c, PATIENT, params![k, pid])
}
pub(super) fn list(c: &Connection, k: &str) -> ApiResult<Vec<Value>> {
    rows(c, "SELECT data FROM records WHERE kind=? ORDER BY id", [k])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ok<T>(result: ApiResult<T>) -> T {
        result.unwrap_or_else(|e| panic!("{}", e.1))
    }
    fn compiled(c: &Connection, sql: &str, args: impl rusqlite::Params) -> String {
        c.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(args, |r| r.get::<_, String>(3))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .join(" ")
    }
    #[test]
    fn lookups_use_indexes_and_match_the_prior_order_after_upgrade() {
        let c = ok(storage::reference(10));
        let cases = [
            (
                "notes",
                json!({"id":1,"patient_id":5,"request_id":"Repeated-id"}),
            ),
            (
                "notes",
                json!({"id":2,"patient_id":1,"request_id":"repeated-id"}),
            ),
            (
                "other",
                json!({"id":3,"patient_id":1,"request_id":"Repeated-id"}),
            ),
            (
                "notes",
                json!({"id":4,"patient_id":1,"request_id":"Repeated-id"}),
            ),
            ("notes", json!({"id":5,"patient_id":"1","request_id":222})),
            ("notes", json!({"id":6,"patient_id":null})),
            (
                "notes",
                json!({"id":7,"patient_id":1,"request_id":"🦷 \"test\""}),
            ),
        ];
        for (kind, item) in &cases {
            c.execute(
                "INSERT INTO records(kind,data) VALUES(?,?)",
                params![kind, item.to_string()],
            )
            .unwrap();
        }
        let old = ok(list(&c, "notes"));
        ok(init(&c));
        ok(init(&c));
        assert_eq!(ok(list(&c, "notes")), old);
        let expected = old
            .into_iter()
            .filter(|i| i["patient_id"] == 1)
            .collect::<Vec<_>>();
        assert_eq!(ok(patient_records(&c, "notes", 1)), expected);
        for (key, idx) in [("Repeated-id", 0), ("repeated-id", 1), ("🦷 \"test\"", 6)] {
            assert_eq!(ok(request(&c, "notes", key)).as_ref(), Some(&cases[idx].1));
        }
        assert_eq!(ok(request(&c, "other", "Repeated-id")).unwrap()["id"], 3);
        for key in ["222", "unknown", "' OR 1=1", "repeated-ID"] {
            assert!(ok(request(&c, "notes", key)).is_none())
        }
        for (index, plan) in [
            (
                "records_request",
                compiled(&c, REQUEST, params!["notes", "Repeated-id"]),
            ),
            (
                "records_patient",
                compiled(&c, PATIENT, params!["notes", 1]),
            ),
        ] {
            assert!(
                plan.contains(index) && !plan.contains("TEMP B-TREE"),
                "{plan}"
            );
        }
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM schema_migrations WHERE version=11",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }
    #[test]
    fn lookups_large_practice_keeps_signing_replay_and_different_payload_conflicts() {
        let c = Connection::open_in_memory().unwrap();
        ok(init(&c));
        c.execute_batch("WITH RECURSIVE series(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM series WHERE i<5000)
       INSERT INTO records(kind,data) SELECT 'entries',json_object('id',i,'patient_id',(i % 500)+1,'request_id','example-request-'||i) FROM series;").unwrap();
        let data = json!({"confirm":true,"request_id":"example-request-new","patient_id":73,"note":"A signed entry"});
        let (fp, previous) = ok(workflow::signed_attempt(&c, "entries", &data));
        assert!(previous.is_none());
        let signed =
            json!({"id":5001,"patient_id":73,"request_id":data["request_id"],"fingerprint":fp});
        c.execute(
            "INSERT INTO records(kind,data) VALUES('entries',?)",
            [signed.to_string()],
        )
        .unwrap();
        assert_eq!(
            ok(workflow::signed_attempt(&c, "entries", &data)).1,
            Some(signed)
        );
        assert_eq!(ok(patient_records(&c, "entries", 73)).len(), 11);
        let mut changed = data;
        changed["note"] = json!("different");
        assert!(matches!(
            workflow::signed_attempt(&c, "entries", &changed),
            Err(ApiError(StatusCode::CONFLICT, _))
        ));
    }
}
