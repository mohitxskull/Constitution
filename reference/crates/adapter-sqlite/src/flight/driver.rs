//! Verified schema, durability settings and append-only session access.

use std::path::Path;

use demo_core::MonotonicNanos;
use demo_ports::Error;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};

use crate::error::{ALREADY_SEALED, INVALID, UNANCHORED, UNSEALED, storage};
use crate::schema::{self, FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS};

use super::audit::{self, AuditKey};
use super::codec::{FlightAction, decode_action, encode_action};
use super::witness::AuditWitness;

/// Record the fixed bounds of a new flight session.
const SESSION_INSERT: &str = include_str!("../../sql/flight_session_insert.sql");
/// Append one encoded flight action.
const ACTION_INSERT: &str = include_str!("../../sql/flight_action_insert.sql");
/// Seal a session with its canonical final state.
const SEAL_INSERT: &str = include_str!("../../sql/flight_seal_insert.sql");
/// Read the sealed canonical state.
const SEAL_SELECT: &str = include_str!("../../sql/flight_seal_select.sql");
/// Read the fixed session bounds.
const SESSION_SELECT: &str = include_str!("../../sql/flight_session_select.sql");
/// Read actions in durable sequence order.
const ACTION_SELECT: &str = include_str!("../../sql/flight_action_select.sql");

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
pub struct FlightLog {
    pub(super) connection: Connection,
    witness: Option<AuditWitness>,
}

impl FlightLog {
    /// Create a new journal without an external witness.
    ///
    /// Existing databases are never reused or truncated. The sealed checkpoint is
    /// verified only against its local HMAC; see [`FlightLog::create_with_witness`]
    /// for external anchoring.
    ///
    /// # Errors
    ///
    /// Rejects an existing, incompatible or inaccessible database.
    pub fn create(path: &Path, config: FlightConfig) -> Result<Self, Error> {
        Self::create_inner(path, config, None)
    }

    /// Create a new journal that anchors its checkpoint in `witness` on seal.
    ///
    /// # Errors
    ///
    /// Rejects an existing, incompatible or inaccessible database.
    pub fn create_with_witness(
        path: &Path,
        config: FlightConfig,
        witness: AuditWitness,
    ) -> Result<Self, Error> {
        Self::create_inner(path, config, Some(witness))
    }

