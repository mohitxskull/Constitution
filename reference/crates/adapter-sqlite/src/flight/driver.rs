//! Verified schema, durability settings and append-only session access.

use std::path::Path;

use demo_core::MonotonicNanos;
use demo_ports::Error;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};

use crate::error::{ALREADY_SEALED, INVALID, UNSEALED, storage};

use super::codec::{FlightAction, decode_action, encode_action};

const SCHEMA: &str = "
CREATE TABLE session(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    active_slots BLOB NOT NULL CHECK(length(active_slots)=8),
    lease_ns BLOB NOT NULL CHECK(length(lease_ns)=8),
    armed_at BLOB NOT NULL CHECK(length(armed_at)=8)
) STRICT;
CREATE TABLE actions(
    sequence INTEGER PRIMARY KEY,
    payload BLOB NOT NULL CHECK(length(payload) BETWEEN 9 AND 53)
) STRICT;
CREATE TABLE seal(
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    state BLOB NOT NULL CHECK(length(state) BETWEEN 15 AND 4294967295)
) STRICT;
CREATE TRIGGER immutable_session BEFORE UPDATE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_session BEFORE DELETE ON session BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_action BEFORE UPDATE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_action BEFORE DELETE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER sealed_actions BEFORE INSERT ON actions WHEN EXISTS(SELECT 1 FROM seal)
    BEGIN SELECT RAISE(ABORT,'sealed'); END;
CREATE TRIGGER immutable_seal BEFORE UPDATE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_seal BEFORE DELETE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;
";
const VERSION: &str = "PRAGMA application_id=1146379348;
PRAGMA user_version=1;";

/// Fixed bounds and boot time of one recorded engine session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlightConfig {
    active_slots_max: u32,
    watchdog_lease_ns_max: u64,
    armed_at: MonotonicNanos,
}

impl FlightConfig {
    /// Validate nonzero engine bounds.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if either bound is zero.
    pub const fn try_new(
        active_slots_max: u32,
        watchdog_lease_ns_max: u64,
        armed_at: MonotonicNanos,
    ) -> Result<Self, Error> {
        if active_slots_max == 0 || watchdog_lease_ns_max == 0 {
            return Err(INVALID);
        }
        Ok(Self {
            active_slots_max,
            watchdog_lease_ns_max,
            armed_at,
        })
    }

    /// Pre-allocated command slots in the replayed engine.
    #[must_use]
    pub const fn active_slots_max(self) -> u32 {
        self.active_slots_max
    }

    /// Watchdog lease ceiling in nanoseconds.
    #[must_use]
    pub const fn watchdog_lease_ns_max(self) -> u64 {
        self.watchdog_lease_ns_max
    }

    /// Time at which the engine was armed nominal.
    #[must_use]
    pub const fn armed_at(self) -> MonotonicNanos {
        self.armed_at
    }
}

/// Verified contents of one sealed flight journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlightSession {
    config: FlightConfig,
    actions: Vec<FlightAction>,
    sealed_state: Vec<u8>,
}

impl FlightSession {
    /// Engine bounds and boot time.
    #[must_use]
    pub const fn config(&self) -> FlightConfig {
        self.config
    }

    /// Ordered engine inputs.
    #[must_use]
    pub fn actions(&self) -> &[FlightAction] {
        &self.actions
    }

    /// Canonical state recorded at the end of the session.
    #[must_use]
    pub fn sealed_state(&self) -> &[u8] {
        &self.sealed_state
    }
}

/// Single-writer append-only recorder for one session.
#[derive(Debug)]
pub struct FlightLog(pub(super) Connection);

