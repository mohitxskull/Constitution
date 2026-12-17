//! Single owner of embedded schema artifacts, versions and verified pragma values.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use demo_ports::Error;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest as _, Sha256};

use crate::error::{INVALID, storage};
use crate::flight::{AuditKey, FlightLog};

/// Migration ledger, applied idempotently before any versioned migration.
pub(super) const MIGRATION_LEDGER: &str = include_str!("../migrations/ledger.sql");
/// Intent journal schema, loaded from its native SQL artifact.
pub(super) const INTENT_SCHEMA: &str = include_str!("../migrations/intent_0001_initial.sql");
/// Flight journal schema, loaded from its native SQL artifact.
pub(super) const FLIGHT_SCHEMA: &str = include_str!("../migrations/flight_0001_initial.sql");
/// Ordered migrations for the intent journal.
pub(super) const INTENT_MIGRATIONS: &[(i64, &str)] = &[(1, INTENT_SCHEMA)];
/// Ordered migrations for the flight journal.
pub(super) const FLIGHT_MIGRATIONS: &[(i64, &str)] = &[(1, FLIGHT_SCHEMA)];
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
/// Every recorded migration in version order.
const MIGRATION_ALL: &str = include_str!("../sql/schema_migration_all.sql");
/// Presence of the migration ledger table.
const LEDGER_EXISTS: &str = include_str!("../sql/schema_ledger_exists.sql");
/// Normalized object inventory of the live schema.
const SCHEMA_OBJECT_INVENTORY: &str = include_str!("../sql/schema_object_inventory.sql");
/// Full-page integrity scan for a backup pair.
const INTEGRITY_CHECK: &str = include_str!("../sql/schema_integrity_check.sql");
/// Foreign-key consistency scan for a backup pair.
const FOREIGN_KEY_CHECK: &str = include_str!("../sql/schema_foreign_key_check.sql");

/// Whether initialization may adopt an existing database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InitMode {
    /// Require an empty database with no identity or schema objects.
    Create,
    /// Accept this adapter's current, older or interrupted database.
    Upgrade,
}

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

/// Apply the bounded lock wait before any statement can contend for a lock.
pub(super) fn tune(connection: &Connection) -> Result<(), Error> {
    connection
        .busy_timeout(Duration::from_millis(BUSY_TIMEOUT_MS))
        .map_err(|err| storage(&err))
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
    prepare(
        connection,
        migrations,
        application_id,
        recursive_triggers,
        InitMode::Upgrade,
    )?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|err| storage(&err))?;
    migrate(&tx, migrations, application_id)?;
    tx.commit().map_err(|err| storage(&err))?;
    complete(connection, migrations, application_id)
}

/// Validate the database identity and configure durability before migrating.
///
/// A database left half-initialized by an older non-atomic writer is adopted
/// only when its recorded ledger prefix and object inventory match this
/// adapter exactly; anything else stays rejected.
pub(super) fn prepare(
    connection: &Connection,
    migrations: &[(i64, &str)],
    application_id: i64,
    recursive_triggers: bool,
    mode: InitMode,
) -> Result<(), Error> {
    tune(connection)?;
    let expected = latest(migrations);
    let (application, version) = identity(connection)?;
    let current = application == application_id && (1..=expected).contains(&version);
    match mode {
        InitMode::Create => {
            if (application, version) != (0, 0) {
                return Err(INVALID);
            }
            require_empty(connection)?;
        }
        InitMode::Upgrade => {
            let fresh = (application, version) == (0, 0) && object_count(connection)? == 0;
            if !fresh && !current && !interrupted(connection, migrations, application_id)? {
                return Err(INVALID);
            }
        }
    }
    configure(connection, recursive_triggers, true)
}

/// Configure and verify durability on a connection that must not write.
pub(super) fn prepare_read_only(
    connection: &Connection,
    recursive_triggers: bool,
) -> Result<(), Error> {
    configure(connection, recursive_triggers, false)
}

