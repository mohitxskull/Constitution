//! Keyed tamper-evident audit chain and sealed checkpoint over the flight journal.
//!
//! # Threat Model
//!
//! The database file is attacker-writable but the HMAC key is not. An attacker may
//! rewrite every row and hash link, but cannot produce a checkpoint MAC accepted by
//! [`AuditKey`]. A stolen key or a compromised host defeats this chain; anchoring the
//! checkpoint in an external append-only witness is the remaining `[WIRE-05]` step.

use core::fmt;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use demo_ports::Error;
use hmac::digest::{CtOutput, Output};
use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest as _, Sha256};
use zeroize::Zeroizing;

use crate::error::{INVALID, storage};

use super::codec::{FlightAction, encode_action};
use super::custody::owner_only_regular;
use super::witness::WitnessRecord;

/// Domain separator for audit entries.
pub(super) const ENTRY_DOMAIN: &[u8] = b"constitution/flight/audit/v1\0";
/// Domain separator for sealed checkpoints.
const CHECKPOINT_DOMAIN: &[u8] = b"constitution/flight/checkpoint/v1\0";
/// Width of every hash and MAC in the chain.
const HASH_BYTES: usize = 32;
/// Link value preceding the first audit entry.
const GENESIS: [u8; HASH_BYTES] = [0; HASH_BYTES];
/// Audit appends between periodic keyed checkpoints.
pub(super) const CHECKPOINT_INTERVAL: u64 = 64;

/// Read the newest audit entry.
const AUDIT_TAIL: &str = include_str!("../../sql/flight_audit_tail.sql");
/// Append one audit entry.
const AUDIT_INSERT: &str = include_str!("../../sql/flight_audit_insert.sql");
/// Read the whole audit chain in sequence order.
const AUDIT_SELECT: &str = include_str!("../../sql/flight_audit_select.sql");
/// Append one sealed checkpoint.
const CHECKPOINT_INSERT: &str = include_str!("../../sql/flight_checkpoint_insert.sql");
/// Read all checkpoints in sequence order.
const CHECKPOINT_SELECT: &str = include_str!("../../sql/flight_checkpoint_select.sql");

type HmacSha256 = Hmac<Sha256>;

/// One checkpoint row before MAC authentication.
type RawCheckpoint = (i64, [u8; HASH_BYTES], [u8; HASH_BYTES]);

/// 256-bit HMAC key for the flight audit chain.
///
/// The wrapped bytes zeroize on drop and never appear in `Debug` output. Production
/// custody is external: the composition root loads key material from an HSM, OS
/// keyring or `0600` file and never from `argv` or the environment ([SEC-03],
/// [SEC-05]). [`AuditKey::from_file`] is the sole public constructor.
pub struct AuditKey(Zeroizing<[u8; HASH_BYTES]>);

impl AuditKey {
    /// Load exactly 32 key bytes from an owner-only regular file.
    ///
    /// Rejects symlinks and other non-regular files, any group or other permission
    /// bits on Unix, and files whose length is not exactly 32 bytes. Key bytes are
    /// read into volatile-zeroizing storage, never an ordinary `Vec`.
    ///
    /// Production custody stays external: the path is supplied by the composition
    /// root and key material never comes from `argv` or the environment ([SEC-03],
    /// [SEC-05]).
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the file is missing, unsafe, unreadable or the wrong length.
    pub fn from_file(path: &Path) -> Result<Self, Error> {
        owner_only_regular(path)?;
        let mut file = File::open(path).map_err(|_| INVALID)?;
        let mut bytes = Zeroizing::new([0_u8; HASH_BYTES]);
        file.read_exact(bytes.as_mut_slice()).map_err(|_| INVALID)?;
        let mut extra = Zeroizing::new([0_u8; 1]);
        if file.read(extra.as_mut_slice()).map_err(|_| INVALID)? != 0 {
            return Err(INVALID);
        }
        Ok(Self(bytes))
    }

    /// Wrap 32 bytes of key material for in-crate unit tests.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn from_bytes(bytes: [u8; HASH_BYTES]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    fn tag(&self, parts: &[&[u8]]) -> Result<[u8; HASH_BYTES], Error> {
        let mut mac = HmacSha256::new_from_slice(self.0.as_slice()).map_err(|_| INVALID)?;
        for part in parts {
            mac.update(part);
        }
        Ok(mac.finalize().into_bytes().into())
    }

    fn verify(&self, parts: &[&[u8]], tag: &[u8]) -> Result<(), Error> {
        let mut mac = HmacSha256::new_from_slice(self.0.as_slice()).map_err(|_| INVALID)?;
        for part in parts {
            mac.update(part);
        }
        mac.verify_slice(tag).map_err(|_| INVALID)
    }
}

impl fmt::Debug for AuditKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AuditKey([REDACTED])")
    }
}

/// One persisted audit row.
struct AuditRow {
    sequence: i64,
    prev_hash: Vec<u8>,
    entry_hash: Vec<u8>,
    payload: Vec<u8>,
    mac: Vec<u8>,
}