    fn create_inner(
        path: &Path,
        config: FlightConfig,
        witness: Option<AuditWitness>,
    ) -> Result<Self, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        if schema::identity(&connection)? != (0, 0) {
            return Err(INVALID);
        }
        schema::initialize(
            &mut connection,
            FLIGHT_MIGRATIONS,
            FLIGHT_APPLICATION_ID,
            false,
        )?;
        connection
            .execute(
                SESSION_INSERT,
                params![
                    wide(u64::from(config.active_slots_max)),
                    wide(config.watchdog_lease_ns_max),
                    wide(config.armed_at.as_u64())
                ],
            )
            .map_err(|err| storage(&err))?;
        Ok(Self {
            connection,
            witness,
        })
    }

    /// Consume the log and close its database connection.
    ///
    /// `Drop` remains the fail-safe fallback but cannot report a close error.
    ///
    /// # Errors
    ///
    /// Returns the storage [`Error`] if `SQLite` fails to close the connection.
    pub fn close(self) -> Result<(), Error> {
        let Self {
            connection,
            witness,
        } = self;
        drop(witness);
        connection.close().map_err(|(_, err)| storage(&err))
    }

    /// Append one action durably. Appends after the seal are rejected by schema.
    ///
    /// # Errors
    ///
    /// Returns a classified [`Error`] if the journal is sealed or storage fails.
    pub fn append(&mut self, action: FlightAction, key: &AuditKey) -> Result<(), Error> {
        let payload = encode_action(action);
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        tx.execute(ACTION_INSERT, [payload.as_slice()])
            .map_err(|err| terminal(&err))?;
        let sequence = tx.last_insert_rowid();
        audit::append_action(&tx, sequence, &payload, key)?;
        tx.commit().map_err(|err| storage(&err))
    }

    /// Seal the session with its canonical final state. Only one seal is possible.
    ///
    /// When the log was created with a witness, the committed checkpoint is anchored
    /// afterwards. An anchoring failure returns [`UNANCHORED`]: the checkpoint is
    /// already committed and must be reconciled with the witness before retrying.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if already sealed, the state is empty/oversized, or the
    /// checkpoint committed but could not be anchored.
    pub fn seal(&mut self, state: &[u8], key: &AuditKey) -> Result<(), Error> {
        let length = i64::try_from(state.len()).map_err(|_| INVALID)?;
        if !(15..=i64::from(u32::MAX)).contains(&length) {
            return Err(INVALID);
        }
        let checkpoint = {
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|err| storage(&err))?;
            tx.execute(SEAL_INSERT, [state])
                .map_err(|err| terminal(&err))?;
            let checkpoint = audit::append_seal(&tx, state, key)?;
            tx.commit().map_err(|err| storage(&err))?;
            checkpoint
        };
        if let Some(witness) = self.witness.as_mut() {
            witness
                .anchor(checkpoint.sequence, &checkpoint.entry_hash, &checkpoint.mac)
                .map_err(|_| UNANCHORED)?;
        }
        Ok(())
    }

    /// Verify and read one sealed journal, applying forward migrations first.
    ///
    /// No external witness is consulted: the checkpoint is verified only against its
    /// local HMAC. See [`FlightLog::open_with_witness`] for external anchoring.
    ///
    /// # Errors
    ///
    /// Rejects incompatible schemas, gaps, malformed actions, a missing seal or
    /// audit chain, and any MAC or checkpoint mismatch.
    pub fn open(path: &Path, key: &AuditKey) -> Result<FlightSession, Error> {
        Self::open_inner(path, key, None)
    }

    /// Verify and read one sealed journal and require the external witness to match.
    ///
    /// The witness's latest record must equal the database checkpoint exactly
    /// (sequence, entry hash and MAC). Missing, rolled-back, ahead or mismatched
    /// witnesses are rejected.
    ///
    /// # Errors
    ///
    /// Rejects everything [`FlightLog::open`] rejects, plus any witness divergence.
    pub fn open_with_witness(
        path: &Path,
        key: &AuditKey,
        witness: &AuditWitness,
    ) -> Result<FlightSession, Error> {
        Self::open_inner(path, key, Some(witness))
    }

    fn open_inner(
        path: &Path,
        key: &AuditKey,
        witness: Option<&AuditWitness>,
    ) -> Result<FlightSession, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        schema::initialize(
            &mut connection,
            FLIGHT_MIGRATIONS,
            FLIGHT_APPLICATION_ID,
            false,
        )?;
        connection
            .pragma_update(None, "query_only", true)
            .map_err(|err| storage(&err))?;
        let config = read_config(&connection)?;
        let actions = read_actions(&connection)?;
        let sealed_state: Option<Vec<u8>> = connection
            .query_row(SEAL_SELECT, [], |row| row.get(0))
            .optional()
            .map_err(|err| storage(&err))?;
        let sealed_state = sealed_state.ok_or(UNSEALED)?;
        let checkpoint = audit::verify(&connection, &actions, &sealed_state, key)?;
        if let Some(witness) = witness {
            let record = witness.latest()?.ok_or(INVALID)?;
            if !checkpoint.matches(&record)? {
                return Err(INVALID);
            }
        }
        Ok(FlightSession {
            config,
            actions,
            sealed_state,
        })
    }
}

fn terminal(err: &rusqlite::Error) -> Error {
    if err.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation) {
        ALREADY_SEALED
    } else {
        storage(err)
    }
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
        .query_row(SESSION_SELECT, [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .map_err(|err| storage(&err))?
        .ok_or(INVALID)?;
    let slots = u32::try_from(narrow(&slots)?).map_err(|_| INVALID)?;
    FlightConfig::try_new(slots, narrow(&lease)?, MonotonicNanos::new(narrow(&armed)?))
}

fn read_actions(connection: &Connection) -> Result<Vec<FlightAction>, Error> {
    let mut statement = connection
        .prepare(ACTION_SELECT)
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