/// Apply the ledger, pending migrations and identity pragmas inside one transaction.
///
/// Callers own the `BEGIN IMMEDIATE` boundary so a session row can commit with
/// the schema that admits it.
pub(super) fn migrate(
    tx: &rusqlite::Transaction<'_>,
    migrations: &[(i64, &str)],
    application_id: i64,
) -> Result<(), Error> {
    let expected = latest(migrations);
    tx.execute_batch(MIGRATION_LEDGER)
        .map_err(|err| storage(&err))?;
    for &(version, migration) in migrations {
        let checksum = Sha256::digest(migration.as_bytes()).to_vec();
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
    }
    let applied: i64 = tx
        .query_row(MIGRATION_LATEST, [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    if applied != expected {
        return Err(INVALID);
    }
    tx.pragma_update(None, "application_id", application_id)
        .map_err(|err| storage(&err))?;
    tx.pragma_update(None, "user_version", expected)
        .map_err(|err| storage(&err))?;
    Ok(())
}

/// Verify the committed identity and schema inventory after a migration commit.
pub(super) fn complete(
    connection: &Connection,
    migrations: &[(i64, &str)],
    application_id: i64,
) -> Result<(), Error> {
    if identity(connection)? != (application_id, latest(migrations)) {
        return Err(INVALID);
    }
    verify(connection, migrations)
}

fn object_count(connection: &Connection) -> Result<i64, Error> {
    connection
        .query_row(SCHEMA_OBJECT_COUNT, [], |row| row.get(0))
        .map_err(|err| storage(&err))
}

fn require_empty(connection: &Connection) -> Result<(), Error> {
    if object_count(connection)? != 0 {
        return Err(INVALID);
    }
    Ok(())
}

/// Recognize a database left mid-initialization by an older non-atomic writer.
///
/// Its identity must still be plausible (unset or this adapter's), its recorded
/// ledger rows must be an exact checksum-valid prefix of `migrations`, and its
/// live object inventory must equal that prefix built from scratch. A foreign
/// database with an extra object or a changed checksum is never adopted.
fn interrupted(
    connection: &Connection,
    migrations: &[(i64, &str)],
    application_id: i64,
) -> Result<bool, Error> {
    let (application, version) = identity(connection)?;
    let expected = latest(migrations);
    if application != 0 && application != application_id {
        return Ok(false);
    }
    if version != 0 && !(1..=expected).contains(&version) {
        return Ok(false);
    }
    let ledger: i64 = connection
        .query_row(LEDGER_EXISTS, [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    if ledger == 0 {
        return Ok(false);
    }
    let recorded: Vec<(i64, Vec<u8>)> = {
        let mut statement = connection
            .prepare(MIGRATION_ALL)
            .map_err(|err| storage(&err))?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(|err| storage(&err))?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row.map_err(|err| storage(&err))?);
        }
        entries
    };
    let expected_prefix = Connection::open_in_memory().map_err(|err| storage(&err))?;
    expected_prefix
        .execute_batch(MIGRATION_LEDGER)
        .map_err(|err| storage(&err))?;
    for (index, (version, checksum)) in recorded.iter().enumerate() {
        let Some(&(wanted, migration)) = migrations.get(index) else {
            return Ok(false);
        };
        if *version != wanted || checksum != &Sha256::digest(migration.as_bytes()).to_vec() {
            return Ok(false);
        }
        expected_prefix
            .execute_batch(migration)
            .map_err(|err| storage(&err))?;
    }
    Ok(inventory(&expected_prefix)? == inventory(connection)?)
}

fn configure(
    connection: &Connection,
    recursive_triggers: bool,
    writable: bool,
) -> Result<(), Error> {
    tune(connection)?;
    if writable {
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(|err| storage(&err))?;
    }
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

/// One schema object's owning table and whitespace-normalized SQL.
type NormalizedObject = (String, String);

/// Normalized schema objects keyed by `(kind, name)` so same-named objects never collide.
///
/// `SQLite` keeps tables, indexes and triggers in one `sqlite_schema` namespace per
/// kind, not one global namespace: a trigger may legally share a table's name. The
/// key therefore includes the object kind, and the value keeps the owning table
/// and whitespace-normalized SQL for exact comparison ([STOR-07]).
type ObjectInventory = BTreeMap<(String, String), NormalizedObject>;

pub(super) fn inventory(connection: &Connection) -> Result<ObjectInventory, Error> {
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
        objects.insert((kind, name), (table, normalized));
    }
    Ok(objects)
}

/// Adapter database family owned by one migration set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DatabaseKind {
    /// Intent journal (`intent_0001_initial.sql`).
    Intent,
    /// Flight journal, including its keyed audit chain (`flight_0001`).
    Flight,
}

impl DatabaseKind {
    fn migrations(self) -> &'static [(i64, &'static str)] {
        match self {
            Self::Intent => INTENT_MIGRATIONS,
            Self::Flight => FLIGHT_MIGRATIONS,
        }
    }

    fn application_id(self) -> i64 {
        match self {
            Self::Intent => INTENT_APPLICATION_ID,
            Self::Flight => FLIGHT_APPLICATION_ID,
        }
    }

    fn recursive_triggers(self) -> bool {
        matches!(self, Self::Intent)
    }
}

