//! `[STOR-05]` `[EXT-03]` Offline upgrade and verification of an N-1 snapshot.
//!
//! Fixture provenance: `fixtures/flight_v1_snapshot.db` is deterministic `SQLite`
//! output from the ledger plus `flight_0001_initial.sql` artifacts, one session
//! row, two encoded actions and one seal row, with `application_id` set to the
//! flight adapter id and `user_version=1` in `journal_mode=delete`. Regenerating
//! the same script with the same `SQLite` build reproduces identical bytes.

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

fn text(path: &Path) -> Result<&str, Box<dyn Error>> {
    path.to_str().ok_or_else(|| "non-utf8 path".into())
}

fn version(path: &Path) -> Result<i64, Box<dyn Error>> {
    let connection = rusqlite::Connection::open(path)?;
    Ok(connection.pragma_query_one(None, "user_version")?)
}

fn object_count(path: &Path, name: &str) -> Result<i64, Box<dyn Error>> {
    let connection = rusqlite::Connection::open(path)?;
    Ok(connection.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE name=?1",
        [name],
        |row| row.get(0),
    )?)
}

#[test]
fn legacy_snapshot_upgrades_and_preserves_rows() -> TestResult {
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
    assert!(output.status.success(), "{output:?}");
    assert_eq!(version(&path)?, 3);
    assert_eq!(object_count(&path, "audit")?, 1);
    assert_eq!(object_count(&path, "checkpoint")?, 1);
    let connection = rusqlite::Connection::open(&path)?;
    let actions: i64 =
        connection.query_row("SELECT count(*) FROM actions", [], |row| row.get(0))?;
    let seals: i64 = connection.query_row("SELECT count(*) FROM seal", [], |row| row.get(0))?;
    let sessions: i64 =
        connection.query_row("SELECT count(*) FROM session", [], |row| row.get(0))?;
    assert_eq!((actions, seals, sessions), (2, 1, 1));
    Ok(())
}

#[test]
fn re_upgrade_is_idempotent() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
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
    assert_eq!(version(&path)?, 3);
    Ok(())
}

#[test]
fn checksum_mismatch_is_rejected() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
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
    let path = snapshot(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    rusqlite::Connection::open(&path)?.pragma_update(None, "user_version", 4)?;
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
fn dry_run_performs_no_writes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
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
    assert_eq!(object_count(&path, "audit")?, 0);
    Ok(())
}

#[test]
fn json_envelope_carries_the_result_field() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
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
    assert!(stdout.contains("\"target_version\":3"), "{stdout}");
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
fn verification_accepts_current_schema_and_rejects_legacy() -> TestResult {
    let dir = tempfile::tempdir()?;
    let legacy = snapshot(dir.path(), "legacy.db")?;
    let key = key_file(dir.path())?;
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&legacy)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert_eq!(output.status.code(), Some(5), "legacy is not current");
    let current = snapshot(dir.path(), "current.db")?;
    let upgrade = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&current)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(upgrade.status.success(), "{upgrade:?}");
    let output = invoke(&[
        "flight",
        "verify",
        "--database-path",
        text(&current)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[test]
fn backup_verification_accepts_a_match_and_rejects_tampering() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = snapshot(dir.path(), "flight.db")?;
    let key = key_file(dir.path())?;
    let upgrade = invoke(&[
        "flight",
        "upgrade",
        "--database-path",
        text(&path)?,
        "--audit-key-file",
        text(&key)?,
    ])?;
    assert!(upgrade.status.success(), "{upgrade:?}");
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
