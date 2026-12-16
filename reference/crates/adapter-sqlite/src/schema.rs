//! Single owner of embedded schema artifacts, versions and verified pragma values.

use std::collections::BTreeMap;
use std::time::Duration;

use demo_ports::Error;
use rusqlite::{Connection, TransactionBehavior};

use crate::error::{INVALID, storage};

/// Intent journal schema, loaded from its native SQL artifact.
pub(super) const INTENT_SCHEMA: &str = include_str!("../migrations/intent_0001_initial.sql");
/// Flight journal schema, loaded from its native SQL artifact.
pub(super) const FLIGHT_SCHEMA: &str = include_str!("../migrations/flight_0001_initial.sql");
/// Current schema generation for both adapter databases.
pub(super) const SCHEMA_VERSION: i64 = 1;
/// `SQLite` application id for the intent journal.
pub(super) const INTENT_APPLICATION_ID: i64 = 1_129_270_867;
/// `SQLite` application id for the flight journal.
pub(super) const FLIGHT_APPLICATION_ID: i64 = 1_146_379_348;
/// Maximum time to wait for a contended write lock.
pub(super) const BUSY_TIMEOUT_MS: u64 = 500;
/// `PRAGMA synchronous=FULL` numeric value.
pub(super) const SYNCHRONOUS_FULL: i64 = 2;
/// `PRAGMA foreign_keys=ON` numeric value.
pub(super) const FOREIGN_KEYS_ON: i64 = 1;
/// `PRAGMA recursive_triggers=ON` numeric value.
pub(super) const RECURSIVE_TRIGGERS_ON: i64 = 1;

/// Read the `(application_id, user_version)` pair identifying a database.
pub(super) fn identity(connection: &Connection) -> Result<(i64, i64), Error> {
    Ok((
        connection
            .pragma_query_one(None, "application_id")
            .map_err(|err| storage(&err))?,
        connection
            .pragma_query_one(None, "user_version")
            .map_err(|err| storage(&err))?,
    ))
}

/// Initialize a new database from `migration` or verify an existing one.
///
/// # Errors
///
/// Rejects foreign databases, failed durability settings or schema drift.
pub(super) fn initialize(
    connection: &mut Connection,
    migration: &str,
    application_id: i64,
    recursive_triggers: bool,
) -> Result<(), Error> {
    let initial = identity(connection)?;
    if initial == (0, 0) {
        let objects: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
            .map_err(|err| storage(&err))?;
        if objects != 0 {
            return Err(INVALID);
        }
    } else if initial != (application_id, SCHEMA_VERSION) {
        return Err(INVALID);
    }
    configure(connection, recursive_triggers)?;
    if initial == (0, 0) {
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        if identity(&tx)? == (0, 0) {
            tx.execute_batch(migration).map_err(|err| storage(&err))?;
            tx.pragma_update(None, "application_id", application_id)
                .map_err(|err| storage(&err))?;
            tx.pragma_update(None, "user_version", SCHEMA_VERSION)
                .map_err(|err| storage(&err))?;
        }
        if identity(&tx)? != (application_id, SCHEMA_VERSION) {
            return Err(INVALID);
        }
        tx.commit().map_err(|err| storage(&err))?;
    }
    verify(connection, migration)
}

fn configure(connection: &Connection, recursive_triggers: bool) -> Result<(), Error> {
    connection
        .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
        .map_err(|err| storage(&err))?;
    let mode: String = connection
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    connection
        .pragma_update(None, "synchronous", SYNCHRONOUS_FULL)
        .map_err(|err| storage(&err))?;
    connection
        .pragma_update(None, "foreign_keys", true)
        .map_err(|err| storage(&err))?;
    if recursive_triggers {
        connection
            .pragma_update(None, "recursive_triggers", true)
            .map_err(|err| storage(&err))?;
    }
    if mode != "wal" {
        return Err(INVALID);
    }
    let timeout = i64::try_from(BUSY_TIMEOUT_MS).map_err(|_| INVALID)?;
    let mut expected = vec![
        ("synchronous", SYNCHRONOUS_FULL),
        ("foreign_keys", FOREIGN_KEYS_ON),
        ("busy_timeout", timeout),
    ];
    if recursive_triggers {
        expected.push(("recursive_triggers", RECURSIVE_TRIGGERS_ON));
    }
    for (name, value) in expected {
        if connection
            .pragma_query_one::<i64>(None, name)
            .map_err(|err| storage(&err))?
            != value
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

/// Compare the live database with a throwaway database built from `migration`.
///
/// Per-object inventory and normalized SQL avoid depending on concatenated text order.
pub(super) fn verify(connection: &Connection, migration: &str) -> Result<(), Error> {
    let expected = Connection::open_in_memory().map_err(|err| storage(&err))?;
    expected
        .execute_batch(migration)
        .map_err(|err| storage(&err))?;
    if inventory(&expected)? != inventory(connection)? {
        return Err(INVALID);
    }
    Ok(())
}

fn inventory(connection: &Connection) -> Result<BTreeMap<String, (String, String, String)>, Error> {
    let mut statement = connection
        .prepare(
            "SELECT type,name,tbl_name,sql FROM sqlite_schema
             WHERE name NOT LIKE 'sqlite_%' ORDER BY name",
        )
        .map_err(|err| storage(&err))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(|err| storage(&err))?;
    let mut objects = BTreeMap::new();
    for row in rows {
        let (kind, name, table, sql) = row.map_err(|err| storage(&err))?;
        let normalized = sql
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        objects.insert(name, (kind, table, normalized));
    }
    Ok(objects)
}

#[cfg(test)]
mod tests {
    use demo_core::SINGLE_STEP_MM_MAX;
    use rusqlite::Connection;

    use super::{FLIGHT_SCHEMA, INTENT_SCHEMA, verify};

    fn migrated(migration: &str) -> Connection {
        let connection = Connection::open_in_memory().expect("memory");
        connection
            .execute_batch(migration)
            .expect("migration applies");
        connection
    }

    #[test]
    fn migration_inventory_accepts_exact_schema() {
        for migration in [INTENT_SCHEMA, FLIGHT_SCHEMA] {
            let connection = migrated(migration);
            verify(&connection, migration).expect("exact schema");
        }
    }

    #[test]
    fn migration_inventory_rejects_dropped_or_extra_objects() {
        let connection = migrated(INTENT_SCHEMA);
        connection
            .execute_batch("DROP TRIGGER retain_intent;")
            .expect("drop");
        assert!(verify(&connection, INTENT_SCHEMA).is_err());
        let connection = migrated(FLIGHT_SCHEMA);
        connection
            .execute_batch("CREATE INDEX extra ON actions(sequence);")
            .expect("extra");
        assert!(verify(&connection, FLIGHT_SCHEMA).is_err());
    }

    #[test]
    fn intent_schema_enforces_the_policy_step_bound() {
        let connection = migrated(INTENT_SCHEMA);
        let insert = |step: u32| {
            connection.execute(
                "INSERT INTO intents(id,step_mm,digest) VALUES(?1,?2,zeroblob(32))",
                rusqlite::params![[1_u8; 8], step],
            )
        };
        insert(SINGLE_STEP_MM_MAX).expect("policy limit");
        assert!(insert(SINGLE_STEP_MM_MAX.checked_add(1).expect("successor")).is_err());
    }
}
