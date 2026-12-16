//! CLI UX contract tests (`[CLI-01]`–`[CLI-05]`).

use std::process::Command;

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
fn ctl_force_flag_is_rejected_with_exit_code_2() {
    let output = Command::new(env!("CARGO_BIN_EXE_demo-ctl"))
        .args(["actuator", "step", "--step-mm", "100", "--force"])
        .output()
        .expect("demo-ctl binary executes");
    assert_eq!(output.status.code(), Some(2), "--force must exit 2");
}
