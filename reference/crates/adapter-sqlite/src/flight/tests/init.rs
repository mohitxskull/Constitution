//! Database initialization boundaries: offline migration and read-only opens.

use rusqlite::Connection;

use crate::schema::{
    FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS, INTENT_APPLICATION_ID, INTENT_MIGRATIONS,
    MIGRATION_LEDGER,
};

use super::super::FlightLog;
use super::support::{key, sealed};

/// `[STOR-05]` A read never completes an interrupted initialization; only the
/// offline migrator adopts and finishes it.
#[test]
fn read_never_completes_an_interrupted_initialization() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    {
        let connection = Connection::open(&path).expect("db");
        connection.execute_batch(MIGRATION_LEDGER).expect("ledger");
    }
    assert!(FlightLog::open(&path, &key()).is_err(), "incomplete schema");
    let connection = Connection::open(&path).expect("db");
    let version: i64 = connection
        .pragma_query_one(None, "user_version")
        .expect("version");
    assert_eq!(version, 0, "a read never migrates");
    let tables: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name IN ('session','audit','checkpoint')",
            [],
            |row| row.get(0),
        )
        .expect("objects");
    assert_eq!(tables, 0, "a read never creates schema objects");
    drop(connection);
    // Forward migration belongs to the offline migrator, never to a read.
    let mut connection = Connection::open(&path).expect("db");
    crate::schema::initialize(
        &mut connection,
        FLIGHT_MIGRATIONS,
        FLIGHT_APPLICATION_ID,
        false,
    )
    .expect("offline upgrade");
    let version: i64 = connection
        .pragma_query_one(None, "user_version")
        .expect("version");
    assert_eq!(version, 1, "latest migration applied");
    assert_eq!(FLIGHT_MIGRATIONS.len(), 1);
    drop(connection);
    // The intent database keeps its own v1 identity.
    let intent = dir.path().join("intent.db");
    let mut db = Connection::open(&intent).expect("db");
    crate::schema::initialize(&mut db, INTENT_MIGRATIONS, INTENT_APPLICATION_ID, true)
        .expect("intent");
    assert_eq!(
        crate::schema::identity(&db).expect("identity"),
        (INTENT_APPLICATION_ID, 1)
    );
}

/// `[STOR-04]` A successful read-only open leaves the database bytes untouched.
#[test]
fn read_only_open_does_not_mutate_the_database() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = sealed(&path);
    let before = std::fs::read(&path).expect("read database");
    FlightLog::open(&path, &key).expect("open");
    assert_eq!(std::fs::read(&path).expect("read database"), before);
}
