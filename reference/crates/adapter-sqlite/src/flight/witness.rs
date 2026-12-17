//! External append-only witness for sealed audit checkpoints ([WIRE-05]).
//!
//! Records are fixed-size binary frames, never text. The witness lives outside the
//! database so a local rewrite of the audit chain cannot also rewrite its anchor.

use core::fmt;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use demo_ports::Error;

use crate::error::INVALID;

use super::custody::{open_owner_only, open_owner_only_append, validate_owner_only};

/// Bytes per witness record: 8-byte big-endian sequence, 32-byte hash, 32-byte MAC.
const RECORD_BYTES: usize = 72;
/// Width of the big-endian sequence prefix.
const SEQUENCE_BYTES: usize = 8;
/// Width of one hash or MAC.
const HASH_BYTES: usize = 32;

/// Append-only anchor for keyed audit checkpoints.
///
/// Implementations must append durably and never rewrite an existing record.
pub trait CheckpointWitness: fmt::Debug + Send {
    /// Append one checkpoint record and make it durable.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the record cannot be persisted.
    fn anchor(&mut self, sequence: i64, entry_hash: &[u8; 32], mac: &[u8; 32])
    -> Result<(), Error>;

    /// Read the last complete record, rejecting a truncated or malformed tail.
    ///
    /// # Errors
    ///
    /// Returns [`Error`] if the witness is unreadable or malformed.
    fn latest(&self) -> Result<Option<WitnessRecord>, Error>;
}

/// One checkpoint record persisted in the external witness.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WitnessRecord {
    sequence: u64,
    entry_hash: [u8; HASH_BYTES],
    mac: [u8; HASH_BYTES],
}

impl WitnessRecord {
    /// Checkpoint sequence number.
    #[must_use]
    pub const fn sequence(self) -> u64 {
        self.sequence
    }

    /// Audit entry hash bound by the checkpoint.
    #[must_use]
    pub const fn entry_hash(self) -> [u8; HASH_BYTES] {
        self.entry_hash
    }

    /// Checkpoint MAC.
    #[must_use]
    pub const fn mac(self) -> [u8; HASH_BYTES] {
        self.mac
    }
}

/// Append-only external witness file for sealed checkpoints.
///
/// The file is an ordinary owner-only regular file; this type never rewrites an
/// existing record. `anchor` appends and durably syncs, while `latest` rejects a
/// truncated or malformed tail instead of silently trusting a prefix. Every
/// operation opens one descriptor without following a final symlink, validates
/// it by `fstat`, and reads or writes through that same descriptor, so the path
/// cannot be swapped between a custody check and its use.
#[derive(Debug)]
pub struct AuditWitness {
    path: PathBuf,
}

impl AuditWitness {
    /// Create a new empty witness file with mode `0600` on Unix.
    ///
    /// # Errors
    ///
    /// Rejects an existing path, a non-regular target or unsafe permissions.
    pub fn create(path: &Path) -> Result<Self, Error> {
        let mut options = OpenOptions::new();
        options.read(true).append(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(path).map_err(|_| INVALID)?;
        validate_owner_only(&file)?;
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    /// Open an existing owner-only witness file.
    ///
    /// # Errors
    ///
    /// Rejects a missing file, a symlink or non-regular file, or group/other bits.
    pub fn open(path: &Path) -> Result<Self, Error> {
        drop(open_owner_only(path)?);
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    /// Append one checkpoint record, then fsync the file and its parent directory.
    ///
    /// The new sequence must be strictly greater than the last complete record,
    /// and the whole 72-byte record is written with one `write_all` so a crash
    /// cannot interleave a fresh prefix with an older tail. The monotonic check
    /// and the append share one validated descriptor.
    ///
    /// # Errors
    ///
    /// Rejects a non-owner-only witness, a non-monotonic sequence, a torn or
    /// malformed existing tail, or a failed durable append.
    pub fn anchor(
        &mut self,
        sequence: i64,
        entry_hash: &[u8; HASH_BYTES],
        mac: &[u8; HASH_BYTES],
    ) -> Result<(), Error> {
        let file = open_owner_only_append(&self.path)?;
        let sequence = u64::try_from(sequence).map_err(|_| INVALID)?;
        if sequence == 0 {
            return Err(INVALID);
        }
        let latest = parse(&read_all(&file)?)?.map_or(0, WitnessRecord::sequence);
        if sequence <= latest {
            return Err(INVALID);
        }
        let mut record = [0_u8; RECORD_BYTES];
        let (sequence_bytes, rest) = record.split_at_mut(SEQUENCE_BYTES);
        let (hash_bytes, mac_bytes) = rest.split_at_mut(HASH_BYTES);
        sequence_bytes.copy_from_slice(&sequence.to_be_bytes());
        hash_bytes.copy_from_slice(entry_hash);
        mac_bytes.copy_from_slice(mac);
        (&file).write_all(&record).map_err(|_| INVALID)?;
        (&file).flush().map_err(|_| INVALID)?;
        file.sync_all().map_err(|_| INVALID)?;
        sync_parent(&self.path)
    }

    /// Read the last complete record, rejecting a truncated or malformed tail.
    ///
    /// # Errors
    ///
    /// Rejects an unsafe witness file or any tail that is not a complete,
    /// strictly increasing record sequence.
    pub fn latest(&self) -> Result<Option<WitnessRecord>, Error> {
        let file = open_owner_only(&self.path)?;
        parse(&read_all(&file)?)
    }
}

/// Read the whole witness through `file` without reopening its path.
fn read_all(file: &File) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    let mut handle = file;
    handle.seek(SeekFrom::Start(0)).map_err(|_| INVALID)?;
    handle.read_to_end(&mut bytes).map_err(|_| INVALID)?;
    Ok(bytes)
}

impl CheckpointWitness for AuditWitness {
    fn anchor(
        &mut self,
        sequence: i64,
        entry_hash: &[u8; 32],
        mac: &[u8; 32],
    ) -> Result<(), Error> {
        Self::anchor(self, sequence, entry_hash, mac)
    }

    fn latest(&self) -> Result<Option<WitnessRecord>, Error> {
        Self::latest(self)
    }
}

fn sync_parent(path: &Path) -> Result<(), Error> {
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    File::open(parent)
        .map_err(|_| INVALID)?
        .sync_all()
        .map_err(|_| INVALID)
}

fn parse(bytes: &[u8]) -> Result<Option<WitnessRecord>, Error> {
    if !bytes.len().is_multiple_of(RECORD_BYTES) {
        return Err(INVALID);
    }
    let mut latest: Option<WitnessRecord> = None;
    for record in bytes.as_chunks::<RECORD_BYTES>().0 {
        let (sequence, rest) = record.split_at(SEQUENCE_BYTES);
        let (entry_hash, mac) = rest.split_at(HASH_BYTES);
        let sequence = u64::from_be_bytes(sequence.try_into().map_err(|_| INVALID)?);
        if sequence == 0 || latest.is_some_and(|previous| sequence <= previous.sequence) {
            return Err(INVALID);
        }
        latest = Some(WitnessRecord {
            sequence,
            entry_hash: entry_hash.try_into().map_err(|_| INVALID)?,
            mac: mac.try_into().map_err(|_| INVALID)?,
        });
    }
    Ok(latest)
}
