//! The versioned simulation domain separates these hashes from other protocols.

use crate::error::{CONFLICT, storage};
use demo_core::{CommandId, Digest, Intent, Millimeters};
use demo_ports::Error;
use rusqlite::{Connection, OptionalExtension};
use sha2::{Digest as HashDigest, Sha256};

/// Single joined read of an intent and its optional committed effect.
const INTENT_LOOKUP: &str = include_str!("../sql/intent_lookup.sql");

/// Hash the domain tag, eight-byte big-endian key and four-byte big-endian displacement.
#[must_use]
pub fn canonical_intent(command_id: CommandId, step_mm: Millimeters) -> Intent {
    let bytes = Sha256::new()
        .chain_update(b"demo-ctl/step/v1\0")
        .chain_update(command_id.as_u64().to_be_bytes())
        .chain_update(step_mm.as_u32().to_be_bytes())
        .finalize();
    Intent {
        command_id,
        step_mm,
        command_hash: Digest::new(bytes.into()),
    }
}

/// State established from a single consistent database read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// No intent for this key.
    Absent,
    /// Intent recorded without a committed local effect.
    Pending,
    /// The local effect committed, even if its acknowledgement was lost.
    Applied,
}

pub(super) fn lookup(db: &Connection, intent: Intent) -> Result<Recovery, Error> {
    if intent != canonical_intent(intent.command_id, intent.step_mm) {
        return Err(CONFLICT);
    }
    let key = intent.command_id.as_u64().to_be_bytes();
    let row = db
        .query_row(INTENT_LOOKUP, [key], |row| {
            Ok((
                row.get::<_, u32>(0)?,
                row.get::<_, [u8; 32]>(1)?,
                row.get::<_, bool>(2)?,
            ))
        })
        .optional()
        .map_err(|err| storage(&err))?;
    let Some((step, digest, applied)) = row else {
        return Ok(Recovery::Absent);
    };
    if step != intent.step_mm.as_u32() || &digest != intent.command_hash.as_bytes() {
        return Err(CONFLICT);
    }
    Ok(if applied {
        Recovery::Applied
    } else {
        Recovery::Pending
    })
}
