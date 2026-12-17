//! `[STOR-05]` `[EXT-03]` Offline upgrade and verification of the current schema.
//!
//! `fixtures/flight_v1_snapshot.db` is a pre-squash v1 snapshot: deterministic
//! `SQLite` output from the ledger plus the original `flight_0001_initial.sql`,
//! one session row, two encoded actions and one seal row, with `application_id`
//! set to the flight adapter id and `user_version=1` in `journal_mode=delete`.
//! It is retained as an incompatible-database corpus: the squashed adapter must
//! reject it because its recorded migration checksum no longer matches, and an
//! old database is regenerated rather than retrofitted.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

type TestResult = Result<(), Box<dyn Error>>;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/flight_v1_snapshot.db")
}

fn invoke(args: &[&str]) -> Result<Output, std::io::Error> {
    Command::new(env!("CARGO_BIN_EXE_demo-migrate"))
        .args(args)
        .output()
}

fn snapshot(dir: &Path, name: &str) -> Result<PathBuf, std::io::Error> {
    let path = dir.join(name);
    std::fs::copy(fixture(), &path)?;
    Ok(path)
}

fn key_file(dir: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.join("audit.key");
    std::fs::write(&path, [7_u8; 32])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    }
    Ok(path)
}

/// Create one sealed, current-version flight journal with a single action.
fn sealed_current(dir: &Path, name: &str) -> Result<PathBuf, Box<dyn Error>> {
    use demo_adapter_sqlite::{AuditKey, FlightAction, FlightConfig, FlightLog};
    use demo_core::MonotonicNanos;
    use demo_ports::InboundEvent;

    let path = dir.join(name);
    let key = AuditKey::from_file(&key_file(dir)?)?;
    let bounds = FlightConfig::try_new(4, 100, MonotonicNanos::new(1))?;
    let mut log = FlightLog::create(&path, bounds)?;
    log.append(
        FlightAction::Step {
            now: MonotonicNanos::new(2),
            event: InboundEvent::Tick,
        },
        &key,
    )?;
    log.seal(&[1_u8; 15], &key)?;
    log.close()?;
    Ok(path)
}

fn text(path: &Path) -> Result<&str, Box<dyn Error>> {
    path.to_str().ok_or_else(|| "non-utf8 path".into())
}

fn version(path: &Path) -> Result<i64, Box<dyn Error>> {
    let connection = rusqlite::Connection::open(path)?;
    Ok(connection.pragma_query_one(None, "user_version")?)
}

/// A v1 snapshot recorded under the retired migration history is rejected.
#[test]
fn pre_squash_snapshot_is_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    Ok(())
}

/// With one migration the `N - 1` database is empty; the binary upgrades and verifies it.
#[test]
fn empty_database_upgrades_to_current() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("empty.db");
    std::fs::write(&path, [])?;
    let key = key_file(dir.path())?;
    for verb in ["upgrade", "verify"] {
        let output = invoke(&[
            "flight",
            verb,
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&key)?,
        ])?;
        assert!(output.status.success(), "{verb}: {output:?}");
    }
    assert_eq!(version(&path)?, 1);
    Ok(())
}

#[test]
fn re_upgrade_is_idempotent() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    for _ in 0..2 {
        let output = invoke(&[
            "flight",
            "upgrade",
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&key)?,
        ])?;
        assert!(output.status.success(), "{output:?}");
    }
    assert_eq!(version(&path)?, 1);
    Ok(())
}

#[test]
fn checksum_mismatch_is_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    rusqlite::Connection::open(&path)?.execute_batch(
        "DROP TRIGGER immutable_migration;
         UPDATE schema_migrations SET checksum=zeroblob(32);",
    )?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    Ok(())
}

#[test]
fn future_version_is_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    for future in [2_i64, 3] {
        let path = sealed_current(dir.path(), &format!("flight-{future}.db"))?;
        rusqlite::Connection::open(&path)?.pragma_update(None, "user_version", future)?;
        let output = invoke(&[
            "flight",
            "upgrade",
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&key)?,
        ])?;
        assert_eq!(output.status.code(), Some(5), "user_version={future}");
    }
    Ok(())
}

#[test]
fn dry_run_performs_no_writes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--dry-run",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(output.status.success(), "{output:?}");
    assert_eq!(version(&path)?, 1);
    let connection = rusqlite::Connection::open(&path)?;
    let recorded: i64 =
        connection.query_row("SELECT count(*) FROM schema_migrations", [], |row| {
            row.get(0)
        })?;
    assert_eq!(recorded, 1, "dry run applies no migration");
    Ok(())
}

