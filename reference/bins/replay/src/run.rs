//! Replay recorded actions in order and compare the canonical final state.

use std::process::ExitCode;

use demo_adapter_sqlite::{FlightAction, FlightLog};
use demo_engine_control::{Engine, EngineConfig};
use demo_ports::Outbox;

use crate::cli::OutputFormat;
use crate::config::ReplayConfig;
use crate::output;

/// Verify one sealed journal.
pub fn execute(config: &ReplayConfig, format: OutputFormat) -> ExitCode {
    let session = match FlightLog::open(config.path(), config.audit_key()) {
        Ok(session) => session,
        Err(err) => {
            output::emit_error(
                format,
                "STOR-01",
                "JournalRejected",
                &err.to_string(),
                "verify the sealed database, schema version and WAL files",
            );
            return ExitCode::from(4);
        }
    };
    let bounds = session.config();
    let engine_config =
        match EngineConfig::try_new(bounds.active_slots_max(), bounds.watchdog_lease_ns_max()) {
            Ok(config) => config,
            Err(err) => {
                output::emit_error(
                    format,
                    "FSM-05",
                    "ReplayFailed",
                    &err.to_string(),
                    "inspect the journal header",
                );
                return ExitCode::from(5);
            }
        };
    let mut engine = Engine::new(engine_config);
    if let Err(err) = engine.arm_nominal(bounds.armed_at()) {
        output::emit_error(
            format,
            "FSM-05",
            "ReplayFailed",
            &err.to_string(),
            "inspect the journal header",
        );
        return ExitCode::from(5);
    }
    let capacity = usize::try_from(bounds.active_slots_max())
        .unwrap_or(usize::MAX)
        .saturating_add(2);
    let mut outbox = Outbox::with_capacity_exact(capacity);
    for (index, action) in session.actions().iter().enumerate() {
        let outcome = match *action {
            FlightAction::Step { now, event } => engine.step(now, event, &mut outbox),
            FlightAction::Claim { now, command_id } => {
                engine.claim_dispatch(now, command_id).map(|_authority| ())
            }
        };
        if let Err(err) = outcome {
            output::emit_error(
                format,
                "FSM-05",
                "ReplayFailed",
                &format!("action {}: {err}", index.saturating_add(1)),
                "retain the journal and inspect the first divergent action",
            );
            return ExitCode::from(5);
        }
        outbox.clear();
    }
    let actions = session.actions().len();
    let actual = engine.state_bytes();
    if actual == session.sealed_state() {
        output::emit_match(format, actions);
        ExitCode::SUCCESS
    } else {
        output::emit_mismatch(format, actions, session.sealed_state().len(), actual.len());
        ExitCode::from(5)
    }
}
