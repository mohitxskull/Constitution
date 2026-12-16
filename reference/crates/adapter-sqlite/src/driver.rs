//! Two separate commits model the intent boundary and local simulated effect.

use demo_core::{DispatchPermit, Intent, MonotonicNanos};
use demo_ports::{Error, IntentStore};
use rusqlite::{Connection, TransactionBehavior};
use std::path::Path;

use crate::codec::{Recovery, lookup};
use crate::config::configure;
use crate::error::{CONFLICT, DENIED, storage};

/// Existence check for the single pending intent slot.
const PENDING_EXISTS: &str = include_str!("../sql/intent_pending_exists.sql");
/// Insert one intent record.
const INTENT_INSERT: &str = include_str!("../sql/intent_insert.sql");
/// Insert the local effect for an applied intent.
const EFFECT_INSERT: &str = include_str!("../sql/effect_insert.sql");

/// Single-connection journal for an operator-owned database.
#[derive(Debug)]
pub struct Journal(Connection);

impl Journal {
    /// Open an existing v1 journal or initialize an empty database.
    ///
    /// # Errors
    ///
    /// Rejects incompatible schemas, failed settings or inaccessible storage.
    pub fn open(path: &Path) -> Result<Self, Error> {
        let mut db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE
                | rusqlite::OpenFlags::SQLITE_OPEN_CREATE
                | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )
        .map_err(|err| storage(&err))?;
        configure(&mut db)?;
        Ok(Self(db))
    }

    /// Consume the journal and close its database connection.
    ///
    /// `Drop` remains the fail-safe fallback but cannot report a close error.
    ///
    /// # Errors
    ///
    /// Returns the storage [`Error`] if `SQLite` fails to close the connection.
    pub fn close(self) -> Result<(), Error> {
        self.0.close().map_err(|(_, err)| storage(&err))
    }

    /// Resolve an exact request without repeating a committed effect.
    ///
    /// # Errors
    ///
    /// Rejects changed parameters, hash mismatches or unreadable records.
    pub fn recover(&self, intent: Intent) -> Result<Recovery, Error> {
        lookup(&self.0, intent)
    }

    /// Apply the local effect once. A duplicate returns false. Sample the clock
    /// after acquiring the write lock so waiting cannot extend authority.
    ///
    /// # Errors
    ///
    /// Fails closed on missing intent, expired authority or a failed commit.
    pub fn apply(
        &mut self,
        permit: DispatchPermit<'_>,
        clock: impl FnOnce() -> MonotonicNanos,
    ) -> Result<bool, Error> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        let intent = permit.consume(clock()).map_err(|_| DENIED)?;
        let applied = stage_effect(&tx, intent)?;
        tx.commit().map_err(|err| storage(&err))?;
        Ok(applied)
    }
}

impl IntentStore for Journal {
    fn persist_intent(&mut self, intent: Intent) -> Result<(), Error> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        stage_intent(&tx, intent)?;
        tx.commit().map_err(|err| storage(&err))
    }
}

fn stage_intent(tx: &rusqlite::Transaction<'_>, intent: Intent) -> Result<(), Error> {
    if lookup(tx, intent)? == Recovery::Absent {
        // Only one pending intent may survive a crash. Serialize this check with
        // insertion so competing writers cannot both admit different commands.
        let pending: bool = tx
            .query_row(PENDING_EXISTS, [], |row| row.get(0))
            .map_err(|err| storage(&err))?;
        if pending {
            return Err(Error::new(demo_ports::PortErrorKind::Ambiguous, 106));
        }
        tx.execute(
            INTENT_INSERT,
            rusqlite::params![
                intent.command_id.as_u64().to_be_bytes(),
                intent.step_mm.as_u32(),
                intent.command_hash.as_bytes()
            ],
        )
        .map_err(|err| storage(&err))?;
        if lookup(tx, intent)? != Recovery::Pending {
            return Err(CONFLICT);
        }
    }
    Ok(())
}

fn stage_effect(tx: &rusqlite::Transaction<'_>, intent: Intent) -> Result<bool, Error> {
    match lookup(tx, intent)? {
        Recovery::Absent => Err(DENIED),
        Recovery::Applied => Ok(false),
        Recovery::Pending => {
            tx.execute(EFFECT_INSERT, [intent.command_id.as_u64().to_be_bytes()])
                .map_err(|err| storage(&err))?;
            Ok(true)
        }
    }
}

#[cfg(test)]
mod tests;
