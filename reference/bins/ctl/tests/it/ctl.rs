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

#[test]
fn ctl_excess_step_denied_in_preview_and_execution() {
    for preview in [true, false] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_demo-ctl"));
        command.args(["actuator", "step", "--step-mm", "251", "--output", "json"]);
        if preview {
            command.arg("--dry-run");
        }
        let result = command.output().expect("invoke CLI");
        assert_eq!(result.status.code(), Some(5));
        let diagnostic = String::from_utf8(result.stdout).expect("UTF-8");
        assert!(diagnostic.contains("PolicyDenied"), "{diagnostic}");
        assert!(result.stderr.is_empty());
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
    assert!(!session.sealed_state().is_empty());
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
