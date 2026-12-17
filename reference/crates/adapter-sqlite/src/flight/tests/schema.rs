//! Migration ledger, identity and interrupted-initialization recovery.

use demo_core::SINGLE_STEP_MM_MAX;
use rusqlite::Connection;
use sha2::{Digest as _, Sha256};

use crate::schema::{
    DatabaseKind, FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS, INTENT_APPLICATION_ID,
    INTENT_MIGRATIONS, InitMode, MIGRATION_LEDGER, Migrator, identity, initialize, inventory,
    latest, prepare, verify,
};

/// Synthetic first migration: exercises the generic multi-step loop without
/// carrying retired product history.
const SYNTHETIC_FIRST: &str = "CREATE TABLE synthetic_first(id INTEGER PRIMARY KEY) STRICT;";
/// Synthetic second migration.
const SYNTHETIC_SECOND: &str = "CREATE TABLE synthetic_second(id INTEGER PRIMARY KEY) STRICT;";
/// Two-step synthetic migration list used by the upgrade and adoption tests.
const SYNTHETIC_MIGRATIONS: &[(i64, &str)] = &[(1, SYNTHETIC_FIRST), (2, SYNTHETIC_SECOND)];
/// Application id owned by the synthetic migration set.
const SYNTHETIC_APPLICATION_ID: i64 = 7;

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

fn ledger_rows(connection: &Connection) -> Vec<(i64, Vec<u8>)> {
    let mut statement = connection
        .prepare("SELECT version,checksum FROM schema_migrations ORDER BY version")
        .expect("ledger query");
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .expect("ledger rows");
    rows.collect::<Result<Vec<_>, _>>().expect("ledger rows")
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

/// `[STOR-07]` A trigger and a table may share one name without hiding each other.
#[test]
fn inventory_keys_objects_by_kind_and_name() {
    let connection = Connection::open_in_memory().expect("memory database");
    connection
        .execute_batch(
            "CREATE TABLE collision(id INTEGER);
             CREATE TRIGGER collision AFTER INSERT ON collision BEGIN SELECT 1; END;",
        )
        .expect("colliding table and trigger");
    let objects = inventory(&connection).expect("inventory");
    let table = objects
        .get(&(String::from("table"), String::from("collision")))
        .expect("table tracked");
    let trigger = objects
        .get(&(String::from("trigger"), String::from("collision")))
        .expect("trigger tracked");
    assert_eq!(table.0, "collision");
    assert!(trigger.1.contains("CREATE TRIGGER"), "{trigger:?}");
    assert_eq!(objects.len(), 2, "both objects are distinct entries");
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
    assert_eq!(latest(FLIGHT_MIGRATIONS), 1);
    let dir = tempfile::tempdir().expect("dir");
    let intent = dir.path().join("intent.db");
    let mut db = Connection::open(&intent).expect("db");
    initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("intent");
    assert_eq!(identity(&db).expect("identity"), (INTENT_APPLICATION_ID, 1));
    let flight = dir.path().join("flight.db");
    let mut db = Connection::open(&flight).expect("db");
    initialize(&mut db, FLIGHT_MIGRATIONS, FLIGHT_APPLICATION_ID, false).expect("flight");
    assert_eq!(identity(&db).expect("identity"), (FLIGHT_APPLICATION_ID, 1));
    let mut db = Connection::open(&intent).expect("db");
    initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true)
        .expect("intent still reopens at v1");
}

#[test]
fn migrator_upgrades_verifies_and_compares_backups() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let mut db = Connection::open(&path).expect("db");
    initialize(&mut db, FLIGHT_MIGRATIONS, FLIGHT_APPLICATION_ID, false).expect("create");
    drop(db);
    let migrator = Migrator::new(DatabaseKind::Flight);
    let status = migrator.inspect(&path).expect("inspect");
    assert_eq!((status.current(), status.target()), (1, 1));
    assert!(!status.pending());
    migrator.upgrade(&path).expect("idempotent upgrade");
    migrator.verify(&path).expect("verify");
    let backup = dir.path().join("backup.db");
    std::fs::copy(&path, &backup).expect("copy");
    migrator
        .verify_backup(&path, &backup)
        .expect("matching backup");
    Connection::open(&backup)
        .expect("db")
        .execute_batch("DROP TRIGGER retain_action;")
        .expect("tamper");
    assert!(migrator.verify_backup(&path, &backup).is_err());
    let intent = dir.path().join("intent.db");
    let mut db = Connection::open(&intent).expect("db");
    initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true).expect("intent");
    assert_eq!(
        Migrator::new(DatabaseKind::Intent)
            .verify(&intent)
            .expect("intent verify")
            .current(),
        1
    );
}

