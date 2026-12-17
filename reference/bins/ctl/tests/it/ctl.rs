//! CLI UX and security contract tests (`[CLI-01]`–`[CLI-05]`, `[SEC-03]`).

use std::fs;
use std::process::Command;

fn write_key(
    dir: &std::path::Path,
    mode: u32,
) -> Result<std::path::PathBuf, Box<dyn std::error::Error>> {
    let path = dir.join("audit.key");
    fs::write(&path, [7_u8; 32])?;
    set_mode(&path, mode)?;
    Ok(path)
}

#[cfg(unix)]
fn set_mode(path: &std::path::Path, mode: u32) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    Ok(())
}

#[cfg(not(unix))]
fn set_mode(_path: &std::path::Path, _mode: u32) -> Result<(), Box<dyn std::error::Error>> {
    Ok(())
}

/// Run one flight-recording step, optionally anchoring it in an external witness.
fn invoke_flight(
    path: &std::path::Path,
    key: &std::path::Path,
    witness: Option<&std::path::Path>,
) -> std::io::Result<std::process::Output> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_demo-ctl"));
    command
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(path)
        .arg("--audit-key-file")
        .arg(key);
    if let Some(witness) = witness {
        command.arg("--witness-path").arg(witness);
    }
    command.output()
}

#[test]
fn ctl_dry_run_json_emits_versioned_envelope_on_stdout() {
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "100",
            "--dry-run",
            "--output",
            "json",
        ])
        .output()
        .expect("demo-ctl binary executes");
    assert!(output.status.success(), "dry-run must exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("\"schema_version\":1") && stdout.contains("\"dry_run\":true"),
        "unexpected JSON stdout: {stdout}"
    );
    assert!(
        output.stderr.is_empty(),
        "stderr must stay clean on success"
    );
}

#[test]
fn ctl_force_flag_with_json_emits_remediation_envelope_and_exits_2() {
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "100",
            "--output",
            "json",
            "--force",
        ])
        .output()
        .expect("demo-ctl binary executes");
    assert_eq!(output.status.code(), Some(2), "--force must exit 2");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("\"ok\":false") && stdout.contains("\"remediation\":"),
        "JSON error envelope must include remediation: {stdout}"
    );
}

#[test]
fn ctl_version_includes_semver_git_sha_target_and_rustc() {
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args(["--version"])
        .output()
        .expect("demo-ctl binary executes");
    assert!(output.status.success(), "--version must exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("rustc") && stdout.contains(env!("CARGO_PKG_VERSION")),
        "version banner missing required metadata: {stdout}"
    );
}

#[test]
fn ctl_completions_generate_runs_zero_io() {
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args(["completions", "generate", "bash"])
        .output()
        .expect("demo-ctl binary executes");
    assert!(output.status.success(), "completions must exit 0");
    let stdout = String::from_utf8(output.stdout).expect("utf-8 stdout");
    assert!(
        stdout.contains("complete -F _demo_ctl demo-ctl"),
        "unexpected bash completion script: {stdout}"
    );
}

#[cfg(unix)]
#[test]
fn ctl_rejects_world_readable_confirm_token_file_with_exit_3() {
    use std::os::unix::fs::PermissionsExt;

    let token_path = std::env::temp_dir().join(format!(
        "demo_ctl_insecure_token_{}.txt",
        std::process::id()
    ));
    fs::write(&token_path, "dummy-token").expect("write temp token file");
    fs::set_permissions(&token_path, fs::Permissions::from_mode(0o644))
        .expect("set 0644 permissions");

    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "100",
            "--confirm-token-file",
            token_path.to_str().expect("utf-8 temp path"),
        ])
        .output()
        .expect("demo-ctl binary executes");
    fs::remove_file(&token_path).expect("cleanup temp token file");
    assert_eq!(
        output.status.code(),
        Some(3),
        "insecure 0644 token file must exit 3"
    );
}

#[cfg(unix)]
#[test]
fn ctl_rejects_owner_only_confirm_token_with_invalid_content() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().expect("dir");
    let token_path = dir.path().join("token.txt");
    fs::write(&token_path, "dummy-token").expect("write token file");
    fs::set_permissions(&token_path, fs::Permissions::from_mode(0o600))
        .expect("set 0600 permissions");

    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "100",
            "--confirm-token-file",
            token_path.to_str().expect("utf-8 temp path"),
        ])
        .output()
        .expect("demo-ctl binary executes");
    assert_eq!(
        output.status.code(),
        Some(3),
        "owner-only but malformed token must exit 3"
    );
    assert!(token_path.exists(), "a rejected token is not consumed");
}

#[test]
fn ctl_excess_step_denied_in_preview_and_execution() {
    for preview in [true, false] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_demo-ctl"));
        command.args(["actuator", "step", "--step-mm", "251", "--output", "json"]);
        if preview {
            command.arg("--dry-run");
        }
        let result = command.output().expect("invoke CLI");
        assert_eq!(result.status.code(), Some(3), "policy denial is exit 3");
        let diagnostic = String::from_utf8(result.stdout).expect("UTF-8");
        assert!(diagnostic.contains("PolicyDenied"), "{diagnostic}");
        assert_eq!(result.stderr, []);
    }
}

