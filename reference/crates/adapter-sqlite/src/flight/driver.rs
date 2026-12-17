//! Verified schema, durability settings and append-only session access.

use std::path::Path;

use demo_core::MonotonicNanos;
use demo_ports::Error;
use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior, params};

use crate::error::{ALREADY_SEALED, INVALID, UNANCHORED, UNSEALED, WITNESS_BEHIND, storage};
use crate::schema::{self, DatabaseKind, FLIGHT_APPLICATION_ID, FLIGHT_MIGRATIONS, InitMode};

use super::audit::{self, AuditKey};
use super::codec::{FlightAction, decode_action, encode_action};
use super::witness::CheckpointWitness;

/// Record the fixed bounds of a new flight session.
const SESSION_INSERT: &str = include_str!("../../sql/flight_session_insert.sql");
/// Append one encoded flight action.
pub(super) const ACTION_INSERT: &str = include_str!("../../sql/flight_action_insert.sql");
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
    witness: Option<Box<dyn CheckpointWitness>>,
}

impl FlightLog {
    /// Create a new journal without an external witness.
    ///
    /// Existing databases are never reused or truncated. Checkpoints are verified
    /// only against their local HMAC; see [`FlightLog::create_with_witness`] for
    /// external anchoring.
    ///
    /// # Errors
    ///
    /// Rejects an existing, incompatible or inaccessible database.
    pub fn create(path: &Path, config: FlightConfig) -> Result<Self, Error> {
        Self::create_inner(path, config, None)
    }

    /// Create a new journal that anchors periodic and terminal checkpoints.
    ///
    /// # Errors
    ///
    /// Rejects an existing, incompatible or inaccessible database.
    pub fn create_with_witness<W>(
        path: &Path,
        config: FlightConfig,
        witness: W,
    ) -> Result<Self, Error>
    where
        W: CheckpointWitness + 'static,
    {
        Self::create_inner(path, config, Some(Box::new(witness)))
    }

    /// Schema initialization, the session row and its identity pragmas commit together.
    fn create_inner(
        path: &Path,
        config: FlightConfig,
        witness: Option<Box<dyn CheckpointWitness>>,
    ) -> Result<Self, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        schema::prepare(
            &connection,
            FLIGHT_MIGRATIONS,
            FLIGHT_APPLICATION_ID,
            false,
            InitMode::Create,
        )?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        schema::migrate(&tx, FLIGHT_MIGRATIONS, FLIGHT_APPLICATION_ID)?;
        tx.execute(
            SESSION_INSERT,
            params![
                wide(u64::from(config.active_slots_max)),
                wide(config.watchdog_lease_ns_max),
                wide(config.armed_at.as_u64())
            ],
        )
        .map_err(|err| storage(&err))?;
        tx.commit().map_err(|err| storage(&err))?;
        schema::complete(&connection, FLIGHT_MIGRATIONS, FLIGHT_APPLICATION_ID)?;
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
    /// When the log has a witness, a periodic checkpoint is anchored after the
    /// transaction commits. An anchoring failure returns [`UNANCHORED`]: the
    /// checkpoint is committed and must be reconciled before retrying.
    ///
    /// # Errors
    ///
    /// Returns a classified [`Error`] if the journal is sealed or storage fails.
    pub fn append(&mut self, action: FlightAction, key: &AuditKey) -> Result<(), Error> {
        let payload = encode_action(action);
        let checkpoint = {
            let tx = self
                .connection
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(|err| storage(&err))?;
            let genesis = genesis(read_config(&tx)?);
            tx.execute(ACTION_INSERT, [payload.as_slice()])
                .map_err(|err| terminal(&err))?;
            let sequence = tx.last_insert_rowid();
            let checkpoint = audit::append_action(&tx, sequence, &payload, &genesis, key)?;
            tx.commit().map_err(|err| storage(&err))?;
            checkpoint
        };
        match checkpoint {
            Some(checkpoint) => anchor(&mut self.witness, &checkpoint),
            None => Ok(()),
        }
    }

