//! `[FSM-05]` End-to-end replay verification over real sealed journals.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use demo_adapter_sqlite::{AuditKey, AuditWitness, FlightAction, FlightConfig, FlightLog};
use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig};
use demo_ports::{InboundEvent, Outbox};

type TestResult = Result<(), Box<dyn Error>>;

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

fn journal(dir: &Path, name: &str, seal: Option<bool>) -> Result<PathBuf, Box<dyn Error>> {
    journal_session(dir, name, seal, None)
}

/// Build one sealed journal whose checkpoints are anchored in an external witness.
fn witnessed_journal(
    dir: &Path,
    name: &str,
    seal: Option<bool>,
) -> Result<(PathBuf, PathBuf), Box<dyn Error>> {
    let witness = dir.join(format!("{name}.witness"));
    let path = journal_session(dir, name, seal, Some(&witness))?;
    Ok((path, witness))
}

fn journal_session(
    dir: &Path,
    name: &str,
    seal: Option<bool>,
    witness: Option<&Path>,
) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.join(name);
    let armed = MonotonicNanos::new(1);
    let bounds = FlightConfig::try_new(4, 100, armed)?;
    let key_path = key_file(dir)?;
    let key = AuditKey::from_file(&key_path)?;
    let mut log = match witness {
        Some(witness_path) => {
            let witness = AuditWitness::create(witness_path)?;
            FlightLog::create_with_witness(&path, bounds, witness)?
        }
        None => FlightLog::create(&path, bounds)?,
    };
    let mut engine = Engine::new(EngineConfig::try_new(4, 100)?);
    engine.arm_nominal(armed)?;
    let mut outbox = Outbox::with_capacity_exact(4);
    let intent = Intent {
        command_id: CommandId::try_new(9)?,
        step_mm: Millimeters::try_new(3)?,
        command_hash: Digest::new([4; 32]),
    };
    for (now, event) in [
        (
            MonotonicNanos::new(2),
            InboundEvent::SubmitActuation(intent),
        ),
        (
            MonotonicNanos::new(3),
            InboundEvent::IntentPersisted(intent),
        ),
    ] {
        log.append(FlightAction::Step { now, event }, &key)?;
        engine.step(now, event, &mut outbox)?;
        outbox.clear();
    }
    let now = MonotonicNanos::new(4);
    log.append(
        FlightAction::Claim {
            now,
            command_id: intent.command_id,
        },
        &key,
    )?;
    let _authority = engine.claim_dispatch(now, intent.command_id)?;
    if let Some(wrong) = seal {
        let state = if wrong {
            vec![0xFF; 15]
        } else {
            engine.state_bytes()
        };
        log.seal(&state, &key)?;
    }
    Ok(path)
}

fn invoke(path: &Path, key: &Path) -> Result<Output, std::io::Error> {
    Command::new(env!("CARGO_BIN_EXE_demo-replay"))
        .args(["flight", "verify", "--output", "json", "--journal-path"])
        .arg(path)
        .arg("--audit-key-file")
        .arg(key)
        .output()
}

fn invoke_with_witness(path: &Path, key: &Path, witness: &Path) -> Result<Output, std::io::Error> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_demo-replay"));
    command
        .args(["flight", "verify", "--output", "json", "--journal-path"])
        .arg(path)
        .arg("--audit-key-file")
        .arg(key)
        .arg("--witness-path")
        .arg(witness);
    command.output()
}

#[test]
fn sealed_session_replays_and_wrong_seal_fails() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let good = invoke(&journal(dir.path(), "good.db", Some(false))?, &key)?;
    assert!(good.status.success(), "{good:?}");
    assert!(String::from_utf8_lossy(&good.stdout).contains("\"state_match\":true"));
    let wrong = invoke(&journal(dir.path(), "wrong.db", Some(true))?, &key)?;
    assert_eq!(wrong.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&wrong.stdout).contains("StateMismatch"));
    Ok(())
}