/// `[CLI-02]` `[CLI-05]` Every failing invocation writes one envelope before exiting.
#[test]
fn every_failure_exit_emits_an_envelope_in_both_modes() {
    let dir = tempfile::tempdir().expect("dir");
    let absent_token = dir.path().join("absent-token");
    let absent_journal = dir.path().join("absent").join("journal.db");
    let (absent_token, absent_journal) = (
        absent_token.to_str().expect("utf-8"),
        absent_journal.to_str().expect("utf-8"),
    );
    let cases: &[(&[&str], i32)] = &[
        (&["actuator", "step"], 2),
        (
            &[
                "actuator",
                "step",
                "--step-mm",
                "10",
                "--flight-path",
                "x.db",
            ],
            2,
        ),
        (&["actuator", "step", "--step-mm", "251"], 3),
        (
            &[
                "actuator",
                "step",
                "--step-mm",
                "10",
                "--confirm-token-file",
                absent_token,
            ],
            3,
        ),
        (
            &[
                "actuator",
                "step",
                "--step-mm",
                "10",
                "--command-id",
                "1",
                "--journal-path",
                absent_journal,
            ],
            4,
        ),
    ];
    for json in [false, true] {
        for (args, expected) in cases {
            let mut command = Command::new(env!("CARGO_BIN_EXE_demo-ctl"));
            command.args(*args);
            if json {
                command.args(["--output", "json"]);
            }
            let output = command.output().expect("demo-ctl binary executes");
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
            let text = String::from_utf8_lossy(stream);
            assert!(
                !text.trim().is_empty(),
                "{label} must carry the envelope for {args:?} json={json}"
            );
            if json {
                assert!(text.contains("\"ok\":false"), "{text}");
                assert!(text.contains("\"remediation\":"), "{text}");
            }
        }
    }
}

#[test]
fn journal_preview_and_restart_preserve_original_effect() {
    let dir = tempfile::tempdir().expect("directory");
    let path = dir.path().join("journal.db");
    let invoke = |step: &str, preview: bool| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_demo-ctl"));
        command
            .args([
                "actuator",
                "step",
                "--step-mm",
                step,
                "--output",
                "json",
                "--command-id",
                "51",
                "--journal-path",
            ])
            .arg(&path);
        if preview {
            command.arg("--dry-run");
        }
        command.output().expect("CLI")
    };
    assert!(invoke("10", true).status.success());
    assert!(!path.exists());
    let mut journal = demo_adapter_sqlite::Journal::open(&path).expect("journal");
    let id = demo_core::CommandId::try_new(51).expect("id");
    let step = demo_core::Millimeters::try_new(10).expect("step");
    let intent = demo_adapter_sqlite::canonical_intent(id, step);
    demo_ports::IntentStore::persist_intent(&mut journal, intent).expect("pending");
    drop(journal);
    for count in [1, 0] {
        let output = invoke("10", false);
        assert!(output.status.success(), "{output:?}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .contains(&format!("\"transmitted_count\":{count}"))
        );
    }
    let conflict = invoke("11", false);
    assert_eq!(conflict.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&conflict.stdout).contains("JournalRejected"));
}

#[test]
fn ctl_flight_path_seals_replayable_session() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key_path = write_key(dir.path(), 0o600)?;
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(&path)
        .arg("--audit-key-file")
        .arg(&key_path)
        .output()
        .expect("demo-ctl executes");
    assert!(output.status.success(), "{output:?}");
    let key = demo_adapter_sqlite::AuditKey::from_file(&key_path)?;
    let session = demo_adapter_sqlite::FlightLog::open(&path, &key)?;
    assert_eq!(session.actions().len(), 3);
    assert_ne!(session.sealed_state(), []);
    let again = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(&path)
        .arg("--audit-key-file")
        .arg(&key_path)
        .output()
        .expect("demo-ctl executes");
    assert_eq!(again.status.code(), Some(5), "{again:?}");
    assert!(
        String::from_utf8_lossy(&again.stdout).contains("\"ok\":false"),
        "a halt must emit an envelope before exiting: {again:?}"
    );
    Ok(())
}

#[test]
fn ctl_flight_requires_audit_key_file() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(&path)
        .output()
        .expect("demo-ctl executes");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!path.exists());
}

#[cfg(unix)]
#[test]
fn ctl_rejects_world_readable_audit_key_file_with_exit_3() -> Result<(), Box<dyn std::error::Error>>
{
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let key_path = write_key(dir.path(), 0o644)?;
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(&path)
        .arg("--audit-key-file")
        .arg(&key_path)
        .output()
        .expect("demo-ctl executes");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    Ok(())
}

