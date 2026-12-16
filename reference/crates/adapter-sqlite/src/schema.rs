//! Single owner of embedded schema artifacts, versions and verified pragma values.

use std::collections::BTreeMap;
use std::time::Duration;

use demo_ports::Error;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};

use crate::error::{INVALID, storage};

/// Migration ledger, applied idempotently before any versioned migration.
pub(super) const MIGRATION_LEDGER: &str = include_str!("../migrations/ledger.sql");
/// Intent journal schema, loaded from its native SQL artifact.
pub(super) const INTENT_SCHEMA: &str = include_str!("../migrations/intent_0001_initial.sql");
/// Flight journal schema, loaded from its native SQL artifact.
pub(super) const FLIGHT_SCHEMA: &str = include_str!("../migrations/flight_0001_initial.sql");
/// Flight audit chain, loaded from its native SQL artifact.
pub(super) const FLIGHT_AUDIT: &str = include_str!("../migrations/flight_0002_audit.sql");
/// Ordered migrations for the intent journal.
pub(super) const INTENT_MIGRATIONS: &[(i64, &str)] = &[(1, INTENT_SCHEMA)];
/// Ordered migrations for the flight journal.
pub(super) const FLIGHT_MIGRATIONS: &[(i64, &str)] = &[(1, FLIGHT_SCHEMA), (2, FLIGHT_AUDIT)];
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
/// Count of objects in `sqlite_schema`, used to reject foreign databases.
const SCHEMA_OBJECT_COUNT: &str = include_str!("../sql/schema_object_count.sql");
/// Stored checksum for one applied migration.
const MIGRATION_CHECKSUM: &str = include_str!("../sql/schema_migration_checksum.sql");
/// Record one applied migration checksum.
const MIGRATION_RECORD: &str = include_str!("../sql/schema_migration_record.sql");
/// Highest applied migration version.
const MIGRATION_LATEST: &str = include_str!("../sql/schema_migration_latest.sql");
/// Normalized object inventory of the live schema.
const SCHEMA_OBJECT_INVENTORY: &str = include_str!("../sql/schema_object_inventory.sql");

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

/// Highest migration version declared for one database.
pub(super) fn latest(migrations: &[(i64, &str)]) -> i64 {
    migrations
        .iter()
        .map(|(version, _)| *version)
        .max()
        .unwrap_or(0)
}

