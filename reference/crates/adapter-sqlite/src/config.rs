//! Dedicated schema and verified durability settings for every connection.

use crate::error::{INVALID, storage};
use demo_ports::Error;
use rusqlite::Connection;

const SCHEMA: &str = "
CREATE TABLE intents(
    id BLOB PRIMARY KEY CHECK(length(id)=8),
    step_mm INTEGER NOT NULL CHECK(step_mm BETWEEN 0 AND 250),
    digest BLOB NOT NULL CHECK(length(digest)=32)
) STRICT, WITHOUT ROWID;
CREATE TABLE effects(
    id BLOB PRIMARY KEY REFERENCES intents(id)
) STRICT, WITHOUT ROWID;
CREATE TABLE pending(
    slot INTEGER PRIMARY KEY CHECK(slot=1),
    id BLOB NOT NULL REFERENCES intents(id)
) STRICT;
CREATE TRIGGER track_pending AFTER INSERT ON intents BEGIN INSERT INTO pending VALUES(1,NEW.id); END;
CREATE TRIGGER clear_pending AFTER INSERT ON effects BEGIN DELETE FROM pending WHERE id=NEW.id; END;
CREATE TRIGGER immutable_intent BEFORE UPDATE ON intents BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_intent BEFORE DELETE ON intents BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER immutable_effect BEFORE UPDATE ON effects BEGIN SELECT RAISE(ABORT,'immutable'); END;
CREATE TRIGGER retain_effect BEFORE DELETE ON effects BEGIN SELECT RAISE(ABORT,'immutable'); END;
";
const VERSION: &str = "PRAGMA application_id=1129270867;
PRAGMA user_version=1;";

pub(super) fn configure(connection: &mut Connection) -> Result<(), Error> {
    connection
        .busy_timeout(std::time::Duration::from_millis(500))
        .map_err(|err| storage(&err))?;
    let identity = |db: &Connection| -> rusqlite::Result<(i64, i64)> {
        Ok((
            db.pragma_query_one(None, "application_id")?,
            db.pragma_query_one(None, "user_version")?,
        ))
    };
    let initial = identity(connection).map_err(|err| storage(&err))?;
    if initial == (0, 0) {
        let objects: i64 = connection
            .query_row("SELECT count(*) FROM sqlite_schema", [], |row| row.get(0))
            .map_err(|err| storage(&err))?;
        if objects != 0 {
            return Err(INVALID);
        }
    } else if initial != (1_129_270_867, 1) {
        return Err(INVALID);
    }
    let mode: String = connection
        .query_row("PRAGMA journal_mode=WAL", [], |row| row.get(0))
        .map_err(|err| storage(&err))?;
    connection
        .execute_batch(
            "PRAGMA synchronous=FULL; PRAGMA foreign_keys=ON; PRAGMA recursive_triggers=ON;",
        )
        .map_err(|err| storage(&err))?;
    if mode != "wal" {
        return Err(INVALID);
    }
    for (name, expected) in [
        ("synchronous", 2),
        ("foreign_keys", 1),
        ("busy_timeout", 500),
        ("recursive_triggers", 1),
    ] {
        if connection
            .pragma_query_one::<i64>(None, name)
            .map_err(|err| storage(&err))?
            != expected
        {
            return Err(INVALID);
        }
    }
    if initial == (0, 0) {
        let tx = connection
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|err| storage(&err))?;
        if identity(&tx).map_err(|err| storage(&err))? == (0, 0) {
            tx.execute_batch(SCHEMA).map_err(|err| storage(&err))?;
            tx.execute_batch(VERSION).map_err(|err| storage(&err))?;
        }
        if identity(&tx).map_err(|err| storage(&err))? != (1_129_270_867, 1) {
            return Err(INVALID);
        }
        tx.commit().map_err(|err| storage(&err))?;
    }
    verify_schema(connection)
}

// A version number alone cannot establish that all four append-only triggers remain.
fn verify_schema(db: &Connection) -> Result<(), Error> {
    let actual: String = db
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