#[test]
fn json_envelope_carries_the_result_field() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--output",
        "json",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8(output.stdout)?;
    assert!(stdout.contains("\"ok\":true"), "{stdout}");
    assert!(stdout.contains("\"result\":"), "{stdout}");
    assert!(stdout.contains("\"target_version\":1"), "{stdout}");
    Ok(())
}

#[test]
fn missing_flags_are_usage_errors() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
    let missing_key = invoke(&["flight", "upgrade", "--database-path", text(&path)?])?;
    assert_eq!(missing_key.status.code(), Some(2), "{missing_key:?}");
    let missing_database = invoke(&["intent", "verify"])?;
    assert_eq!(
        missing_database.status.code(),
        Some(2),
        "{missing_database:?}"
    );
    Ok(())
}

#[test]
fn missing_or_invalid_key_file_is_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
    let absent = dir.path().join("absent.key");
    let output = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&absent)?,
    ])?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let wrong = dir.path().join("short.key");
    std::fs::write(&wrong, [1_u8; 31])?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&wrong)?,
    ])?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    Ok(())
}

#[cfg(unix)]
#[test]
fn world_readable_key_file_is_rejected() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644))?;
    let output = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    Ok(())
}

#[test]
fn verification_accepts_current_schema_and_rejects_pre_squash() -> TestResult {
    let dir = tempfile::tempdir()?;
    let current = sealed_current(dir.path(), "current.db")?;
    let key = key_file(dir.path())?;
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&current)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(output.status.success(), "{output:?}");
    let pre_squash = snapshot(dir.path(), "pre_squash.db")?;
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&pre_squash)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(
        output.status.code(),
        Some(5),
        "a pre-squash database is not current"
    );
    Ok(())
}

#[test]
fn backup_verification_accepts_a_match_and_rejects_tampering() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let backup = dir.path().join("backup.db");
    std::fs::copy(&path, &backup)?;
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&path)?,
        "--backup-path",
        text(&backup)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(output.status.success(), "{output:?}");
    rusqlite::Connection::open(&backup)?.execute_batch("DROP TRIGGER retain_action;")?;
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&path)?,
        "--backup-path",
        text(&backup)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(output.status.code(), Some(5), "{output:?}");
    Ok(())
}

/// [WIRE-05] `flight verify` and `flight upgrade` authenticate the audit chain with the key.
#[test]
fn keyed_upgrade_and_verify_reject_a_tampered_audit_chain() -> TestResult {
    use demo_adapter_sqlite::{AuditKey, FlightAction, FlightConfig, FlightLog};
    use demo_core::MonotonicNanos;
    use demo_ports::InboundEvent;

    let dir = tempfile::tempdir()?;
    let path = dir.path().join("audited.db");
    let key_path = key_file(dir.path())?;
    let key = AuditKey::from_file(&key_path)?;
    {
        let bounds = FlightConfig::try_new(4, 100, MonotonicNanos::new(1))?;
        let mut log = FlightLog::create(&path, bounds)?;
        log.append(
            FlightAction::Step {
                now: MonotonicNanos::new(2),
                event: InboundEvent::Tick,
            },
            &key,
        )?;
        log.seal(&[1_u8; 15], &key)?;
    }
    for verb in ["upgrade", "verify"] {
        let output = invoke(&[
            "flight",
            verb,
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&key_path)?,
        ])?;
        assert!(output.status.success(), "control {verb}: {output:?}");
    }
    let wrong = dir.path().join("wrong.key");
    std::fs::write(&wrong, [9_u8; 32])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrong, std::fs::Permissions::from_mode(0o600))?;
    }
    for verb in ["upgrade", "verify"] {
        let output = invoke(&[
            "flight",
            verb,
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&wrong)?,
        ])?;
        assert_eq!(
            output.status.code(),
            Some(3),
            "wrong key is an auth denial, {verb}: {output:?}"
        );
    }
    rusqlite::Connection::open(&path)?.execute_batch(
        "DROP TRIGGER immutable_checkpoint;
         UPDATE checkpoint SET mac=zeroblob(32);
         CREATE TRIGGER immutable_checkpoint BEFORE UPDATE ON checkpoint
         BEGIN SELECT RAISE(ABORT,'immutable'); END;",
    )?;
    for verb in ["upgrade", "verify"] {
        let output = invoke(&[
            "flight",
            verb,
            "--database-path",
            text(&path)?,
            "--audit-key-file",
            text(&key_path)?,
        ])?;
        assert_eq!(output.status.code(), Some(3), "tampered {verb}: {output:?}");
    }
    Ok(())
}

