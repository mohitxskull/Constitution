//! Periodic and terminal checkpoint placement.

use super::super::FlightLog;
use super::super::audit::CHECKPOINT_INTERVAL;
use super::support::{
    IMMUTABLE_AUDIT, IMMUTABLE_CHECKPOINT, RETAIN_CHECKPOINT, SEAL, SEALED_CHECKPOINT,
    anchored_interval, checkpoint_count, config, key, sealed, tamper, tick,
};

/// [WIRE-05] A periodic checkpoint is emitted exactly at the interval.
#[test]
fn periodic_checkpoint_appears_after_interval_appends() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    log.append(tick(0), &key).expect("append");
    assert_eq!(checkpoint_count(&log), 0);
    for index in 1..CHECKPOINT_INTERVAL {
        log.append(tick(index), &key).expect("append");
    }
    assert_eq!(checkpoint_count(&log), 1);
    for index in CHECKPOINT_INTERVAL..CHECKPOINT_INTERVAL.checked_add(2).expect("range") {
        log.append(tick(index), &key).expect("append");
    }
    assert_eq!(checkpoint_count(&log), 1);
}

/// [WIRE-05] Tampering between two checkpoints is rejected.
#[test]
fn tampering_between_checkpoints_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (source, _, key) = anchored_interval(dir.path());
    let target = dir.path().join("tampered.db");
    tamper(
        &source,
        &target,
        &format!(
            "DROP TRIGGER immutable_audit; \
             UPDATE audit SET payload=zeroblob(9) WHERE sequence=32; \
             {IMMUTABLE_AUDIT}"
        ),
    );
    assert!(FlightLog::open(&target, &key).is_err());
}
/// [WIRE-05] The seal checkpoint is terminal for both audit and checkpoint rows.
#[test]
fn seal_checkpoint_is_terminal() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    log.append(tick(0), &key).expect("append");
    log.seal(SEAL, &key).expect("seal");
    assert!(log.append(tick(1), &key).is_err());
    for sql in [
        "INSERT INTO audit(sequence,prev_hash,entry_hash,payload,mac) \
         VALUES(99,zeroblob(32),zeroblob(32),zeroblob(1),zeroblob(32))",
        "INSERT INTO checkpoint(sequence,entry_hash,mac) VALUES(99,zeroblob(32),zeroblob(32))",
    ] {
        assert!(log.connection.execute(sql, []).is_err(), "{sql}");
    }
}
/// [WIRE-05] A stale checkpoint MAC rejects an otherwise rewritten chain.
#[test]
fn checkpoint_mac_is_verified() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("source.db");
    let key = sealed(&source);
    let target = dir.path().join("checkpoint.db");
    tamper(
        &source,
        &target,
        &format!(
            "DROP TRIGGER immutable_checkpoint; \
             UPDATE checkpoint SET mac=zeroblob(32); \
             {IMMUTABLE_CHECKPOINT}"
        ),
    );
    assert!(FlightLog::open(&target, &key).is_err());
}
/// [WIRE-05] Missing, extra or misordered checkpoints are rejected.
#[test]
fn checkpoint_gaps_duplicates_and_misordering_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (source, _, key) = anchored_interval(dir.path());
    FlightLog::open(&source, &key).expect("control");
    let cases = [
        (
            "missing-periodic",
            format!(
                "DROP TRIGGER retain_checkpoint; \
                 DELETE FROM checkpoint WHERE sequence=64; \
                 {RETAIN_CHECKPOINT}"
            ),
        ),
        (
            "missing-terminal",
            format!(
                "DROP TRIGGER retain_checkpoint; \
                 DELETE FROM checkpoint WHERE sequence=65; \
                 {RETAIN_CHECKPOINT}"
            ),
        ),
        (
            "extra",
            format!(
                "DROP TRIGGER sealed_checkpoint; \
                 INSERT INTO checkpoint(sequence,entry_hash,mac) VALUES(32,zeroblob(32),zeroblob(32)); \
                 {SEALED_CHECKPOINT}"
            ),
        ),
        (
            "duplicate-binding",
            format!(
                "DROP TRIGGER retain_checkpoint; \
                 DROP TRIGGER sealed_checkpoint; \
                 DELETE FROM checkpoint WHERE sequence=65; \
                 INSERT INTO checkpoint(sequence,entry_hash,mac) \
                 SELECT 65,entry_hash,mac FROM checkpoint WHERE sequence=64; \
                 {RETAIN_CHECKPOINT} {SEALED_CHECKPOINT}"
            ),
        ),
        (
            "misordered",
            format!(
                "DROP TRIGGER immutable_checkpoint; \
                 UPDATE checkpoint SET entry_hash=(SELECT entry_hash FROM audit WHERE sequence=65) \
                 WHERE sequence=64; \
                 {IMMUTABLE_CHECKPOINT}"
            ),
        ),
    ];
    for (label, sql) in cases {
        let target = dir.path().join(format!("{label}.db"));
        tamper(&source, &target, &sql);
        assert!(FlightLog::open(&target, &key).is_err(), "{label}");
    }
}
