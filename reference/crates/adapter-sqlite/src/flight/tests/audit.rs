//! Audit-chain, checkpoint-MAC and session-genesis tamper evidence.

use std::path::Path;

use hmac::{Hmac, KeyInit, Mac};
use rusqlite::{Connection, params};
use sha2::{Digest as _, Sha256};

use crate::schema::{DatabaseKind, Migrator};

use super::super::audit::{CHECKPOINT_INTERVAL, ENTRY_DOMAIN};
use super::super::{AuditKey, FlightLog};
use super::support::{
    IMMUTABLE_AUDIT, IMMUTABLE_SESSION, RETAIN_AUDIT, RETAIN_CHECKPOINT, SEAL, append_claims,
    config, key, sealed, tamper,
};

#[test]
fn audit_key_debug_is_redacted() {
    let rendered = format!("{:?}", AuditKey::from_bytes([0xAB; 32]));
    assert_eq!(rendered, "AuditKey([REDACTED])");
    assert!(!rendered.contains("171"));
}

fn write_key(path: &Path, bytes: &[u8], mode: u32) {
    std::fs::write(path, bytes).expect("write key");
    set_mode(path, mode);
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("mode");
}

#[cfg(not(unix))]
fn set_mode(_path: &Path, _mode: u32) {}

#[test]
fn audit_key_file_accepts_owner_only_key() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("audit.key");
    write_key(&path, &[0xAB; 32], 0o600);
    let key = AuditKey::from_file(&path).expect("valid key");
    assert_eq!(format!("{key:?}"), "AuditKey([REDACTED])");
}

#[cfg(unix)]
#[test]
fn audit_key_file_rejects_group_or_other_access() {
    let dir = tempfile::tempdir().expect("dir");
    for mode in [0o640, 0o604, 0o644, 0o660] {
        let path = dir.path().join(format!("audit-{mode:o}.key"));
        write_key(&path, &[1; 32], mode);
        assert!(AuditKey::from_file(&path).is_err(), "{mode:o}");
    }
}

#[cfg(unix)]
#[test]
fn audit_key_file_rejects_symlinks_and_non_regular_files() {
    let dir = tempfile::tempdir().expect("dir");
    let real = dir.path().join("real.key");
    write_key(&real, &[2; 32], 0o600);
    let link = dir.path().join("link.key");
    std::os::unix::fs::symlink(&real, &link).expect("symlink");
    assert!(AuditKey::from_file(&link).is_err());
    assert!(AuditKey::from_file(dir.path()).is_err());
}

#[test]
fn audit_key_file_rejects_wrong_length_or_missing_file() {
    let dir = tempfile::tempdir().expect("dir");
    for length in [0_usize, 31, 33] {
        let path = dir.path().join(format!("audit-{length}.key"));
        write_key(&path, &vec![3; length], 0o600);
        assert!(AuditKey::from_file(&path).is_err(), "{length}");
    }
    assert!(AuditKey::from_file(&dir.path().join("absent.key")).is_err());
}
/// [WIRE-05] [INV-FLIGHT-03] Every audit column is bound by the chain or its MAC.
#[test]
fn tampered_audit_rows_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    for (label, change) in [
        (
            "payload",
            "UPDATE audit SET payload=zeroblob(9) WHERE sequence=1",
        ),
        (
            "prev_hash",
            "UPDATE audit SET prev_hash=zeroblob(32) WHERE sequence=2",
        ),
        (
            "entry_hash",
            "UPDATE audit SET entry_hash=zeroblob(32) WHERE sequence=1",
        ),
        ("mac", "UPDATE audit SET mac=zeroblob(32) WHERE sequence=1"),
    ] {
        let target = dir.path().join(format!("{label}.db"));
        tamper(
            &source,
            &target,
            &format!("DROP TRIGGER immutable_audit; {change}; {IMMUTABLE_AUDIT}"),
        );
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}