/// One sealed checkpoint binding the final audit entry.
pub(super) struct Checkpoint {
    pub(super) sequence: i64,
    pub(super) entry_hash: [u8; HASH_BYTES],
    pub(super) mac: [u8; HASH_BYTES],
}

impl Checkpoint {
    /// Constant-time comparison with one external witness record.
    pub(super) fn matches(&self, record: &WitnessRecord) -> Result<bool, Error> {
        let sequence = u64::try_from(self.sequence).map_err(|_| INVALID)?;
        Ok(record.sequence() == sequence
            && digest_eq(&record.entry_hash(), &self.entry_hash)
            && digest_eq(&record.mac(), &self.mac))
    }
}

/// Append the audit entry for one action and bind it to the action sequence.
///
/// Returns the periodic checkpoint when this append lands on
/// [`CHECKPOINT_INTERVAL`].
pub(super) fn append_action(
    connection: &Connection,
    action_sequence: i64,
    payload: &[u8],
    key: &AuditKey,
) -> Result<Option<Checkpoint>, Error> {
    let (sequence, previous) = next(connection)?;
    if sequence != action_sequence {
        return Err(INVALID);
    }
    let entry_hash = append(connection, sequence, &previous, payload, key)?;
    let sequence_u64 = u64::try_from(sequence).map_err(|_| INVALID)?;
    if sequence_u64.is_multiple_of(CHECKPOINT_INTERVAL) {
        append_checkpoint(connection, sequence, &entry_hash, key).map(Some)
    } else {
        Ok(None)
    }
}

/// Append the audit entry for the sealed state, then its checkpoint.
pub(super) fn append_seal(
    connection: &Connection,
    payload: &[u8],
    key: &AuditKey,
) -> Result<Checkpoint, Error> {
    let (sequence, previous) = next(connection)?;
    let entry_hash = append(connection, sequence, &previous, payload, key)?;
    append_checkpoint(connection, sequence, &entry_hash, key)
}

