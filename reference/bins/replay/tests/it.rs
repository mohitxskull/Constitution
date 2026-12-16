//! `[FSM-05]` End-to-end replay verification over real sealed journals.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use demo_adapter_sqlite::{AuditKey, FlightAction, FlightConfig, FlightLog};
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
    let path = dir.join(name);
    let armed = MonotonicNanos::new(1);
    let bounds = FlightConfig::try_new(4, 100, armed)?;
    let key_path = key_file(dir)?;
    let key = AuditKey::from_file(&key_path)?;
    let mut log = FlightLog::create(&path, bounds)?;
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
    assert_eq!(output.status.code(), Some(2));
    Ok(())
}