/// [WIRE-05] Truncating the tail or dropping the checkpoint is rejected.
#[test]
fn deleted_audit_tail_or_checkpoint_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    for (label, sql) in [
        (
            "tail",
            format!(
                "DROP TRIGGER retain_audit; \
                 DELETE FROM audit WHERE sequence=(SELECT max(sequence) FROM audit); \
                 {RETAIN_AUDIT}"
            ),
        ),
        (
            "checkpoint",
            format!("DROP TRIGGER retain_checkpoint; DELETE FROM checkpoint; {RETAIN_CHECKPOINT}"),
        ),
    ] {
        let target = dir.path().join(format!("{label}.db"));
        tamper(&source, &target, &sql);
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}
/// [WIRE-05] A truncated session cannot pass a periodic checkpoint off as terminal.
#[test]
fn truncated_chain_reusing_a_periodic_checkpoint_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    append_claims(
        &mut log,
        &key,
        CHECKPOINT_INTERVAL.checked_add(2).expect("count"),
    );
    log.seal(SEAL, &key).expect("seal");
    log.close().expect("close");
    FlightLog::open(&path, &key).expect("control: intact session opens");
    let target = dir.path().join("forged.db");
    tamper(
        &path,
        &target,
        "DROP TRIGGER retain_action; \
         DROP TRIGGER retain_audit; \
         DROP TRIGGER retain_checkpoint; \
         DROP TRIGGER immutable_seal; \
         DELETE FROM actions WHERE sequence > 63; \
         DELETE FROM audit WHERE sequence > 64; \
         DELETE FROM checkpoint WHERE sequence > 64; \
         UPDATE seal SET state=(SELECT payload FROM audit WHERE sequence=64); \
         CREATE TRIGGER retain_action BEFORE DELETE ON actions BEGIN SELECT RAISE(ABORT,'immutable'); END; \
         CREATE TRIGGER retain_audit BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'immutable'); END; \
         CREATE TRIGGER retain_checkpoint BEFORE DELETE ON checkpoint BEGIN SELECT RAISE(ABORT,'immutable'); END; \
         CREATE TRIGGER immutable_seal BEFORE UPDATE ON seal BEGIN SELECT RAISE(ABORT,'immutable'); END;",
    );
    assert!(
        FlightLog::open(&target, &key).is_err(),
        "periodic checkpoint and action payload must not authenticate a seal"
    );
}

/// [WIRE-05] Session bounds are bound into the chain genesis.
#[test]
fn tampered_session_metadata_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    for (label, column, value) in [
        ("slots", "active_slots", "x'0000000000000005'"),
        ("lease", "lease_ns", "x'000000000000000b'"),
        ("armed", "armed_at", "x'0000000000000002'"),
    ] {
        let target = dir.path().join(format!("{label}.db"));
        tamper(
            &source,
            &target,
            &format!(
                "DROP TRIGGER immutable_session; \
                 UPDATE session SET {column}={value}; \
                 {IMMUTABLE_SESSION}"
            ),
        );
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}
/// [STOR-07] Backup verification checks chain data, not only schema inventory.
#[test]
fn backup_verification_rejects_chain_corruption_with_identical_schema() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let _key = sealed(&path);
    let backup = dir.path().join("backup.db");
    std::fs::copy(&path, &backup).expect("copy");
    let migrator = Migrator::new(DatabaseKind::Flight);
    migrator.verify_backup(&path, &backup).expect("matching");
    Connection::open(&backup)
        .expect("db")
        .execute_batch(&format!(
            "DROP TRIGGER immutable_audit; \
             UPDATE audit SET payload=zeroblob(9) WHERE sequence=1; \
             {IMMUTABLE_AUDIT}"
        ))
        .expect("tamper");
    assert!(migrator.verify_backup(&path, &backup).is_err());
}

/// [WIRE-05] Rewriting every audit row consistently without the key still fails.
#[test]
fn consistently_rewritten_chain_without_key_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    let target = dir.path().join("rewritten.db");
    std::fs::copy(&source, &target).expect("copy");
    let connection = Connection::open(&target).expect("db");
    connection
        .execute_batch("DROP TRIGGER immutable_audit;")
        .expect("drop");
    let rows: Vec<(i64, Vec<u8>)> = {
        let mut statement = connection
            .prepare("SELECT sequence,payload FROM audit ORDER BY sequence")
            .expect("select");
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .expect("rows");
        rows.collect::<Result<_, rusqlite::Error>>()
            .expect("collect")
    };
    let attacker_key = [9_u8; 32];
    let bounds = config();
    let mut previous = super::super::audit::genesis(
        u64::from(bounds.active_slots_max()),
        bounds.watchdog_lease_ns_max(),
        bounds.armed_at().as_u64(),
    );
    let last = rows.len().checked_sub(1).expect("entries");
    for (index, (sequence, payload)) in rows.into_iter().enumerate() {
        let sequence_bytes = u64::try_from(sequence).expect("sequence").to_be_bytes();
        let kind = if index == last { 2_u8 } else { 1_u8 };
        let mut hasher = Sha256::new();
        hasher.update(ENTRY_DOMAIN);
        hasher.update([kind]);
        hasher.update(sequence_bytes);
        hasher.update(previous);
        hasher.update(&payload);
        let entry_hash: [u8; 32] = hasher.finalize().into();
        let mut mac = Hmac::<Sha256>::new_from_slice(&attacker_key).expect("mac");
        mac.update(ENTRY_DOMAIN);
        mac.update(&[kind]);
        mac.update(&sequence_bytes);
        mac.update(&previous);
        mac.update(&payload);
        let tag = mac.finalize().into_bytes();
        connection
            .execute(
                "UPDATE audit SET prev_hash=?2,entry_hash=?3,mac=?4 WHERE sequence=?1",
                params![
                    sequence,
                    previous.as_slice(),
                    entry_hash.as_slice(),
                    tag.as_slice()
                ],
            )
            .expect("rewrite");
        previous = entry_hash;
    }
    connection
        .execute_batch(IMMUTABLE_AUDIT)
        .expect("restore trigger");
    assert!(FlightLog::open(&target, &key).is_err());
}