/// `[WIRE-05]` A witness anchors every checkpoint of a fresh recording and verifies.
#[test]
fn ctl_flight_witness_anchors_and_verifies() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key_path = write_key(dir.path(), 0o600)?;
    let output = invoke_flight(&path, &key_path, Some(&witness_path))?;
    assert!(output.status.success(), "{output:?}");
    let key = demo_adapter_sqlite::AuditKey::from_file(&key_path)?;
    let witness = demo_adapter_sqlite::AuditWitness::open(&witness_path)?;
    assert!(
        witness.latest()?.is_some(),
        "the witness must anchor the terminal checkpoint"
    );
    let session = demo_adapter_sqlite::FlightLog::open_with_witness(&path, &key, &witness)?;
    assert_eq!(session.actions().len(), 3);

    let plain_path = dir.path().join("plain.db");
    let plain_witness = dir.path().join("plain.witness");
    let plain = invoke_flight(&plain_path, &key_path, None)?;
    assert!(plain.status.success(), "{plain:?}");
    assert!(
        !plain_witness.exists(),
        "without the flag no witness is created"
    );
    Ok(())
}

/// `[CLI-01]` `--witness-path` is never accepted without a flight journal to anchor.
#[test]
fn ctl_witness_path_requires_flight_path() {
    let dir = tempfile::tempdir().expect("dir");
    let witness = dir.path().join("witness.bin");
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--witness-path",
        ])
        .arg(&witness)
        .output()
        .expect("demo-ctl executes");
    assert_eq!(output.status.code(), Some(2), "{output:?}");
    assert!(!witness.exists(), "a rejected flag creates nothing");
}

/// `[WIRE-05]` A crash between checkpoint commit and witness append is reconciled by path.
#[test]
fn ctl_reconciles_unanchored_checkpoint_via_path_reconcile()
-> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key_path = write_key(dir.path(), 0o600)?;
    let first = invoke_flight(&path, &key_path, Some(&witness_path))?;
    assert!(first.status.success(), "{first:?}");
    // Simulate a crash after the checkpoint commit but before its witness append.
    fs::write(&witness_path, b"")?;
    let again = invoke_flight(&path, &key_path, Some(&witness_path))?;
    assert_eq!(again.status.code(), Some(5), "{again:?}");
    let witness = demo_adapter_sqlite::AuditWitness::open(&witness_path)?;
    assert!(
        witness.latest()?.is_some(),
        "the CLI must re-anchor the unanchored checkpoint before refusing the journal"
    );
    Ok(())
}

/// `[WIRE-05]` An ahead or missing witness fails closed without touching the anchor.
#[test]
fn ctl_ahead_and_missing_witness_fail_closed() -> Result<(), Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("flight.db");
    let witness_path = dir.path().join("witness.bin");
    let key_path = write_key(dir.path(), 0o600)?;
    assert!(
        invoke_flight(&path, &key_path, Some(&witness_path))?
            .status
            .success()
    );

    let mut witness = demo_adapter_sqlite::AuditWitness::open(&witness_path)?;
    let latest = witness.latest()?.ok_or("missing witness record")?;
    let next = latest
        .sequence()
        .checked_add(1)
        .ok_or("sequence overflow")?;
    witness.anchor(i64::try_from(next)?, &[0; 32], &[0; 32])?;
    drop(witness);
    let before = fs::read(&witness_path)?;
    let ahead = invoke_flight(&path, &key_path, Some(&witness_path))?;
    assert_eq!(ahead.status.code(), Some(5), "{ahead:?}");
    assert_eq!(
        fs::read(&witness_path)?,
        before,
        "an ahead witness never grows"
    );

    fs::remove_file(&witness_path)?;
    let missing = invoke_flight(&path, &key_path, Some(&witness_path))?;
    assert_eq!(missing.status.code(), Some(5), "{missing:?}");
    assert!(
        !witness_path.exists(),
        "a missing witness is never recreated"
    );
    Ok(())
}

/// `[WIRE-05]` `[SEC-03]` Witness custody is rejected before the audit key is opened.
#[test]
fn ctl_bad_witness_is_rejected_before_secret_io() {
    let dir = tempfile::tempdir().expect("dir");
    let witness_directory = dir.path().join("witness-dir");
    fs::create_dir(&witness_directory).expect("witness directory");
    let absent_key = dir.path().join("absent.key");
    let absent_journal = dir.path().join("absent.db");
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args([
            "actuator",
            "step",
            "--step-mm",
            "10",
            "--output",
            "json",
            "--flight-path",
        ])
        .arg(&absent_journal)
        .arg("--audit-key-file")
        .arg(&absent_key)
        .arg("--witness-path")
        .arg(&witness_directory)
        .output()
        .expect("demo-ctl executes");
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let envelope = String::from_utf8_lossy(&output.stdout);
    assert!(envelope.contains("WitnessRejected"), "{envelope}");
    assert!(!envelope.contains("audit key"), "{envelope}");
}