fn next(connection: &Connection) -> Result<(i64, [u8; HASH_BYTES]), Error> {
    let tail: Option<(i64, Vec<u8>)> = connection
        .query_row(AUDIT_TAIL, [], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .map_err(|err| storage(&err))?;
    match tail {
        Some((sequence, hash)) => Ok((sequence.checked_add(1).ok_or(INVALID)?, fixed(&hash)?)),
        None => Ok((1, GENESIS)),
    }
}

fn append(
    connection: &Connection,
    sequence: i64,
    previous: &[u8; HASH_BYTES],
    payload: &[u8],
    key: &AuditKey,
) -> Result<[u8; HASH_BYTES], Error> {
    let sequence_u64 = u64::try_from(sequence).map_err(|_| INVALID)?;
    let sequence_bytes = sequence_u64.to_be_bytes();
    let entry_hash = hash_entry(sequence_u64, previous, payload);
    let mac = key.tag(&[ENTRY_DOMAIN, &sequence_bytes, previous, payload])?;
    connection
        .execute(
            AUDIT_INSERT,
            params![
                sequence,
                previous.as_slice(),
                entry_hash.as_slice(),
                payload,
                mac.as_slice()
            ],
        )
        .map_err(|err| storage(&err))?;
    Ok(entry_hash)
}

fn append_checkpoint(
    connection: &Connection,
    sequence: i64,
    entry_hash: &[u8; HASH_BYTES],
    key: &AuditKey,
) -> Result<Checkpoint, Error> {
    let sequence_bytes = u64::try_from(sequence).map_err(|_| INVALID)?.to_be_bytes();
    let mac = key.tag(&[CHECKPOINT_DOMAIN, &sequence_bytes, entry_hash])?;
    connection
        .execute(
            CHECKPOINT_INSERT,
            params![sequence, entry_hash.as_slice(), mac.as_slice()],
        )
        .map_err(|err| storage(&err))?;
    Ok(Checkpoint {
        sequence,
        entry_hash: *entry_hash,
        mac,
    })
}

/// Verify the audit chain against the recorded actions and sealed state.
///
/// Returns every authenticated checkpoint in sequence order; the last one is
/// terminal and must bind the final audit entry.
pub(super) fn verify(
    connection: &Connection,
    actions: &[FlightAction],
    sealed_state: &[u8],
    key: &AuditKey,
) -> Result<Vec<Checkpoint>, Error> {
    let rows = read(connection)?;
    if rows.len() != actions.len().checked_add(1).ok_or(INVALID)? {
        return Err(INVALID);
    }
    let mut previous = GENESIS;
    for (index, row) in rows.iter().enumerate() {
        let sequence = u64::try_from(row.sequence).map_err(|_| INVALID)?;
        let expected = u64::try_from(index)
            .map_err(|_| INVALID)?
            .checked_add(1)
            .ok_or(INVALID)?;
        if sequence != expected {
            return Err(INVALID);
        }
        let payload = match actions.get(index) {
            Some(action) => encode_action(*action),
            None => sealed_state.to_vec(),
        };
        if row.payload != payload {
            return Err(INVALID);
        }
        previous = verify_entry(sequence, &previous, row, key)?;
    }
    verify_checkpoints(connection, &rows, key)
}

fn read(connection: &Connection) -> Result<Vec<AuditRow>, Error> {
    let mut statement = connection
        .prepare(AUDIT_SELECT)
        .map_err(|err| storage(&err))?;
    let rows = statement
        .query_map([], |row| {
            Ok(AuditRow {
                sequence: row.get(0)?,
                prev_hash: row.get(1)?,
                entry_hash: row.get(2)?,
                payload: row.get(3)?,
                mac: row.get(4)?,
            })
        })
        .map_err(|err| storage(&err))?;
    let mut audit = Vec::new();
    for row in rows {
        audit.push(row.map_err(|err| storage(&err))?);
    }
    Ok(audit)
}

fn verify_entry(
    sequence: u64,
    previous: &[u8; HASH_BYTES],
    row: &AuditRow,
    key: &AuditKey,
) -> Result<[u8; HASH_BYTES], Error> {
    let prev_hash = fixed(&row.prev_hash)?;
    if !digest_eq(&prev_hash, previous) {
        return Err(INVALID);
    }
    let entry_hash = hash_entry(sequence, previous, &row.payload);
    let stored_hash = fixed(&row.entry_hash)?;
    if !digest_eq(&entry_hash, &stored_hash) {
        return Err(INVALID);
    }
    let sequence_bytes = sequence.to_be_bytes();
    key.verify(
        &[ENTRY_DOMAIN, &sequence_bytes, previous, &row.payload],
        &row.mac,
    )?;
    Ok(stored_hash)
}

fn verify_checkpoints(
    connection: &Connection,
    rows: &[AuditRow],
    key: &AuditKey,
) -> Result<Vec<Checkpoint>, Error> {
    let mut verified = Vec::new();
    for (sequence, entry_hash, mac) in read_checkpoints(connection)? {
        let checkpoint = authenticate(sequence, entry_hash, mac, key)?;
        let row_hash = fixed(&audit_row(rows, sequence)?.entry_hash)?;
        if !digest_eq(&checkpoint.entry_hash, &row_hash) {
            return Err(INVALID);
        }
        verified.push(checkpoint);
    }
    let terminal = verified.last().ok_or(INVALID)?;
    if terminal.sequence != rows.last().ok_or(INVALID)?.sequence {
        return Err(INVALID);
    }
    Ok(verified)
}

/// Authenticate every checkpoint MAC without consulting the audit chain.
pub(super) fn checkpoints(
    connection: &Connection,
    key: &AuditKey,
) -> Result<Vec<Checkpoint>, Error> {
    let mut verified = Vec::new();
    for (sequence, entry_hash, mac) in read_checkpoints(connection)? {
        verified.push(authenticate(sequence, entry_hash, mac, key)?);
    }
    Ok(verified)
}

fn read_checkpoints(connection: &Connection) -> Result<Vec<RawCheckpoint>, Error> {
    let mut statement = connection
        .prepare(CHECKPOINT_SELECT)
        .map_err(|err| storage(&err))?;
    let rows = statement
        .query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })
        .map_err(|err| storage(&err))?;
    let mut checkpoints = Vec::new();
    for row in rows {
        let (sequence, entry_hash, mac) = row.map_err(|err| storage(&err))?;
        checkpoints.push((sequence, fixed(&entry_hash)?, fixed(&mac)?));
    }
    Ok(checkpoints)
}

fn authenticate(
    sequence: i64,
    entry_hash: [u8; HASH_BYTES],
    mac: [u8; HASH_BYTES],
    key: &AuditKey,
) -> Result<Checkpoint, Error> {
    let sequence_bytes = u64::try_from(sequence).map_err(|_| INVALID)?.to_be_bytes();
    key.verify(&[CHECKPOINT_DOMAIN, &sequence_bytes, &entry_hash], &mac)?;
    Ok(Checkpoint {
        sequence,
        entry_hash,
        mac,
    })
}

fn audit_row(rows: &[AuditRow], sequence: i64) -> Result<&AuditRow, Error> {
    let index = usize::try_from(sequence)
        .map_err(|_| INVALID)?
        .checked_sub(1)
        .ok_or(INVALID)?;
    rows.get(index).ok_or(INVALID)
}

fn hash_entry(sequence: u64, previous: &[u8; HASH_BYTES], payload: &[u8]) -> [u8; HASH_BYTES] {
    let mut hasher = Sha256::new();
    hasher.update(ENTRY_DOMAIN);
    hasher.update(sequence.to_be_bytes());
    hasher.update(previous);
    hasher.update(payload);
    hasher.finalize().into()
}

fn fixed(bytes: &[u8]) -> Result<[u8; HASH_BYTES], Error> {
    bytes.try_into().map_err(|_| INVALID)
}

fn digest_eq(left: &[u8; HASH_BYTES], right: &[u8; HASH_BYTES]) -> bool {
    let left = CtOutput::<Sha256>::new(Output::<Sha256>::from(*left));
    let right = CtOutput::<Sha256>::new(Output::<Sha256>::from(*right));
    left == right
}