/// Version state of one adapter database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MigrationStatus {
    current: i64,
    target: i64,
}

impl MigrationStatus {
    /// Version recorded in the database.
    #[must_use]
    pub const fn current(self) -> i64 {
        self.current
    }

    /// Latest version declared by the adapter migration set.
    #[must_use]
    pub const fn target(self) -> i64 {
        self.target
    }

    /// Whether forward migrations remain to be applied.
    #[must_use]
    pub const fn pending(self) -> bool {
        self.current < self.target
    }
}

/// Offline schema migrator and backup verifier owned by the adapter.
///
/// Native SQL, checksums and object inventory stay inside the adapter; `L3`
/// binaries only select a [`DatabaseKind`] and a path.
#[derive(Debug, Clone, Copy)]
pub struct Migrator {
    kind: DatabaseKind,
}

impl Migrator {
    /// Select the adapter database family to operate on.
    #[must_use]
    pub const fn new(kind: DatabaseKind) -> Self {
        Self { kind }
    }

    /// Inspect the recorded and target versions without writing.
    ///
    /// # Errors
    ///
    /// Rejects foreign databases or a version newer than this adapter.
    pub fn inspect(&self, path: &Path) -> Result<MigrationStatus, Error> {
        let connection = read_only(path)?;
        status(&connection, self.kind)
    }

    /// Apply every pending forward migration transactionally, then verify.
    ///
    /// # Errors
    ///
    /// Rejects foreign, corrupt or future databases and any failed migration.
    pub fn upgrade(&self, path: &Path) -> Result<MigrationStatus, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        initialize(
            &mut connection,
            self.kind.migrations(),
            self.kind.application_id(),
            self.kind.recursive_triggers(),
        )?;
        status(&connection, self.kind)
    }

    /// Verify checksums, object inventory and version over a read-only connection.
    ///
    /// # Errors
    ///
    /// Rejects a database that is not current, intact or owned by this adapter.
    pub fn verify(&self, path: &Path) -> Result<MigrationStatus, Error> {
        let connection = read_only(path)?;
        verify_current(&connection, self.kind)
    }

    /// Validate `backup` against `live` without modifying either database.
    ///
    /// Checks both schemas, full-page integrity, foreign keys, the unkeyed
    /// audit-chain links and the object inventory. MAC authenticity needs the
    /// audit key and stays with the keyed verifier ([WIRE-05]).
    ///
    /// # Errors
    ///
    /// Rejects either database if it is not current, intact or structurally
    /// inconsistent, or if their object inventories differ.
    pub fn verify_backup(&self, live: &Path, backup: &Path) -> Result<MigrationStatus, Error> {
        let live = read_only(live)?;
        let backup = read_only(backup)?;
        let status = verify_current(&live, self.kind)?;
        verify_current(&backup, self.kind)?;
        integrity(&live)?;
        integrity(&backup)?;
        if inventory(&live)? != inventory(&backup)? {
            return Err(INVALID);
        }
        if self.kind == DatabaseKind::Flight {
            crate::flight::verify_links(&live)?;
            crate::flight::verify_links(&backup)?;
        }
        Ok(status)
    }

    /// Apply pending forward migrations, then authenticate a recorded audit chain.
    ///
    /// # Errors
    ///
    /// Rejects everything [`Migrator::upgrade`] rejects, plus a flight audit
    /// chain whose entry MACs or checkpoints do not verify under `key`.
    pub fn upgrade_with_key(&self, path: &Path, key: &AuditKey) -> Result<MigrationStatus, Error> {
        let status = self.upgrade(path)?;
        self.authenticate(path, key)?;
        Ok(status)
    }

    /// Verify the schema, then authenticate a recorded audit chain with `key`.
    ///
    /// # Errors
    ///
    /// Rejects everything [`Migrator::verify`] rejects, plus a flight audit
    /// chain whose entry MACs or checkpoints do not verify under `key`.
    pub fn verify_with_key(&self, path: &Path, key: &AuditKey) -> Result<MigrationStatus, Error> {
        let status = self.verify(path)?;
        self.authenticate(path, key)?;
        Ok(status)
    }

    /// Authenticate a present audit chain; a journal with no recorded chain has none.
    fn authenticate(self, path: &Path, key: &AuditKey) -> Result<(), Error> {
        if self.kind != DatabaseKind::Flight {
            return Err(INVALID);
        }
        let present = {
            let connection = read_only(path)?;
            crate::flight::chain_present(&connection)?
        };
        if present {
            FlightLog::open(path, key)?;
        }
        Ok(())
    }
}

