//! Transactional, versioned upgrades for local practice databases.
use super::*;

pub(super) const SCHEMA_VERSION: i64 = 12;

pub(super) fn initialize(c: &Connection) -> ApiResult<()> {
    c.execute_batch("PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;")?;
    migrate(c, SCHEMA_VERSION)
}
/// Compare an offline copy with the exact migrations that produced its version
/// before allowing any schema changes to that copy.
pub(super) fn reference(version: i64) -> ApiResult<Connection> {
    if !(4..=SCHEMA_VERSION).contains(&version) {
        return Err(bad(&format!(
            "Backup schema {version} does not match supported schemas 4–{SCHEMA_VERSION}"
        )));
    }
    let c = Connection::open_in_memory()?;
    migrate(&c, version)?;
    Ok(c)
}
fn migrate(c: &Connection, target: i64) -> ApiResult<()> {
    let tx = c.unchecked_transaction()?;
    let version: i64 = tx.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(ApiError(
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("Database schema {version} is newer than supported schema {SCHEMA_VERSION}"),
        ));
    }
    tx.execute_batch("CREATE TABLE IF NOT EXISTS schema_migrations(version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL, description TEXT NOT NULL);")?;
    if version < 1 {
        tx.execute_batch("CREATE TABLE IF NOT EXISTS records(id INTEGER PRIMARY KEY AUTOINCREMENT,kind TEXT NOT NULL,data TEXT NOT NULL CHECK(json_valid(data)));
            CREATE INDEX IF NOT EXISTS records_kind ON records(kind);
            CREATE TABLE IF NOT EXISTS audit(id INTEGER PRIMARY KEY,action TEXT NOT NULL,entity TEXT NOT NULL,entity_id INTEGER NOT NULL,created_at TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS files(id INTEGER PRIMARY KEY,media_type TEXT NOT NULL,content BLOB NOT NULL,FOREIGN KEY(id) REFERENCES records(id));")?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(1,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Initial records, files and audit storage"
            ],
        )?;
    }
    if version < 2 {
        tx.execute_batch("UPDATE records SET data=json_set(data,
            '$.confirmation', CASE WHEN json_extract(data,'$.status')='confirmed' THEN 'confirmed' ELSE coalesce(json_extract(data,'$.confirmation'),'unconfirmed') END,
            '$.status', CASE WHEN json_extract(data,'$.status')='confirmed' THEN 'scheduled' ELSE json_extract(data,'$.status') END)
            WHERE kind='appointments';")?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(2,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Separate appointment confirmation from visit lifecycle"
            ],
        )?;
    }
    if version < 3 {
        auth::schema(&tx)?;
        tx.execute_batch("ALTER TABLE audit ADD COLUMN actor_id INTEGER; ALTER TABLE audit ADD COLUMN actor_name TEXT;")?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(3,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Staff identity, sessions and attributed audit"
            ],
        )?;
    }
    if version < 4 {
        tx.execute_batch("CREATE TABLE appointment_changes(id INTEGER PRIMARY KEY AUTOINCREMENT,appointment_id INTEGER NOT NULL,patient_id INTEGER NOT NULL,data TEXT NOT NULL CHECK(json_valid(data))); CREATE INDEX appointment_changes_visit ON appointment_changes(appointment_id,id); CREATE TRIGGER appointment_changes_no_update BEFORE UPDATE ON appointment_changes BEGIN SELECT RAISE(ABORT,'Appointment changes are immutable'); END; CREATE TRIGGER appointment_changes_no_delete BEFORE DELETE ON appointment_changes BEGIN SELECT RAISE(ABORT,'Appointment changes are immutable'); END;")?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(4,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Immutable appointment change snapshots"
            ],
        )?;
    }
    if version < 5 && target >= 5 {
        auth::access::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(5,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Staff session activity and idle timeout"
            ],
        )?;
    }
    if version < 6 && target >= 6 {
        activity::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(6,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Append-only audit trail with patient, role and workstation"
            ],
        )?;
    }
    if version < 7 && target >= 7 {
        auth::factor::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(7,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Encrypted staff authenticator secrets and single-use recovery codes"
            ],
        )?;
    }
    if version < 8 && target >= 8 {
        uploads::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(8,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Separate patient file intake awaiting staff review"
            ],
        )?;
    }
    if version < 9 && target >= 9 {
        changes::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(9,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Workspace change counters for visible records"
            ],
        )?;
    }
    if version < 10 && target >= 10 {
        tx.execute_batch(include_str!("staff_chat/migration.sql"))?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(10,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Participant-scoped staff conversations and read markers"
            ],
        )?;
    }
    if version < 11 && target >= 11 {
        lookups::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(11,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Indexed patient histories and request identifiers"
            ],
        )?;
    }
    if version < 12 && target >= 12 {
        photos::migrate(&tx)?;
        tx.execute(
            "INSERT INTO schema_migrations VALUES(12,?,?)",
            params![
                Utc::now().to_rfc3339(),
                "Current patient identification pictures"
            ],
        )?;
    }
    tx.pragma_update(None, "user_version", target)?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_data_upgrades_once_and_preserves_confirmation_and_other_fields() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE records(id INTEGER PRIMARY KEY,kind TEXT NOT NULL,data TEXT NOT NULL);",
        )
        .unwrap();
        c.execute(
            "INSERT INTO records VALUES(1,'appointments',?)",
            [
                json!({"id":1,"status":"confirmed","reason":"Keep this","patient_id":45})
                    .to_string(),
            ],
        )
        .unwrap();
        c.execute(
            "INSERT INTO records VALUES(2,'appointments',?)",
            [json!({"id":2,"status":"arrived","confirmation":"contacted"}).to_string()],
        )
        .unwrap();
        initialize(&c).unwrap_or_else(|e| panic!("{}", e.1));
        initialize(&c).unwrap_or_else(|e| panic!("{}", e.1));
        let first = record(&c, "appointments", 1).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(first["status"], "scheduled");
        assert_eq!(first["confirmation"], "confirmed");
        assert_eq!(first["reason"], "Keep this");
        assert_eq!(first["patient_id"], 45);
        let second = record(&c, "appointments", 2).unwrap_or_else(|e| panic!("{}", e.1));
        assert_eq!(second["status"], "arrived");
        assert_eq!(second["confirmation"], "contacted");
        assert_eq!(
            c.query_row("SELECT count(*) FROM appointment_changes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let mut updated = first.clone();
        updated["reason"] = json!("New reason");
        save(&c, "appointments", 1, &updated).unwrap_or_else(|e| panic!("{}", e.1));
        let kind: String = c
            .query_row(
                "SELECT json_extract(data,'$.kind') FROM appointment_changes",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kind, "changed");

        assert_eq!(
            c.query_row("SELECT count(*) FROM schema_migrations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
        assert_eq!(
            c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            SCHEMA_VERSION
        );
    }
    #[test]
    fn future_schema_is_rejected_without_rewriting_version() {
        let c = Connection::open_in_memory().unwrap();
        c.pragma_update(None, "user_version", 99).unwrap();
        assert!(initialize(&c).is_err());
        assert_eq!(
            c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            99
        );
    }
}