/// `[CLI-02]` `[CLI-05]` Every failing invocation writes one envelope before exiting.
#[test]
fn every_failure_exit_emits_an_envelope_in_both_modes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = sealed_current(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let tampered = dir.path().join("tampered.db");
    std::fs::copy(&path, &tampered)?;
    rusqlite::Connection::open(&tampered)?.execute_batch(
        "DROP TRIGGER immutable_migration;
         UPDATE schema_migrations SET checksum=zeroblob(32);",
    )?;
    let absent = dir.path().join("absent.key");
    let cases: &[(&[&str], i32)] = &[
        (&["intent", "verify"], 2),
        (
            &[
                "flight",
                "upgrade",
                "--database-path",
                text(&path)?,
                "--audit-key-file",
                text(&absent)?,
            ],
            3,
        ),
        (
            &[
                "flight",
                "upgrade",
                "--database-path",
                text(&tampered)?,
                "--audit-key-file",
                text(&key)?,
            ],
            5,
        ),
    ];
    for json in [false, true] {
        for (args, expected) in cases {
            let mut full = args.to_vec();
            if json {
                full.extend(["--output", "json"]);
            }
            let output = invoke(&full)?;
            assert_eq!(
                output.status.code(),
                Some(*expected),
                "{args:?} json={json}"
            );
            let (stream, label) = if json {
                (&output.stdout, "stdout")
            } else {
                (&output.stderr, "stderr")
            };
            let envelope = String::from_utf8_lossy(stream);
            assert!(
                !envelope.trim().is_empty(),
                "{label} must carry the envelope for {args:?} json={json}"
            );
            if json {
                assert!(envelope.contains("\"ok\":false"), "{envelope}");
                assert!(envelope.contains("\"remediation\":"), "{envelope}");
            }
        }
    }
    Ok(())
}

/// Create one sealed flight journal anchored to a fresh external witness.
///
/// `action_count` drives how many checkpoints exist: a periodic checkpoint every
/// 64 actions plus the terminal seal checkpoint.
fn anchored_journal(
    dir: &Path,
    label: &str,
    action_count: u64,
) -> Result<(PathBuf, PathBuf, PathBuf), Box<dyn Error>> {
    use demo_adapter_sqlite::{AuditKey, AuditWitness, FlightAction, FlightConfig, FlightLog};
    use demo_core::MonotonicNanos;
    use demo_ports::InboundEvent;

    let path = dir.join(format!("{label}.db"));
    let witness_path = dir.join(format!("{label}.witness"));
    let key_path = dir.join(format!("{label}.key"));
    std::fs::write(&key_path, [7_u8; 32])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))?;
    }
    let key = AuditKey::from_file(&key_path)?;
    let bounds = FlightConfig::try_new(4, 100, MonotonicNanos::new(1))?;
    let witness = AuditWitness::create(&witness_path)?;
    let mut log = FlightLog::create_with_witness(&path, bounds, witness)?;
    for index in 0..action_count {
        log.append(
            FlightAction::Step {
                now: MonotonicNanos::new(index),
                event: InboundEvent::Tick,
            },
            &key,
        )?;
    }
    log.seal(&[1_u8; 15], &key)?;
    log.close()?;
    Ok((path, witness_path, key_path))
}

/// Invoke one flight verb, optionally with an external witness path.
fn invoke_flight(
    verb: &str,
    database: &Path,
    key: &Path,
    witness: Option<&Path>,
) -> Result<Output, Box<dyn Error>> {
    let mut args = vec![
        String::from("flight"),
        String::from(verb),
        String::from("--database-path"),
        text(database)?.to_owned(),
        String::from("--audit-key-file"),
        text(key)?.to_owned(),
    ];
    if let Some(witness) = witness {
        args.push(String::from("--witness-path"));
        args.push(text(witness)?.to_owned());
    }
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    Ok(invoke(&borrowed)?)
}

/// `[WIRE-05]` A matching witness authenticates both upgrade and verify.
#[test]
fn witness_match_authenticates_upgrade_and_verify() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (path, witness, key) = anchored_journal(dir.path(), "match", 1)?;
    for verb in ["upgrade", "verify"] {
        let output = invoke_flight(verb, &path, &key, Some(&witness))?;
        assert!(output.status.success(), "{verb}: {output:?}");
    }
    Ok(())
}

