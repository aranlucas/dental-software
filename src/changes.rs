//! Small, transaction-scoped change counters. These let a second workstation
//! learn about newer work without re-reading patient records or renewing idle
//! sessions. Only counters for the actor's own projection contribute.
use super::*;
use std::collections::BTreeSet;
pub(crate) fn migrate(c: &Connection) -> ApiResult<()> {
    c.execute_batch(
        "CREATE TABLE workspace_changes(
    kind TEXT NOT NULL,
    owner INTEGER NOT NULL,
    revision INTEGER NOT NULL,
    PRIMARY KEY(kind,owner)
 );",
    )?;
    // The kind/owner pair is stable for a record. Changing filing or assignment
    // changes its shared value, never the identity of its private preference.
    for (event, image, condition) in [
        ("insert", "NEW", ""),
        ("update", "NEW", "WHEN OLD.data IS NOT NEW.data"),
        ("delete", "OLD", ""),
    ] {
        c.execute_batch(&format!("CREATE TRIGGER workspace_change_{event} AFTER {event} ON records {condition} BEGIN
     INSERT INTO workspace_changes(kind,owner,revision) VALUES (
       {image}.kind,
       CASE WHEN {image}.kind='task_inbox_updates' THEN COALESCE(json_extract({image}.data,'$.recorded_by.id'),-1) ELSE 0 END,
       1
     ) ON CONFLICT(kind,owner) DO UPDATE SET revision=revision+1;
    END;"))?;
    }
    Ok(())
}
pub(super) fn marker(c: &Connection, a: &auth::Actor) -> ApiResult<String> {
    let visible = KINDS
        .iter()
        .chain(workflow::kinds())
        .copied()
        .filter(|k| auth::can_read_kind(&a.role, k))
        .collect::<BTreeSet<_>>();
    let mut stmt=c.prepare_cached("SELECT kind,owner,revision FROM workspace_changes WHERE owner=0 OR owner=? ORDER BY kind,owner")?;
    let mut rows = stmt.query([a.id])?;
    let mut data = vec![json!([a.id, a.role]), json!(team::directory(c)?)];
    while let Some(row) = rows.next()? {
        let kind: String = row.get(0)?;
        let owner: i64 = row.get(1)?;
        if (owner == 0 && (visible.contains(kind.as_str()) || kind == photos::CHANGE))
            || (owner == a.id && kind == tasklists::PRIVATE)
        {
            data.push(json!([kind, row.get::<_, i64>(2)?]));
        }
    }
    Ok(sha256_hex(&Value::Array(data).to_string()))
}
