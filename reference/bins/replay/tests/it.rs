//! `[FSM-05]` End-to-end replay verification over real sealed journals.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use demo_adapter_sqlite::{FlightAction, FlightConfig, FlightLog};
use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig};
use demo_ports::{InboundEvent, Outbox};

type TestResult = Result<(), Box<dyn Error>>;

fn journal(dir: &Path, name: &str, seal: Option<bool>) -> Result<PathBuf, Box<dyn Error>> {
    let path = dir.join(name);
    let armed = MonotonicNanos::new(1);
    let bounds = FlightConfig::try_new(4, 100, armed)?;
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
        log.append(FlightAction::Step { now, event })?;
        engine.step(now, event, &mut outbox)?;
        outbox.clear();
    }
    let now = MonotonicNanos::new(4);
    log.append(FlightAction::Claim {
        now,
        command_id: intent.command_id,
    })?;
    let _authority = engine.claim_dispatch(now, intent.command_id)?;
    if let Some(wrong) = seal {
        let state = if wrong {
            vec![0xFF; 15]
        } else {
            engine.state_bytes()
        };
        log.seal(&state)?;
    }
    Ok(path)
}

fn invoke(path: &Path) -> Result<Output, std::io::Error> {
    Command::new(env!("CARGO_BIN_EXE_demo-replay"))
        .args(["flight", "verify", "--output", "json", "--journal-path"])
        .arg(path)
        .output()
}

#[test]
fn sealed_session_replays_and_wrong_seal_fails() -> TestResult {
    let dir = tempfile::tempdir()?;
    let good = invoke(&journal(dir.path(), "good.db", Some(false))?)?;
    assert!(good.status.success(), "{good:?}");
    assert!(String::from_utf8_lossy(&good.stdout).contains("\"state_match\":true"));
    let wrong = invoke(&journal(dir.path(), "wrong.db", Some(true))?)?;
    assert_eq!(wrong.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&wrong.stdout).contains("StateMismatch"));
    Ok(())
}

#[test]
fn unsealed_missing_and_invalid_invocations_fail_closed() -> TestResult {
    let dir = tempfile::tempdir()?;
    let unsealed = invoke(&journal(dir.path(), "unsealed.db", None)?)?;
    assert_eq!(unsealed.status.code(), Some(4));
    assert!(String::from_utf8_lossy(&unsealed.stdout).contains("JournalRejected"));
    let missing = invoke(&dir.path().join("absent.db"))?;
    assert_eq!(missing.status.code(), Some(4));
    let invalid = Command::new(env!("CARGO_BIN_EXE_demo-replay"))
        .args(["flight", "verify", "--journal-path", ""])
        .output()?;
    assert_eq!(invalid.status.code(), Some(2));
    Ok(())
}