/// The upgrade loop applies each synthetic migration once and pins its checksum.
#[test]
fn multi_step_upgrade_pins_every_ledger_row() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("synthetic.db");
    let mut db = Connection::open(&path).expect("db");
    initialize(
        &mut db,
        SYNTHETIC_MIGRATIONS,
        SYNTHETIC_APPLICATION_ID,
        false,
    )
    .expect("upgrade");
    assert_eq!(
        identity(&db).expect("identity"),
        (SYNTHETIC_APPLICATION_ID, 2)
    );
    let expected: Vec<(i64, Vec<u8>)> = SYNTHETIC_MIGRATIONS
        .iter()
        .map(|&(version, migration)| (version, Sha256::digest(migration.as_bytes()).to_vec()))
        .collect();
    assert_eq!(ledger_rows(&db), expected, "one pinned row per migration");
    initialize(
        &mut db,
        SYNTHETIC_MIGRATIONS,
        SYNTHETIC_APPLICATION_ID,
        false,
    )
    .expect("idempotent");
    assert_eq!(ledger_rows(&db), expected, "no migration is applied twice");
    verify(&db, SYNTHETIC_MIGRATIONS).expect("exact inventory");
}

#[test]
fn ledger_rejects_changed_or_unknown_versions() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("journal.db");
    let mut db = Connection::open(&path).expect("db");
    initialize(
        &mut db,
        SYNTHETIC_MIGRATIONS,
        SYNTHETIC_APPLICATION_ID,
        false,
    )
    .expect("create");
    initialize(
        &mut db,
        SYNTHETIC_MIGRATIONS,
        SYNTHETIC_APPLICATION_ID,
        false,
    )
    .expect("reopen");
    db.execute_batch(
        "DROP TRIGGER immutable_migration;
         UPDATE schema_migrations SET checksum=zeroblob(32) WHERE version=2;",
    )
    .expect("tamper");
    assert!(
        initialize(
            &mut db,
            SYNTHETIC_MIGRATIONS,
            SYNTHETIC_APPLICATION_ID,
            false
        )
        .is_err()
    );
    let future = dir.path().join("future.db");
    let mut db = Connection::open(&future).expect("db");
    initialize(
        &mut db,
        SYNTHETIC_MIGRATIONS,
        SYNTHETIC_APPLICATION_ID,
        false,
    )
    .expect("create");
    db.execute_batch("INSERT INTO schema_migrations(version,checksum) VALUES(3,zeroblob(32));")
        .expect("future");
    assert!(
        initialize(
            &mut db,
            SYNTHETIC_MIGRATIONS,
            SYNTHETIC_APPLICATION_ID,
            false
        )
        .is_err()
    );
}

/// A crash between the ledger commit and the identity pragmas used to brick
/// the database: `(0,0)` identity with objects present was permanently rejected.
#[test]
fn interrupted_initialization_states_are_adopted_not_bricked() {
    let dir = tempfile::tempdir().expect("dir");
    for (label, migrations_applied, application_id, user_version) in [
        ("ledger-only", 0, 0, 0),
        ("first-migration", 1, 0, 0),
        ("all-migrations", 2, 0, 0),
        ("application-id-only", 2, SYNTHETIC_APPLICATION_ID, 0),
    ] {
        let path = dir.path().join(format!("{label}.db"));
        let connection = Connection::open(&path).expect("db");
        connection.execute_batch(MIGRATION_LEDGER).expect("ledger");
        for &(version, migration) in SYNTHETIC_MIGRATIONS.iter().take(migrations_applied) {
            connection.execute_batch(migration).expect("migration");
            connection
                .execute(
                    "INSERT INTO schema_migrations(version,checksum) VALUES(?1,?2)",
                    rusqlite::params![version, Sha256::digest(migration.as_bytes()).to_vec()],
                )
                .expect("ledger row");
        }
        connection
            .pragma_update(None, "application_id", application_id)
            .expect("application id");
        connection
            .pragma_update(None, "user_version", user_version)
            .expect("user version");
        drop(connection);
        let mut db = Connection::open(&path).expect("reopen");
        initialize(
            &mut db,
            SYNTHETIC_MIGRATIONS,
            SYNTHETIC_APPLICATION_ID,
            false,
        )
        .expect(label);
        assert_eq!(
            identity(&db).expect("identity"),
            (SYNTHETIC_APPLICATION_ID, 2),
            "{label}"
        );
    }
}

/// Adoption is limited to this adapter's exact ledger prefix and inventory.
#[test]
fn interrupted_initialization_rejects_foreign_objects() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("foreign.db");
    let connection = Connection::open(&path).expect("db");
    connection.execute_batch(MIGRATION_LEDGER).expect("ledger");
    connection
        .execute_batch("CREATE TABLE other(id INTEGER);")
        .expect("foreign");
    drop(connection);
    let db = Connection::open(&path).expect("reopen");
    assert!(
        prepare(
            &db,
            SYNTHETIC_MIGRATIONS,
            SYNTHETIC_APPLICATION_ID,
            false,
            InitMode::Upgrade,
        )
        .is_err()
    );
}