impl FlightLog {
    /// Create a new journal. Existing databases are never reused or truncated.
    ///
    /// # Errors
    ///
    /// Rejects an existing, incompatible or inaccessible database.
    pub fn create(path: &Path, config: FlightConfig) -> Result<Self, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        configure(&connection)?;
        if identity(&connection)? != (0, 0) {
            return Err(INVALID);
        }
        let objects: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
            .map_err(|err| storage(&err))?;
        if objects != 0 {
            return Err(INVALID);
        }
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        tx.execute_batch(SCHEMA).map_err(|err| storage(&err))?;
        tx.execute_batch(VERSION).map_err(|err| storage(&err))?;
        tx.execute(
            "INSERT INTO session(singleton,active_slots,lease_ns,armed_at) VALUES(1,?1,?2,?3)",
            params![
                wide(u64::from(config.active_slots_max)),
                wide(config.watchdog_lease_ns_max),
                wide(config.armed_at.as_u64())
            ],
        )
        .map_err(|err| storage(&err))?;
        tx.commit().map_err(|err| storage(&err))?;
        verify_schema(&connection)?;
        Ok(Self(connection))
    }

    /// Append one action durably. Appends after the seal are rejected by schema.
    ///
    /// # Errors
    ///
    /// Returns a classified [`Error`] if the journal is sealed or storage fails.
    pub fn append(&mut self, action: FlightAction) -> Result<(), Error> {
        self.0
            .execute(
                "INSERT INTO actions(payload) VALUES(?1)",
                [encode_action(action)],
            )
            .map_err(|err| storage(&err))?;
        Ok(())
    }

    /// Seal the session with its canonical final state. Only one seal is possible.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if already sealed or the state is empty/oversized.
    pub fn seal(&mut self, state: &[u8]) -> Result<(), Error> {
        let length = i64::try_from(state.len()).map_err(|_| INVALID)?;
        if !(15..=i64::from(u32::MAX)).contains(&length) {
            return Err(INVALID);
        }
        self.0
            .execute("INSERT INTO seal(singleton,state) VALUES(1,?1)", [state])
            .map_err(|err| {
                if err.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
                    ALREADY_SEALED
                } else {
                    storage(&err)
                }
            })?;
        Ok(())
    }

    /// Verify and read one sealed journal without modifying it.
    ///
    /// # Errors
    ///
    /// Rejects incompatible schemas, gaps, malformed actions or a missing seal.
    pub fn open(path: &Path) -> Result<FlightSession, Error> {
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        connection
            .pragma_update(None, "query_only", true)
            .map_err(|err| storage(&err))?;
        if identity(&connection)? != (1_146_379_348, 1) {
            return Err(INVALID);
        }
        verify_schema(&connection)?;
        let config = read_config(&connection)?;
        let actions = read_actions(&connection)?;
        let sealed_state: Option<Vec<u8>> = connection
            .query_row("SELECT state FROM seal WHERE singleton=1", [], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|err| storage(&err))?;
        Ok(FlightSession {
            config,
            actions,
            sealed_state: sealed_state.ok_or(UNSEALED)?,
        })
    }
}

fn configure(connection: &Connection) -> Result<(), Error> {
    connection
        .busy_timeout(std::time::Duration::from_millis(500))
        .map_err(|err| storage(&err))?;
    let mode: String = connection
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    connection
        .execute_batch("PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON;")
        .map_err(|err| storage(&err))?;
    if mode != "wal" {
        return Err(INVALID);
    }
    for (name, expected) in [
        ("synchronous", 2_i64),
        ("foreign_keys", 1_i64),
        ("busy_timeout", 500_i64),
    ] {
        if connection
            .pragma_query_one::<i64>(None, name)
            .map_err(|err| storage(&err))?
            != expected
        {
            return Err(INVALID);
        }
    }
    Ok(())
}

fn identity(connection: &Connection) -> Result<(i64, i64), Error> {
    Ok((
        connection
            .pragma_query_one(None, "application_id")
            .map_err(|err| storage(&err))?,
        connection
            .pragma_query_one(None, "user_version")
            .map_err(|err| storage(&err))?,
    ))
}

fn verify_schema(connection: &Connection) -> Result<(), Error> {
    let actual: String = connection
        .query_row(
            "SELECT group_concat(sql || ';', char(10)) FROM
             (SELECT sql FROM sqlite_schema WHERE name NOT LIKE 'sqlite_%' ORDER BY rowid)",
            [],
            |row| row.get(0),
        )
        .map_err(|err| storage(&err))?;
    if actual != SCHEMA.trim() {
        return Err(INVALID);
    }
    Ok(())
}

fn wide(value: u64) -> [u8; 8] {
    value.to_be_bytes()
}

fn narrow(bytes: &[u8]) -> Result<u64, Error> {
    let fixed: [u8; 8] = bytes.try_into().map_err(|_| INVALID)?;
    Ok(u64::from_be_bytes(fixed))
}

fn read_config(connection: &Connection) -> Result<FlightConfig, Error> {
    let (slots, lease, armed): (Vec<u8>, Vec<u8>, Vec<u8>) = connection
        .query_row(
            "SELECT active_slots,lease_ns,armed_at FROM session WHERE singleton=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|err| storage(&err))?
        .ok_or(INVALID)?;
    let slots = u32::try_from(narrow(&slots)?).map_err(|_| INVALID)?;
    FlightConfig::try_new(slots, narrow(&lease)?, MonotonicNanos::new(narrow(&armed)?))
}

fn read_actions(connection: &Connection) -> Result<Vec<FlightAction>, Error> {
    let mut statement = connection
        .prepare("SELECT sequence,payload FROM actions ORDER BY sequence")
        .map_err(|err| storage(&err))?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, Vec<u8>>(1)?))
        })
        .map_err(|err| storage(&err))?;
    let mut actions = Vec::new();
    for (expected, row) in (1_i64..).zip(rows) {
        let (sequence, payload) = row.map_err(|err| storage(&err))?;
        if sequence != expected {
            return Err(INVALID);
        }
        actions.push(decode_action(&payload)?);
    }
    Ok(actions)
}