    /// Seal the session with its canonical final state. Only one seal is possible.
    ///
    /// The terminal checkpoint is appended before the seal row and anchored after
    /// the transaction commits. An anchoring failure returns [`UNANCHORED`]: the
    /// checkpoint is already committed and must be reconciled with the witness.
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
            let genesis = genesis(read_config(&tx)?);
            if read_sealed(&tx)?.is_some() {
                return Err(ALREADY_SEALED);
            }
            let checkpoint = audit::append_seal(&tx, state, &genesis, key)?;
            tx.execute(SEAL_INSERT, [state])
                .map_err(|err| terminal(&err))?;
            tx.commit().map_err(|err| storage(&err))?;
            checkpoint
        };
        anchor(&mut self.witness, &checkpoint)
    }

    /// Verify and read one sealed journal without writing to it.
    ///
    /// The database must already be current; forward migrations belong to
    /// [`Migrator::upgrade`](crate::Migrator::upgrade). No external witness is
    /// consulted: checkpoints are verified only against their local HMACs. See
    /// [`FlightLog::open_with_witness`] for anchoring.
    ///
    /// # Errors
    ///
    /// Rejects incompatible schemas, gaps, malformed actions, a missing seal or
    /// audit chain, and any MAC or checkpoint mismatch.
    pub fn open(path: &Path, key: &AuditKey) -> Result<FlightSession, Error> {
        Self::open_inner(path, key, None)
    }

    /// Verify and read one sealed journal and require the external witness match.
    ///
    /// Every checkpoint MAC and the audit chain are verified first; the witness's
    /// latest record must then equal the newest checkpoint exactly (sequence,
    /// entry hash and MAC). A rolled-back witness returns [`WITNESS_BEHIND`].
    ///
    /// # Errors
    ///
    /// Rejects everything [`FlightLog::open`] rejects, plus any witness divergence.
    pub fn open_with_witness<W: CheckpointWitness>(
        path: &Path,
        key: &AuditKey,
        witness: &W,
    ) -> Result<FlightSession, Error> {
        Self::open_inner(path, key, Some(witness))
    }

    fn open_inner(
        path: &Path,
        key: &AuditKey,
        witness: Option<&dyn CheckpointWitness>,
    ) -> Result<FlightSession, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        schema::prepare_read_only(&connection, false)?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|err| storage(&err))?;
        schema::verify_current(&tx, DatabaseKind::Flight)?;
        let config = read_config(&tx)?;
        let actions = read_actions(&tx)?;
        let sealed_state = read_sealed(&tx)?.ok_or(UNSEALED)?;
        let checkpoints = audit::verify(&tx, &actions, Some(&sealed_state), &genesis(config), key)?;
        if let Some(witness) = witness {
            compare_witness(checkpoints.last().ok_or(INVALID)?, witness)?;
        }
        Ok(FlightSession {
            config,
            actions,
            sealed_state,
        })
    }

    /// Re-anchor authenticated checkpoints that are missing from `witness`.
    ///
    /// Existing witness records are never rewritten. Returns the number of
    /// records appended. A witness that is ahead of the database or diverges
    /// from every checkpoint is rejected; `key` authenticates checkpoint MACs.
    /// The complete audit chain is verified before the witness is touched.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the chain or witness diverges or an append fails.
    pub fn reconcile_witness<W: CheckpointWitness>(
        &mut self,
        witness: &mut W,
        key: &AuditKey,
    ) -> Result<u32, Error> {
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|err| storage(&err))?;
        let checkpoints = verified_checkpoints(&tx, key)?;
        tx.rollback().map_err(|err| storage(&err))?;
        reconcile_checkpoints(&checkpoints, witness)
    }

    /// Reopen an existing journal by path and reconcile its witness after a crash.
    ///
    /// This is the recovery entry point for a process that no longer holds the
    /// original [`FlightLog`]: it opens read-only, verifies the complete audit
    /// chain (entries, checkpoint placement and MACs), and only then appends
    /// missing witness records.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the journal is not current, the chain fails
    /// verification, the witness diverges, or an append fails.
    pub fn reconcile<W: CheckpointWitness>(
        path: &Path,
        witness: &mut W,
        key: &AuditKey,
    ) -> Result<u32, Error> {
        let mut connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        schema::prepare_read_only(&connection, false)?;
        let tx = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|err| storage(&err))?;
        schema::verify_current(&tx, DatabaseKind::Flight)?;
        let checkpoints = verified_checkpoints(&tx, key)?;
        tx.rollback().map_err(|err| storage(&err))?;
        reconcile_checkpoints(&checkpoints, witness)
    }
}