/// [WIRE-05] A matching witness passes; without the flag the plain open is unchanged.
#[test]
fn witness_match_passes_and_absent_flag_preserves_behavior() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let (path, witness) = witnessed_journal(dir.path(), "anchored.db", Some(false))?;
    let anchored = invoke_with_witness(&path, &key, &witness)?;
    assert!(anchored.status.success(), "{anchored:?}");
    assert!(String::from_utf8_lossy(&anchored.stdout).contains("\"state_match\":true"));
    let plain = invoke(&path, &key)?;
    assert!(plain.status.success(), "{plain:?}");
    Ok(())
}

/// [WIRE-05] A rolled-back or over-advanced witness fails closed as a denial.
#[test]
fn rolled_back_and_ahead_witness_fail_closed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let (path, witness_path) = witnessed_journal(dir.path(), "rolled.db", Some(false))?;
    std::fs::write(&witness_path, b"")?;
    let rolled = invoke_with_witness(&path, &key, &witness_path)?;
    assert_eq!(rolled.status.code(), Some(3), "{rolled:?}");
    assert!(String::from_utf8_lossy(&rolled.stdout).contains("WitnessDiverged"));

    let (path, witness_path) = witnessed_journal(dir.path(), "ahead.db", Some(false))?;
    let mut witness = AuditWitness::open(&witness_path)?;
    let latest = witness.latest()?.ok_or("missing witness record")?;
    let next = latest
        .sequence()
        .checked_add(1)
        .ok_or("sequence overflow")?;
    witness.anchor(i64::try_from(next)?, &[0; 32], &[0; 32])?;
    let ahead = invoke_with_witness(&path, &key, &witness_path)?;
    assert_eq!(ahead.status.code(), Some(3), "{ahead:?}");
    assert!(String::from_utf8_lossy(&ahead.stdout).contains("WitnessDiverged"));
    Ok(())
}

/// [WIRE-05] A missing witness is a denial, never a silently ignored anchor.
#[test]
fn missing_witness_fails_closed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let (path, witness) = witnessed_journal(dir.path(), "missing.db", Some(false))?;
    std::fs::remove_file(&witness)?;
    let output = invoke_with_witness(&path, &key, &witness)?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("WitnessRejected"));
    Ok(())
}

/// [WIRE-05] Witness custody is checked before the audit key is opened.
#[test]
fn bad_witness_path_is_rejected_before_secret_io() -> TestResult {
    let dir = tempfile::tempdir()?;
    let (path, _witness) = witnessed_journal(dir.path(), "ordering.db", Some(false))?;
    let absent_key = dir.path().join("absent.key");
    let absent_witness = dir.path().join("absent.witness");
    let output = invoke_with_witness(&path, &absent_key, &absent_witness)?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    let envelope = String::from_utf8_lossy(&output.stdout);
    assert!(envelope.contains("WitnessRejected"), "{envelope}");
    assert!(!envelope.contains("audit key"), "{envelope}");

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        let (path, witness) = witnessed_journal(dir.path(), "insecure.db", Some(false))?;
        std::fs::set_permissions(&witness, std::fs::Permissions::from_mode(0o644))?;
        let output = invoke_with_witness(&path, &absent_key, &witness)?;
        assert_eq!(output.status.code(), Some(3), "{output:?}");
        assert!(String::from_utf8_lossy(&output.stdout).contains("WitnessRejected"));
    }
    Ok(())
}

#[test]
fn unsealed_missing_and_invalid_invocations_fail_closed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let unsealed = invoke(&journal(dir.path(), "unsealed.db", None)?, &key)?;
    assert_eq!(unsealed.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&unsealed.stdout).contains("JournalRejected"));
    let missing = invoke(&dir.path().join("absent.db"), &key)?;
    assert_eq!(missing.status.code(), Some(4));
    let invalid = Command::new(env!("CARGO_BIN_EXE_demo-replay"))
        .args(["flight", "verify", "--journal-path", ""])
        .arg("--audit-key-file")
        .arg(&key)
        .output()?;
    assert_eq!(invalid.status.code(), Some(2));
    Ok(())
}

#[test]
fn missing_audit_key_flag_is_a_usage_error() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = journal(dir.path(), "keyless-invoke.db", Some(false))?;
    let output = Command::new(env!("CARGO_BIN_EXE_demo-replay"))
        .args(["flight", "verify", "--journal-path"])
        .arg(&path)
        .output()?;
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}

