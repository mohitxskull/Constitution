//! Replay recorded actions in order and compare the canonical final state.

use std::path::Path;
use std::process::ExitCode;

use demo_adapter_sqlite::{
    AuditWitness, DatabaseKind, FlightAction, FlightLog, FlightSession, Migrator,
};
use demo_engine_control::{Engine, EngineConfig};
use demo_ports::{Error, Outbox, PortErrorKind};
use rustix::process::{DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit};

use crate::cli::OutputFormat;
use crate::config::ReplayConfig;
use crate::error::{Diagnostic, ExitClass};
use crate::output;

/// Verify one sealed journal.
pub fn execute(config: &ReplayConfig, format: OutputFormat) -> ExitCode {
    if let Err(err) = harden_process() {
        return output::emit_error(
            format,
            &Diagnostic::halted(
                "SEC-08",
                "Operational",
                &format!("process hardening failed: {err}"),
                "run on Linux with permission to change process attributes",
            ),
        );
    }
    // Validate witness custody before the audit key is opened ([WIRE-05], [SEC-03]).
    // Verification never creates a witness: a missing anchor is a denial, not a fresh start.
    let witness = match config.witness_path() {
        Some(path) => match AuditWitness::open(path) {
            Ok(witness) => Some(witness),
            Err(err) => {
                return output::emit_error(
                    format,
                    &Diagnostic::new(
                        "WIRE-05",
                        "WitnessRejected",
                        &format!("external witness rejected: {err}"),
                        "provide the owner-only witness file that anchors this journal",
                        ExitClass::Denied,
                    ),
                );
            }
        },
        None => None,
    };
    let key = match config.load_audit_key() {
        Ok(key) => key,
        Err(err) => return output::emit_error(format, &err.diagnostic()),
    };
    let opened = match &witness {
        Some(witness) => FlightLog::open_with_witness(config.path(), &key, witness),
        None => FlightLog::open(config.path(), &key),
    };
    let session = match opened {
        Ok(session) => session,
        Err(err) => {
            // A journal that verifies without the witness but not with it has a
            // rolled-back, over-advanced or rewritten anchor: fail closed as a denial.
            if witness.is_some() && FlightLog::open(config.path(), &key).is_ok() {
                return output::emit_error(
                    format,
                    &Diagnostic::new(
                        "WIRE-05",
                        "WitnessDiverged",
                        &format!("external witness diverges from the sealed checkpoint: {err}"),
                        "restore the witness from its durable copy or re-anchor it before replay",
                        ExitClass::Denied,
                    ),
                );
            }
            return output::emit_error(
                format,
                &Diagnostic::new(
                    "STOR-01",
                    "JournalRejected",
                    &err.to_string(),
                    "verify the sealed database, schema version and WAL files",
                    open_failure_class(config.path(), &err),
                ),
            );
        }
    };
    let engine = match replay(&session, format) {
        Ok(engine) => engine,
        Err(exit) => return exit,
    };
    let actions = session.actions().len();
    let actual = engine.state_bytes();
    if actual == session.sealed_state() {
        output::emit_match(format, actions);
        ExitCode::SUCCESS
    } else {
        output::emit_mismatch(format, actions, session.sealed_state().len(), actual.len())
    }
}

/// Classify a failed keyed open against the `[CLI-05]` contract.
///
/// A journal that is structurally valid but rejects the keyed audit chain is an
/// authentication denial (exit 3). An unreadable, foreign or stale journal stays
/// a storage/connectivity failure (exit 4), and an ambiguous state such as a
/// missing seal stays an operational halt.
fn open_failure_class(path: &Path, err: &Error) -> ExitClass {
    if err.kind() == PortErrorKind::Auth {
        return ExitClass::Denied;
    }
    let structurally_valid = Migrator::new(DatabaseKind::Flight).verify(path).is_ok();
    if err.kind() == PortErrorKind::Permanent && structurally_valid {
        ExitClass::Denied
    } else {
        ExitClass::Unavailable
    }
}

/// Rebuild the engine bit-exactly from the recorded actions.
fn replay(session: &FlightSession, format: OutputFormat) -> Result<Engine, ExitCode> {
    let bounds = session.config();
    let engine_config =
        match EngineConfig::try_new(bounds.active_slots_max(), bounds.watchdog_lease_ns_max()) {
            Ok(config) => config,
            Err(err) => {
                return Err(output::emit_error(
                    format,
                    &Diagnostic::halted(
                        "FSM-05",
                        "ReplayFailed",
                        &err.to_string(),
                        "inspect the journal header",
                    ),
                ));
            }
        };
    let mut engine = Engine::new(engine_config);
    if let Err(err) = engine.arm_nominal(bounds.armed_at()) {
        return Err(output::emit_error(
            format,
            &Diagnostic::halted(
                "FSM-05",
                "ReplayFailed",
                &err.to_string(),
                "inspect the journal header",
            ),
        ));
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
            return Err(output::emit_error(
                format,
                &Diagnostic::halted(
                    "FSM-05",
                    "ReplayFailed",
                    &format!("action {}: {err}", index.saturating_add(1)),
                    "retain the journal and inspect the first divergent action",
                ),
            ));
        }
        outbox.clear();
    }
    Ok(engine)
}

/// Disable core dumps and process tracing before loading the audit key (`[SEC-08]`).
///
/// Runs first in [`execute`] so a crash or debugger can never capture key material.
fn harden_process() -> Result<(), rustix::io::Errno> {
    set_dumpable_behavior(DumpableBehavior::NotDumpable)?;
    setrlimit(
        Resource::Core,
        Rlimit {
            current: Some(0),
            maximum: Some(0),
        },
    )
}
