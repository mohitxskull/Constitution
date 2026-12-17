//! External witness anchoring, rollback rejection and reconciliation.

use std::io::Write;

use demo_ports::PortErrorKind;

use super::super::audit::CHECKPOINT_INTERVAL;
use super::super::{AuditWitness, FlightLog};
use super::support::{
    IMMUTABLE_AUDIT, SEAL, actions, anchored, anchored_interval, append_ticks, config, key, tamper,
    tamper_witness,
};

/// [WIRE-05] The external witness anchors the sealed checkpoint.
#[test]
fn witness_anchors_the_sealed_checkpoint() {
    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored(dir.path());
    let witness = AuditWitness::open(&witness_path).expect("witness");
    let record = witness.latest().expect("latest").expect("record");
    assert_eq!(record.sequence(), 7, "six actions plus seal");
    let session = FlightLog::open_with_witness(&path, &key, &witness).expect("anchored open");
    assert_eq!(session.actions(), actions());
    FlightLog::open(&path, &key).expect("plain open ignores the witness");
}

/// [WIRE-05] A truncated or malformed witness tail is never trusted.
#[test]
fn witness_rejects_truncated_or_malformed_tail() {
    for (label, truncate, corrupt) in [("truncated", true, false), ("malformed", false, true)] {
        let dir = tempfile::tempdir().expect("dir");
        let (path, witness_path, key) = anchored(dir.path());
        tamper_witness(&witness_path, |bytes| {
            if truncate {
                bytes.pop();
            }
            if corrupt {
                for byte in bytes.iter_mut().take(8) {
                    *byte = 0;
                }
            }
        });
        let witness = AuditWitness::open(&witness_path).expect("witness");
        assert!(witness.latest().is_err(), "{label}");
        assert!(
            FlightLog::open_with_witness(&path, &key, &witness).is_err(),
            "{label}"
        );
    }
}

/// [WIRE-05] Rollback and over-advance of the witness are rejected.
#[test]
fn witness_rollback_and_ahead_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored(dir.path());
    std::fs::write(&witness_path, b"").expect("rollback");
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    witness.anchor(1, &[0; 32], &[0; 32]).expect("older record");
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());

    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored(dir.path());
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    witness.anchor(8, &[0; 32], &[0; 32]).expect("ahead record");
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());
}

/// [WIRE-05] A witness MAC mismatch and a missing witness are rejected.
#[test]
fn witness_mac_mismatch_and_missing_file_are_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored(dir.path());
    tamper_witness(&witness_path, |bytes| {
        if let Some(byte) = bytes.get_mut(40) {
            *byte = !*byte;
        }
    });
    let witness = AuditWitness::open(&witness_path).expect("witness");
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());
    std::fs::remove_file(&witness_path).expect("remove witness");
    assert!(witness.latest().is_err());
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());
}

/// [WIRE-05] Witness files are owner-only regular files, never symlinks.
#[cfg(unix)]
#[test]
fn witness_rejects_insecure_permissions_and_symlinks() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("witness.bin");
    AuditWitness::create(&path).expect("create");
    let mode = std::fs::metadata(&path)
        .expect("metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).expect("mode");
    assert!(AuditWitness::open(&path).is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
    let link = dir.path().join("link.bin");
    std::os::unix::fs::symlink(&path, &link).expect("symlink");
    assert!(AuditWitness::open(&link).is_err());
}

/// [WIRE-05] A failed witness append leaves a committed but unanchored checkpoint.
#[test]
fn seal_reports_unanchored_checkpoint() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let witness = AuditWitness::create(&witness_path).expect("witness");
    let key = key();
    let mut log = FlightLog::create_with_witness(&path, config(), witness).expect("create");
    log.append(actions().into_iter().next().expect("action"), &key)
        .expect("append");
    std::fs::remove_file(&witness_path).expect("remove witness");
    let error = log.seal(SEAL, &key).expect_err("unanchored");
    assert_eq!(error.kind(), PortErrorKind::Ambiguous);
    assert_eq!(error.code(), 109);
    drop(log);
    FlightLog::open(&path, &key).expect("checkpoint committed");
}
/// [WIRE-05] A witness rolled back to an older checkpoint is a specific failure.
#[test]
fn witness_rollback_to_older_checkpoint_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored_interval(dir.path());
    tamper_witness(&witness_path, |bytes| bytes.truncate(72));
    let witness = AuditWitness::open(&witness_path).expect("witness");
    let error = FlightLog::open_with_witness(&path, &key, &witness).expect_err("rollback");
    assert_eq!(error.kind(), PortErrorKind::Ambiguous);
    assert_eq!(error.code(), 110);
}