fn read_only(path: &Path) -> Result<Connection, Error> {
    let connection = Connection::open_with_flags(
        path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )
    .map_err(|err| storage(&err))?;
    tune(&connection)?;
    Ok(connection)
}

fn status(connection: &Connection, kind: DatabaseKind) -> Result<MigrationStatus, Error> {
    let target = latest(kind.migrations());
    let (application_id, current) = identity(connection)?;
    if application_id == 0 {
        if object_count(connection)? != 0 {
            return Err(INVALID);
        }
    } else if application_id != kind.application_id() {
        return Err(INVALID);
    }
    if current > target {
        return Err(INVALID);
    }
    Ok(MigrationStatus { current, target })
}

/// Verify one database is owned by this adapter, current, checksummed and intact.
pub(super) fn verify_current(
    connection: &Connection,
    kind: DatabaseKind,
) -> Result<MigrationStatus, Error> {
    let status = status(connection, kind)?;
    if status.current() != status.target() {
        return Err(INVALID);
    }
    verify_ledger(connection, kind.migrations(), kind.application_id())?;
    verify(connection, kind.migrations())?;
    Ok(status)
}

fn verify_ledger(
    connection: &Connection,
    migrations: &[(i64, &str)],
    application_id: i64,
) -> Result<(), Error> {
    let expected = latest(migrations);
    if identity(connection)? != (application_id, expected) {
        return Err(INVALID);
    }
    for &(version, migration) in migrations {
        let checksum = Sha256::digest(migration.as_bytes()).to_vec();
        let stored: Option<Vec<u8>> = connection
            .query_row(MIGRATION_CHECKSUM, [version], |row| row.get(0))
            .optional()
            .map_err(|err| storage(&err))?;
        if stored != Some(checksum) {
            return Err(INVALID);
        }
    }
    let applied: i64 = connection
        .query_row(MIGRATION_LATEST, [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    if applied != expected {
        return Err(INVALID);
    }
    Ok(())
}

/// Full-page and foreign-key integrity scan, detecting bit-rot before restore.
fn integrity(connection: &Connection) -> Result<(), Error> {
    let outcome: String = connection
        .query_row(INTEGRITY_CHECK, [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    if outcome != "ok" {
        return Err(INVALID);
    }
    let mut statement = connection
        .prepare(FOREIGN_KEY_CHECK)
        .map_err(|err| storage(&err))?;
    let mut rows = statement.query([]).map_err(|err| storage(&err))?;
    if rows.next().map_err(|err| storage(&err))?.is_some() {
        return Err(INVALID);
    }
    Ok(())
}
