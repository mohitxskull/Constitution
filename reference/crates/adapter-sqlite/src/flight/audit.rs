//! Keyed tamper-evident audit chain and sealed checkpoint over the flight journal.
//!
//! # Threat Model
//!
//! The database file is attacker-writable but the HMAC key is not. An attacker may
//! rewrite every row and hash link, but cannot produce a checkpoint MAC accepted by
//! [`AuditKey`]. A stolen key or a compromised host defeats this chain; anchoring the
//! checkpoint in an external append-only witness is the remaining `[WIRE-05]` step.
//!
//! # Invariants
//!
//! - `[INV-FLIGHT-03]`: every audit entry binds its record kind, sequence, prior hash
//!   and payload; periodic and terminal checkpoints use distinct MAC domains.
//!
//! # Design Decisions
//!
//! The record kind is hashed and covered by the entry MAC rather than stored in
//! a column: the audit tables are append-only and their migration checksums are
//! pinned, so no forward migration can re-authenticate rows written under an
//! older layout. A chain without the tag fails closed and must be re-authenticated
//! offline with the key before it is trusted again; a witness alone cannot vouch
//! for it.

use core::fmt;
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
use super::custody::open_owner_only;
use super::witness::WitnessRecord;

/// Domain separator for audit entries.
pub(super) const ENTRY_DOMAIN: &[u8] = b"constitution/flight/audit/v1\0";
/// Domain separator for periodic checkpoints.
const CHECKPOINT_DOMAIN: &[u8] = b"constitution/flight/checkpoint/v1\0";
/// Domain separator for the terminal checkpoint emitted with the seal.
const TERMINAL_CHECKPOINT_DOMAIN: &[u8] = b"constitution/flight/checkpoint-terminal/v1\0";
/// Width of every hash and MAC in the chain.
const HASH_BYTES: usize = 32;
/// Link value preceding the session genesis.
const GENESIS: [u8; HASH_BYTES] = [0; HASH_BYTES];
/// Bytes of the canonical session-bound genesis payload.
const SESSION_BYTES: usize = 24;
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

/// One-byte record-kind discriminator bound into every audit hash and MAC.
///
/// Without it, a database writer could copy the authenticated payload of an
/// action entry into the seal row and truncate the chain at a periodic
/// checkpoint, because both entries hashed the same field layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecordKind {
    /// Genesis link derived from the fixed session bounds.
    Session,
    /// One recorded engine input.
    Action,
    /// Terminal sealed canonical state.
    Seal,
}

impl RecordKind {
    /// One-byte wire tag for this record kind.
    const fn tag(self) -> u8 {
        self as u8
    }
}