#[cfg(unix)]
#[test]
fn world_readable_audit_key_file_is_rejected() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir()?;
    let path = journal(dir.path(), "insecure-key.db", Some(false))?;
    let key = key_file(dir.path())?;
    std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o644))?;
    let output = invoke(&path, &key)?;
    assert_eq!(
        output.status.code(),
        Some(3),
        "key custody denial is exit 3"
    );
    Ok(())
}

/// `[CLI-05]` A structurally valid journal that rejects the key is an auth denial.
#[test]
fn wrong_audit_key_is_an_auth_denial() -> TestResult {
    let dir = tempfile::tempdir()?;
    let path = journal(dir.path(), "wrong-key.db", Some(false))?;
    let key = key_file(dir.path())?;
    let wrong = dir.path().join("wrong.key");
    std::fs::write(&wrong, [9_u8; 32])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrong, std::fs::Permissions::from_mode(0o600))?;
    }
    let output = invoke(&path, &wrong)?;
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("JournalRejected"));
    let control = invoke(&path, &key)?;
    assert!(control.status.success(), "{control:?}");
    Ok(())
}

/// Build one `flight verify` argument list with an optional key and witness.
fn verify_args<'a>(
    journal: &'a str,
    key: Option<&'a str>,
    witness: Option<&'a str>,
) -> Vec<&'a str> {
    let mut args = vec!["flight", "verify", "--journal-path", journal];
    if let Some(key) = key {
        args.extend(["--audit-key-file", key]);
    }
    if let Some(witness) = witness {
        args.extend(["--witness-path", witness]);
    }
    args
}

/// `[CLI-02]` `[CLI-05]` Every failing invocation writes one envelope before exiting.
#[test]
fn journal_failures_emit_an_envelope_in_both_modes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = key_file(dir.path())?;
    let sealed = text(&journal(dir.path(), "sealed.db", Some(false))?)?;
    let unsealed = text(&journal(dir.path(), "unsealed.db", None)?)?;
    let mismatched = text(&journal(dir.path(), "mismatched.db", Some(true))?)?;
    let missing = text(&dir.path().join("absent.db"))?;
    let wrong = dir.path().join("wrong.key");
    std::fs::write(&wrong, [9_u8; 32])?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrong, std::fs::Permissions::from_mode(0o600))?;
    }
    let wrong = text(&wrong)?;
    let key = text(&key)?;
    let cases = [
        (verify_args(&sealed, None, None), 2),
        (verify_args(&sealed, Some(&wrong), None), 3),
        (verify_args(&missing, Some(&key), None), 4),
        (verify_args(&unsealed, Some(&key), None), 4),
        (verify_args(&mismatched, Some(&key), None), 5),
    ];
    run_cases(&cases)
}

/// `[WIRE-05]` `[CLI-02]` A witness denial writes one envelope in both modes.
#[test]
fn witness_failure_emits_an_envelope_in_both_modes() -> TestResult {
    let dir = tempfile::tempdir()?;
    let key = text(&key_file(dir.path())?)?;
    let sealed = text(&journal(dir.path(), "sealed-witness.db", Some(false))?)?;
    let absent_witness = text(&dir.path().join("absent.witness"))?;
    let cases = [(verify_args(&sealed, Some(&key), Some(&absent_witness)), 3)];
    run_cases(&cases)
}

fn run_cases(cases: &[(Vec<&str>, i32)]) -> TestResult {
    for json in [false, true] {
        for (args, expected) in cases {
            assert_failure_envelope(args, *expected, json)?;
        }
    }
    Ok(())
}

fn text(path: &Path) -> Result<String, Box<dyn Error>> {
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| "non-utf8 path".into())
}

/// Run one failing invocation and require its envelope on the right stream.
fn assert_failure_envelope(args: &[&str], expected: i32, json: bool) -> TestResult {
    let mut command = Command::new(env!("CARGO_BIN_EXE_demo-replay"));
    command.args(args);
    if json {
        command.args(["--output", "json"]);
    }
    let output = command.output()?;
    assert_eq!(output.status.code(), Some(expected), "{args:?} json={json}");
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
    Ok(())
}