/// Initialize a new database from `migrations`, upgrade an older one, or verify it.
///
/// # Errors
///
/// Rejects foreign databases, future versions, failed durability settings or schema drift.
pub(super) fn initialize(
    connection: &mut Connection,
    migrations: &[(i64, &str)],
    application_id: i64,
    recursive_triggers: bool,
) -> Result<(), Error> {
    let expected = latest(migrations);
    let initial = identity(connection)?;
    if initial == (0, 0) {
        let objects: i64 = connection
            .query_row(SCHEMA_OBJECT_COUNT, [], |row| row.get(0))
            .map_err(|err| storage(&err))?;
        if objects != 0 {
            return Err(INVALID);
        }
    } else if initial.0 != application_id || initial.1 < 1 || initial.1 > expected {
        return Err(INVALID);
    }
    configure(connection, recursive_triggers)?;
    connection
        .execute_batch(MIGRATION_LEDGER)
        .map_err(|err| storage(&err))?;
    for &(version, migration) in migrations {
        let checksum = Sha256::digest(migration.as_bytes()).to_vec();
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        let stored: Option<Vec<u8>> = tx
            .query_row(MIGRATION_CHECKSUM, [version], |row| row.get(0))
            .optional()
            .map_err(|err| storage(&err))?;
        match stored {
            Some(existing) if existing == checksum => {}
            Some(_) => return Err(INVALID),
            None => {
                tx.execute_batch(migration).map_err(|err| storage(&err))?;
                tx.execute(MIGRATION_RECORD, params![version, checksum])
                    .map_err(|err| storage(&err))?;
            }
        }
        tx.commit().map_err(|err| storage(&err))?;
    }
    let applied: i64 = connection
        .query_row(MIGRATION_LATEST, [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    if applied != expected {
        return Err(INVALID);
    }
    if identity(connection)? != (application_id, expected) {
        connection
            .pragma_update(None, "application_id", application_id)
            .map_err(|err| storage(&err))?;
        connection
            .pragma_update(None, "user_version", expected)
            .map_err(|err| storage(&err))?;
    }
    if identity(connection)? != (application_id, expected) {
        return Err(INVALID);
    }
    verify(connection, migrations)
}

fn configure(connection: &Connection, recursive_triggers: bool) -> Result<(), Error> {
    connection
        .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
        .map_err(|err| storage(&err))?;
    connection
        .pragma_update(None, "journal_mode", "WAL")
        .map_err(|err| storage(&err))?;
    let mode: String = connection
        .pragma_query_one(None, "journal_mode")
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
pub(super) fn verify(connection: &Connection, migrations: &[(i64, &str)]) -> Result<(), Error> {
    let expected = Connection::open_in_memory().map_err(|err| storage(&err))?;
    expected
        .execute_batch(MIGRATION_LEDGER)
        .map_err(|err| storage(&err))?;
    for &(_, migration) in migrations {
        expected
            .execute_batch(migration)
            .map_err(|err| storage(&err))?;
    }
    if inventory(&expected)? != inventory(connection)? {
        return Err(INVALID);
    }
    Ok(())
}

fn inventory(connection: &Connection) -> Result<BTreeMap<String, (String, String, String)>, Error> {
    let mut statement = connection
        .prepare(SCHEMA_OBJECT_INVENTORY)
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

    use super::{
        FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS, INTENT_APPLICATION_ID, INTENT_MIGRATIONS,
        MIGRATION_LEDGER, initialize, latest, verify,
    };

    fn migrated(migrations: &[(i64, &str)]) -> Connection {
        let connection = Connection::open_in_memory().expect("memory");
        connection
            .execute_batch(MIGRATION_LEDGER)
            .expect("ledger applies");
        for &(_, migration) in migrations {
            connection
                .execute_batch(migration)
                .expect("migration applies");
        }
        connection
    }

    #[test]
    fn migration_inventory_accepts_exact_schema() {
        for migrations in [INTENT_MIGRATIONS, FLIGHT_MIGRATIONS] {
            let connection = migrated(migrations);
            verify(&connection, migrations).expect("exact schema");
        }
    }

    #[test]
    fn migration_inventory_rejects_dropped_or_extra_objects() {
        let connection = migrated(INTENT_MIGRATIONS);
        connection
            .execute_batch("DROP TRIGGER retain_intent;")
            .expect("drop");
        assert!(verify(&connection, INTENT_MIGRATIONS).is_err());
        let connection = migrated(FLIGHT_MIGRATIONS);
        connection
            .execute_batch("CREATE INDEX extra ON actions(sequence);")
            .expect("extra");
        assert!(verify(&connection, FLIGHT_MIGRATIONS).is_err());
    }

    #[test]
    fn intent_schema_enforces_the_policy_step_bound() {
        let connection = migrated(INTENT_MIGRATIONS);
        let insert = |step: u32| {
            connection.execute(
                "INSERT INTO intents(id,step_mm,digest) VALUES(?1,?2,zeroblob(32))",
                rusqlite::params![[1_u8; 8], step],
            )
        };
        insert(SINGLE_STEP_MM_MAX).expect("policy limit");
        assert!(insert(SINGLE_STEP_MM_MAX.checked_add(1).expect("successor")).is_err());
    }

    #[test]
    fn intent_and_flight_versions_are_independent() {
        assert_eq!(latest(INTENT_MIGRATIONS), 1);
        assert_eq!(latest(FLIGHT_MIGRATIONS), 2);
        let dir = tempfile::tempdir().expect("dir");
        let intent = dir.path().join("intent.db");
        let mut db = Connection::open(&intent).expect("db");
        initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("intent");
        assert_eq!(
            super::identity(&db).expect("identity"),
            (INTENT_APPLICATION_ID, 1)
        );
        let flight = dir.path().join("flight.db");
        let mut db = Connection::open(&flight).expect("db");
        initialize(&mut db, FLIGHT_MIGRATIONS, FLIGHT_APPLICATION_ID, false).expect("flight");
        assert_eq!(
            super::identity(&db).expect("identity"),
            (FLIGHT_APPLICATION_ID, 2)
        );
        let mut db = Connection::open(&intent).expect("db");
        initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true)
            .expect("intent still reopens at v1");
    }

    #[test]
    fn ledger_rejects_changed_or_unknown_versions() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("journal.db");
        let mut db = Connection::open(&path).expect("db");
        initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("create");
        initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("reopen");
        db.execute_batch(
            "DROP TRIGGER immutable_migration;
             UPDATE schema_migrations SET checksum=zeroblob(32);",
        )
        .expect("tamper");
        assert!(initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).is_err());
        let future = dir.path().join("future.db");
        let mut db = Connection::open(&future).expect("db");
        initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("create");
        db.execute_batch("INSERT INTO schema_migrations(version,checksum) VALUES(2,zeroblob(32));")
            .expect("future");
        assert!(initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).is_err());
    }
}