/// `[WIRE-05]` A witness record that no longer matches the checkpoint is denied.
#[test]
fn witness_mismatch_is_denied() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (path, witness, key) = anchored_journal(dir.path(), "mismatch", 1)?;
    let mut bytes = std::fs::read(&witness)?;
    let last = bytes.last_mut().ok_or("empty witness")?;
    *last ^= 0xFF;
    std::fs::write(&witness, bytes)?;
    for verb in ["upgrade", "verify"] {
        let output = invoke_flight(verb, &path, &key, Some(&witness))?;
        assert_eq!(output.status.code(), Some(3), "{verb}: {output:?}");
    }
    Ok(())
}

/// `[WIRE-05]` A missing witness is a denial: verification never creates one.
#[test]
fn missing_witness_is_denied() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (path, witness, key) = anchored_journal(dir.path(), "missing", 1)?;
    std::fs::remove_file(&witness)?;
    for verb in ["upgrade", "verify"] {
        let output = invoke_flight(verb, &path, &key, Some(&witness))?;
        assert_eq!(output.status.code(), Some(3), "{verb}: {output:?}");
    }
    Ok(())
}

/// `[WIRE-05]` A witness rolled back to nothing is re-anchored from the verified chain.
#[test]
fn witness_rollback_is_reconciled() -> TestResult {
    use demo_adapter_sqlite::AuditWitness;

    let dir = tempfile::tempdir()?;
    let (path, witness_path, key) = anchored_journal(dir.path(), "rollback", 64)?;
    std::fs::write(&witness_path, b"")?;
    let output = invoke_flight("verify", &path, &key, Some(&witness_path))?;
    assert!(output.status.success(), "{output:?}");
    let witness = AuditWitness::open(&witness_path)?;
    assert!(
        witness.latest()?.is_some(),
        "terminal checkpoint re-anchored"
    );
    Ok(())
}

/// `[WIRE-05]` A terminal checkpoint committed without its witness append is reconciled.
#[test]
fn unanchored_terminal_checkpoint_is_reconciled() -> TestResult {
    use demo_adapter_sqlite::AuditWitness;

    let dir = tempfile::tempdir()?;
    let (path, witness_path, key) = anchored_journal(dir.path(), "unanchored", 64)?;
    let bytes = std::fs::read(&witness_path)?;
    let retained = bytes.len().checked_sub(72).ok_or("short witness")?;
    let prefix = bytes.get(..retained).ok_or("short witness")?;
    std::fs::write(&witness_path, prefix)?;
    let output = invoke_flight("upgrade", &path, &key, Some(&witness_path))?;
    assert!(output.status.success(), "{output:?}");
    let witness = AuditWitness::open(&witness_path)?;
    assert!(witness.latest()?.is_some(), "missing checkpoint appended");
    Ok(())
}

/// `[SEC-03]` `[WIRE-05]` Witness custody and format fail before the audit key is opened.
#[cfg(unix)]
#[test]
fn bad_witness_is_rejected_before_key_custody() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let assert_witness_first = |path: &Path, witness: &Path| -> TestResult {
        let absent_key = path.with_extension("absent.key");
        let output = invoke_flight("verify", path, &absent_key, Some(witness))?;
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("witness"), "{stderr}");
        assert!(!stderr.contains("audit key"), "{stderr}");
        Ok(())
    };
    let dir = tempfile::tempdir()?;
    let (path, witness, _key) = anchored_journal(dir.path(), "custody", 1)?;
    std::fs::set_permissions(&witness, std::fs::Permissions::from_mode(0o644))?;
    assert_witness_first(&path, &witness)?;

    let dir = tempfile::tempdir()?;
    let (path, witness, _key) = anchored_journal(dir.path(), "torn", 1)?;
    let mut bytes = std::fs::read(&witness)?;
    bytes.push(0);
    std::fs::write(&witness, bytes)?;
    assert_witness_first(&path, &witness)
}

/// `[CLI-01]` The witness flag belongs only to flight commands and never to a dry run.
#[test]
fn witness_flag_is_rejected_where_it_cannot_apply() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (path, witness, key) = anchored_journal(dir.path(), "scope", 1)?;
    let output = invoke(&[
        "intent",
        "verify",
        "--database-path",
        text(&path)?,
        "--witness-path",
        text(&witness)?,
    ])?;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    let output = invoke(&[
        "flight",
        "upgrade",
        "--dry-run",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
        "--witness-path",
        text(&witness)?,
    ])?;
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    Ok(())
}