/// [WIRE-05] An unanchored checkpoint is rejected, then reconciled by appending.
#[test]
fn unanchored_checkpoint_is_rejected_then_reconciled() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key = key();
    let witness = AuditWitness::create(&witness_path).expect("witness");
    let mut log = FlightLog::create_with_witness(&path, config(), witness).expect("create");
    append_ticks(&mut log, &key, CHECKPOINT_INTERVAL);
    log.seal(SEAL, &key).expect("seal");
    tamper_witness(&witness_path, |bytes| bytes.truncate(72));
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    let error = FlightLog::open_with_witness(&path, &key, &witness).expect_err("unanchored");
    assert_eq!(error.code(), 110);
    assert_eq!(
        log.reconcile_witness(&mut witness, &key)
            .expect("reconcile"),
        1
    );
    FlightLog::open_with_witness(&path, &key, &witness).expect("anchored");
    witness.anchor(66, &[0; 32], &[0; 32]).expect("ahead");
    assert!(log.reconcile_witness(&mut witness, &key).is_err());
}

/// [WIRE-05] A crashed session reconciles from its path only after chain verification.
#[test]
fn path_reconcile_reanchors_after_crash_and_rejects_tampering() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key = key();
    let witness = AuditWitness::create(&witness_path).expect("witness");
    let mut log = FlightLog::create_with_witness(&path, config(), witness).expect("create");
    append_ticks(&mut log, &key, CHECKPOINT_INTERVAL);
    log.seal(SEAL, &key).expect("seal");
    log.close().expect("close");
    // Simulate a crash between the checkpoint commit and its witness append.
    tamper_witness(&witness_path, |bytes| bytes.truncate(72));
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    assert_eq!(
        FlightLog::reconcile(&path, &mut witness, &key).expect("reconcile"),
        1
    );
    FlightLog::open_with_witness(&path, &key, &witness).expect("anchored");
    let tampered = dir.path().join("tampered.db");
    tamper(
        &path,
        &tampered,
        &format!(
            "DROP TRIGGER immutable_audit; UPDATE audit SET payload=zeroblob(9) WHERE sequence=1; {IMMUTABLE_AUDIT}"
        ),
    );
    let before = std::fs::read(&witness_path).expect("witness bytes");
    assert!(FlightLog::reconcile(&tampered, &mut witness, &key).is_err());
    assert_eq!(
        std::fs::read(&witness_path).expect("witness bytes"),
        before,
        "a rejected chain never grows the witness"
    );
}

/// [WIRE-05] An empty unsealed session reconciles zero checkpoints.
#[test]
fn empty_unsealed_session_reconciles_nothing() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key = key();
    let mut log = FlightLog::create(&path, config()).expect("create");
    let mut witness = AuditWitness::create(&witness_path).expect("witness");
    assert_eq!(
        log.reconcile_witness(&mut witness, &key)
            .expect("reconcile"),
        0
    );
}

/// [WIRE-05] A witness ahead of the database is rejected.
#[test]
fn witness_ahead_is_rejected() {
    let dir = tempfile::tempdir().expect("dir");
    let (path, witness_path, key) = anchored_interval(dir.path());
    let mut witness = AuditWitness::open(&witness_path).expect("witness");
    witness.anchor(66, &[0; 32], &[0; 32]).expect("ahead");
    assert!(FlightLog::open_with_witness(&path, &key, &witness).is_err());
}
/// [WIRE-05] A torn witness tail is rejected and never extended.
#[test]
fn torn_witness_tail_is_rejected_and_not_extended() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("witness.bin");
    let mut witness = AuditWitness::create(&path).expect("witness");
    witness.anchor(1, &[1; 32], &[2; 32]).expect("first");
    let complete = std::fs::metadata(&path).expect("metadata").len();
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("append")
        .write_all(&[0_u8; 40])
        .expect("torn suffix");
    assert!(witness.latest().is_err(), "torn tail");
    assert!(
        witness.anchor(2, &[3; 32], &[4; 32]).is_err(),
        "a torn tail is never extended"
    );
    std::fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .expect("repair")
        .set_len(complete)
        .expect("truncate incomplete suffix");
    assert_eq!(
        witness
            .latest()
            .expect("latest")
            .expect("record")
            .sequence(),
        1
    );
    assert!(
        witness.anchor(1, &[3; 32], &[4; 32]).is_err(),
        "non-monotonic sequence"
    );
    witness.anchor(2, &[3; 32], &[4; 32]).expect("monotonic");
    assert_eq!(std::fs::metadata(&path).expect("metadata").len(), 144);
    assert_eq!(
        witness
            .latest()
            .expect("latest")
            .expect("record")
            .sequence(),
        2
    );
}