/// Verify the unkeyed audit-chain structure of one flight database ([STOR-07]).
pub(crate) fn verify_links(connection: &Connection) -> Result<(), Error> {
    let actions = read_actions(connection)?;
    let sealed_state = read_sealed(connection)?;
    let root = read_bounds(connection)?.map(genesis);
    audit::verify_links(connection, &actions, sealed_state.as_deref(), root.as_ref())
}

fn verified_checkpoints(
    connection: &Connection,
    key: &AuditKey,
) -> Result<Vec<audit::Checkpoint>, Error> {
    let config = read_config(connection)?;
    let actions = read_actions(connection)?;
    let sealed_state = read_sealed(connection)?;
    audit::verify(
        connection,
        &actions,
        sealed_state.as_deref(),
        &genesis(config),
        key,
    )
}

fn reconcile_checkpoints<W: CheckpointWitness>(
    checkpoints: &[audit::Checkpoint],
    witness: &mut W,
) -> Result<u32, Error> {
    let start = match witness.latest()? {
        None => 0,
        Some(record) => {
            let mut matched = None;
            for (index, checkpoint) in checkpoints.iter().enumerate() {
                if checkpoint.matches(&record)? {
                    matched = Some(index.checked_add(1).ok_or(INVALID)?);
                    break;
                }
            }
            matched.ok_or(INVALID)?
        }
    };
    let mut anchored = 0_u32;
    for checkpoint in checkpoints.iter().skip(start) {
        witness.anchor(checkpoint.sequence, &checkpoint.entry_hash, &checkpoint.mac)?;
        anchored = anchored.checked_add(1).ok_or(INVALID)?;
    }
    Ok(anchored)
}

fn genesis(config: FlightConfig) -> [u8; 32] {
    audit::genesis(
        u64::from(config.active_slots_max()),
        config.watchdog_lease_ns_max(),
        config.armed_at.as_u64(),
    )
}

fn anchor(
    witness: &mut Option<Box<dyn CheckpointWitness>>,
    checkpoint: &audit::Checkpoint,
) -> Result<(), Error> {
    if let Some(witness) = witness.as_mut() {
        witness
            .anchor(checkpoint.sequence, &checkpoint.entry_hash, &checkpoint.mac)
            .map_err(|_| UNANCHORED)?;
    }
    Ok(())
}

fn compare_witness(
    checkpoint: &audit::Checkpoint,
    witness: &dyn CheckpointWitness,
) -> Result<(), Error> {
    let record = witness.latest()?;
    let Some(record) = record else {
        return Err(WITNESS_BEHIND);
    };
    if checkpoint.matches(&record)? {
        return Ok(());
    }
    let sequence = u64::try_from(checkpoint.sequence).map_err(|_| INVALID)?;
    if record.sequence() < sequence {
        Err(WITNESS_BEHIND)
    } else {
        Err(INVALID)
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
    read_bounds(connection)?.ok_or(INVALID)
}

fn read_bounds(connection: &Connection) -> Result<Option<FlightConfig>, Error> {
    let row: Option<(Vec<u8>, Vec<u8>, Vec<u8>)> = connection
        .query_row(SESSION_SELECT, [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .optional()
        .map_err(|err| storage(&err))?;
    let Some((slots, lease, armed)) = row else {
        return Ok(None);
    };
    let slots = u32::try_from(narrow(&slots)?).map_err(|_| INVALID)?;
    FlightConfig::try_new(slots, narrow(&lease)?, MonotonicNanos::new(narrow(&armed)?)).map(Some)
}

fn read_sealed(connection: &Connection) -> Result<Option<Vec<u8>>, Error> {
    connection
        .query_row(SEAL_SELECT, [], |row| row.get(0))
        .optional()
        .map_err(|err| storage(&err))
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