/// Position and prior hash of the next audit entry.
pub(super) struct Link {
    sequence: i64,
    previous: [u8; HASH_BYTES],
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
    /// The file is opened once without following a final symlink and validated by
    /// `fstat` of that descriptor (regular file, no group or other permission bits,
    /// owned by the effective uid); the key bytes are then read from the same
    /// descriptor so a path swap cannot substitute another file. Files whose
    /// length is not exactly 32 bytes are rejected. Key bytes are read into
    /// volatile-zeroizing storage, never an ordinary `Vec`.
    ///
    /// Production custody stays external: the path is supplied by the composition
    /// root and key material never comes from `argv` or the environment ([SEC-03],
    /// [SEC-05]).
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the file is missing, unsafe, unreadable or the wrong length.
    pub fn from_file(path: &Path) -> Result<Self, Error> {
        let mut file = open_owner_only(path)?;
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

/// Genesis link binding the fixed session bounds into the chain root.
///
/// The session row commits in the same transaction as schema initialization,
/// so no audit entry can exist for bounds that were never durable.
pub(super) fn genesis(active_slots: u64, lease_ns: u64, armed_at: u64) -> [u8; HASH_BYTES] {
    let mut payload = [0_u8; SESSION_BYTES];
    let values = [
        active_slots.to_be_bytes(),
        lease_ns.to_be_bytes(),
        armed_at.to_be_bytes(),
    ];
    for (chunk, value) in payload.as_chunks_mut::<8>().0.iter_mut().zip(values) {
        *chunk = value;
    }
    hash_entry(RecordKind::Session, 0, &GENESIS, &payload)
}

/// Append the audit entry for one action and bind it to the action sequence.
///
/// Returns the periodic checkpoint when this append lands on
/// [`CHECKPOINT_INTERVAL`].
pub(super) fn append_action(
    connection: &Connection,
    action_sequence: i64,
    payload: &[u8],
    genesis: &[u8; HASH_BYTES],
    key: &AuditKey,
) -> Result<Option<Checkpoint>, Error> {
    let link = next(connection, genesis)?;
    if link.sequence != action_sequence {
        return Err(INVALID);
    }
    let entry_hash = append(connection, RecordKind::Action, &link, payload, key)?;
    let sequence = u64::try_from(link.sequence).map_err(|_| INVALID)?;
    if sequence.is_multiple_of(CHECKPOINT_INTERVAL) {
        append_checkpoint(connection, link.sequence, &entry_hash, false, key).map(Some)
    } else {
        Ok(None)
    }
}

/// Append the audit entry for the sealed state, then its terminal checkpoint.
pub(super) fn append_seal(
    connection: &Connection,
    payload: &[u8],
    genesis: &[u8; HASH_BYTES],
    key: &AuditKey,
) -> Result<Checkpoint, Error> {
    let link = next(connection, genesis)?;
    let entry_hash = append(connection, RecordKind::Seal, &link, payload, key)?;
    append_checkpoint(connection, link.sequence, &entry_hash, true, key)
}

pub(super) fn next(connection: &Connection, genesis: &[u8; HASH_BYTES]) -> Result<Link, Error> {
    let tail: Option<(i64, Vec<u8>)> = connection
        .query_row(AUDIT_TAIL, [], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()
        .map_err(|err| storage(&err))?;
    match tail {
        Some((sequence, hash)) => Ok(Link {
            sequence: sequence.checked_add(1).ok_or(INVALID)?,
            previous: fixed(&hash)?,
        }),
        None => Ok(Link {
            sequence: 1,
            previous: *genesis,
        }),
    }
}

pub(super) fn append(
    connection: &Connection,
    kind: RecordKind,
    link: &Link,
    payload: &[u8],
    key: &AuditKey,
) -> Result<[u8; HASH_BYTES], Error> {
    let sequence = u64::try_from(link.sequence).map_err(|_| INVALID)?;
    let entry_hash = hash_entry(kind, sequence, &link.previous, payload);
    let sequence_bytes = sequence.to_be_bytes();
    let mac = key.tag(&[
        ENTRY_DOMAIN,
        &[kind.tag()],
        &sequence_bytes,
        &link.previous,
        payload,
    ])?;
    connection
        .execute(
            AUDIT_INSERT,
            params![
                link.sequence,
                link.previous.as_slice(),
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
    terminal: bool,
    key: &AuditKey,
) -> Result<Checkpoint, Error> {
    let sequence_bytes = u64::try_from(sequence).map_err(|_| INVALID)?.to_be_bytes();
    let domain = checkpoint_domain(terminal);
    let mac = key.tag(&[domain, &sequence_bytes, entry_hash])?;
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
/// `sealed_state` is `None` only while reconciling a session that crashed
/// before its seal; a sealed read always supplies it. Returns every
/// authenticated checkpoint in sequence order; the last one is terminal and
/// binds the final audit entry.
pub(super) fn verify(
    connection: &Connection,
    actions: &[FlightAction],
    sealed_state: Option<&[u8]>,
    genesis: &[u8; HASH_BYTES],
    key: &AuditKey,
) -> Result<Vec<Checkpoint>, Error> {
    let rows = rows(connection, actions, sealed_state)?;
    let mut previous = *genesis;
    for (index, row) in rows.iter().enumerate() {
        let sequence = u64::try_from(row.sequence).map_err(|_| INVALID)?;
        let kind = record_kind(actions.len(), index);
        previous = verify_entry(kind, sequence, &previous, row, key)?;
    }
    verify_checkpoints(connection, &rows, sealed_state.is_some(), key)
}

/// Verify chain links, entry hashes and checkpoint placement without the key.
///
/// An empty chain is accepted because a journal with no audit entries has
/// nothing to link yet; keyed authenticity is the separate [`verify`] step.
pub(super) fn verify_links(
    connection: &Connection,
    actions: &[FlightAction],
    sealed_state: Option<&[u8]>,
    genesis: Option<&[u8; HASH_BYTES]>,
) -> Result<(), Error> {
    let rows = read(connection)?;
    if rows.is_empty() {
        return if read_checkpoints(connection)?.is_empty() {
            Ok(())
        } else {
            Err(INVALID)
        };
    }
    let genesis = genesis.ok_or(INVALID)?;
    let rows = check_rows(rows, actions, sealed_state)?;
    let mut previous: Option<[u8; HASH_BYTES]> = Some(*genesis);
    for (index, row) in rows.iter().enumerate() {
        let sequence = u64::try_from(row.sequence).map_err(|_| INVALID)?;
        let prev_hash = fixed(&row.prev_hash)?;
        if let Some(expected) = previous
            && !digest_eq(&prev_hash, &expected)
        {
            return Err(INVALID);
        }
        let entry_hash = {
            let kind = record_kind(actions.len(), index);
            hash_entry(kind, sequence, &prev_hash, &row.payload)
        };
        if !digest_eq(&entry_hash, &fixed(&row.entry_hash)?) {
            return Err(INVALID);
        }
        previous = Some(entry_hash);
    }
    for ((sequence, entry_hash, _mac), _terminal) in
        paired_checkpoints(connection, &rows, sealed_state.is_some())?
    {
        let row_hash = fixed(&audit_row(&rows, sequence)?.entry_hash)?;
        if !digest_eq(&entry_hash, &row_hash) {
            return Err(INVALID);
        }
    }
    Ok(())
}

/// Whether the journal holds any audit entry or checkpoint that must authenticate.
///
/// A journal with no recorded entry or checkpoint has nothing to authenticate;
/// any present entry or checkpoint must instead pass the keyed [`verify`].
pub(crate) fn chain_present(connection: &Connection) -> Result<bool, Error> {
    Ok(!read(connection)?.is_empty() || !read_checkpoints(connection)?.is_empty())
}

fn rows(
    connection: &Connection,
    actions: &[FlightAction],
    sealed_state: Option<&[u8]>,
) -> Result<Vec<AuditRow>, Error> {
    check_rows(read(connection)?, actions, sealed_state)
}

fn check_rows(
    rows: Vec<AuditRow>,
    actions: &[FlightAction],
    sealed_state: Option<&[u8]>,
) -> Result<Vec<AuditRow>, Error> {
    let expected = actions
        .len()
        .checked_add(sealed_state.map_or(0, |_| 1))
        .ok_or(INVALID)?;
    if rows.len() != expected {
        return Err(INVALID);
    }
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
            None => sealed_state.ok_or(INVALID)?.to_vec(),
        };
        if row.payload != payload {
            return Err(INVALID);
        }
    }
    Ok(rows)
}

/// Read the whole audit chain in sequence order.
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
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|err| storage(&err))
}

fn verify_entry(
    kind: RecordKind,
    sequence: u64,
    previous: &[u8; HASH_BYTES],
    row: &AuditRow,
    key: &AuditKey,
) -> Result<[u8; HASH_BYTES], Error> {
    let prev_hash = fixed(&row.prev_hash)?;
    if !digest_eq(&prev_hash, previous) {
        return Err(INVALID);
    }
    let entry_hash = hash_entry(kind, sequence, previous, &row.payload);
    let stored_hash = fixed(&row.entry_hash)?;
    if !digest_eq(&entry_hash, &stored_hash) {
        return Err(INVALID);
    }
    let sequence_bytes = sequence.to_be_bytes();
    key.verify(
        &[
            ENTRY_DOMAIN,
            &[kind.tag()],
            &sequence_bytes,
            previous,
            &row.payload,
        ],
        &row.mac,
    )?;
    Ok(stored_hash)
}

fn verify_checkpoints(
    connection: &Connection,
    rows: &[AuditRow],
    sealed: bool,
    key: &AuditKey,
) -> Result<Vec<Checkpoint>, Error> {
    let mut verified = Vec::new();
    for ((sequence, entry_hash, mac), terminal) in paired_checkpoints(connection, rows, sealed)? {
        let checkpoint = authenticate(sequence, entry_hash, mac, key, terminal)?;
        let row_hash = fixed(&audit_row(rows, sequence)?.entry_hash)?;
        if !digest_eq(&checkpoint.entry_hash, &row_hash) {
            return Err(INVALID);
        }
        verified.push(checkpoint);
    }
    Ok(verified)
}

/// Every checkpoint sequence the chain must contain, in ascending order.
///
/// Periodic checkpoints exist at each multiple of [`CHECKPOINT_INTERVAL`]; the
/// seal adds one terminal checkpoint even off-interval. A missing, extra,
/// duplicated or reordered checkpoint therefore fails the exact list match.
fn expected_checkpoints(rows: &[AuditRow], sealed: bool) -> Result<Vec<u64>, Error> {
    let Some(last_row) = rows.last() else {
        return if sealed { Err(INVALID) } else { Ok(Vec::new()) };
    };
    let last = u64::try_from(last_row.sequence).map_err(|_| INVALID)?;
    let mut expected = Vec::new();
    let mut sequence = CHECKPOINT_INTERVAL;
    while sequence <= last {
        expected.push(sequence);
        sequence = sequence.checked_add(CHECKPOINT_INTERVAL).ok_or(INVALID)?;
    }
    if sealed && expected.last() != Some(&last) {
        expected.push(last);
    }
    Ok(expected)
}

fn paired_checkpoints(
    connection: &Connection,
    rows: &[AuditRow],
    sealed: bool,
) -> Result<Vec<(RawCheckpoint, bool)>, Error> {
    let expected = expected_checkpoints(rows, sealed)?;
    let actual = read_checkpoints(connection)?;
    if actual.len() != expected.len() {
        return Err(INVALID);
    }
    let last = rows.last().map_or(Ok(0), |row| {
        u64::try_from(row.sequence).map_err(|_| INVALID)
    })?;
    let mut paired = Vec::with_capacity(expected.len());
    for (raw, wanted) in actual.into_iter().zip(expected) {
        let sequence = u64::try_from(raw.0).map_err(|_| INVALID)?;
        if sequence != wanted {
            return Err(INVALID);
        }
        paired.push((raw, sealed && sequence == last));
    }
    Ok(paired)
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
    rows.map(|row| {
        let (sequence, entry_hash, mac) = row.map_err(|err| storage(&err))?;
        Ok((sequence, fixed(&entry_hash)?, fixed(&mac)?))
    })
    .collect()
}
fn authenticate(
    sequence: i64,
    entry_hash: [u8; HASH_BYTES],
    mac: [u8; HASH_BYTES],
    key: &AuditKey,
    terminal: bool,
) -> Result<Checkpoint, Error> {
    let sequence_bytes = u64::try_from(sequence).map_err(|_| INVALID)?.to_be_bytes();
    key.verify(
        &[checkpoint_domain(terminal), &sequence_bytes, &entry_hash],
        &mac,
    )?;
    Ok(Checkpoint {
        sequence,
        entry_hash,
        mac,
    })
}

const fn checkpoint_domain(terminal: bool) -> &'static [u8] {
    if terminal {
        TERMINAL_CHECKPOINT_DOMAIN
    } else {
        CHECKPOINT_DOMAIN
    }
}

fn audit_row(rows: &[AuditRow], sequence: i64) -> Result<&AuditRow, Error> {
    let index = usize::try_from(sequence).map_err(|_| INVALID)?;
    rows.get(index.checked_sub(1).ok_or(INVALID)?)
        .ok_or(INVALID)
}

const fn record_kind(actions: usize, index: usize) -> RecordKind {
    if index < actions {
        RecordKind::Action
    } else {
        RecordKind::Seal
    }
}

fn hash_entry(
    kind: RecordKind,
    sequence: u64,
    previous: &[u8; HASH_BYTES],
    payload: &[u8],
) -> [u8; HASH_BYTES] {
    let mut hasher = Sha256::new();
    hasher.update(ENTRY_DOMAIN);
    hasher.update([kind.tag()]);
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

#[cfg(test)]
mod tests {
    use super::{AuditKey, CHECKPOINT_DOMAIN, authenticate};

    /// [WIRE-05] A periodic checkpoint MAC never authenticates as terminal.
    #[test]
    fn terminal_checkpoint_rejects_a_periodic_mac() {
        let key = AuditKey::from_bytes([7; 32]);
        let sequence = 64_i64;
        let entry_hash = [3_u8; 32];
        let sequence_bytes = 64_u64.to_be_bytes();
        let periodic = key
            .tag(&[CHECKPOINT_DOMAIN, &sequence_bytes, &entry_hash])
            .expect("mac");
        assert!(authenticate(sequence, entry_hash, periodic, &key, false).is_ok());
        assert!(authenticate(sequence, entry_hash, periodic, &key, true).is_err());
    }
}
