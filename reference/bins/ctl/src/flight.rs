//! Optional flight recording of every state-mutating engine input (`[FSM-05]`).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use demo_adapter_sqlite::{AuditKey, AuditWitness, FlightAction, FlightConfig, FlightLog};
use demo_core::{CommandId, MonotonicNanos};
use demo_engine_control::Engine;
use demo_ports::{Error, InboundEvent, PortErrorKind};

use crate::cli::{OutputFormat, ParsedCommand};
use crate::config::RuntimeConfig;
use crate::error::Diagnostic;
use crate::output;

/// Checkpoint committed but its witness anchor failed (`UNANCHORED` in `adapter-sqlite`).
///
/// Keep in sync with `crates/adapter-sqlite/src/error.rs`: the adapter owns this
/// code, and only this exact ambiguous outcome is reconciled instead of failed.
const UNANCHORED_CODE: u32 = 109;

/// Records actions before the engine applies them, then seals the final state.
#[derive(Debug)]
pub struct Recorder {
    log: Option<(FlightLog, AuditKey)>,
    flight_path: Option<PathBuf>,
    witness_path: Option<PathBuf>,
    format: OutputFormat,
}

impl Recorder {
    /// Create a fresh journal when `--flight-path` is present.
    ///
    /// A supplied `--witness-path` anchors every checkpoint: the witness is
    /// created with a fresh journal and opened otherwise. It is never ignored.
    ///
    /// # Errors
    ///
    /// Returns the process exit code after emitting a diagnostic on failure.
    pub fn open(
        command: &ParsedCommand,
        config: RuntimeConfig,
        now: MonotonicNanos,
        key: Option<AuditKey>,
    ) -> Result<Self, ExitCode> {
        let witness_path = command.witness_path.as_deref().map(PathBuf::from);
        let log = match (&command.flight_path, key) {
            (Some(path), Some(key)) => {
                let bounds = FlightConfig::try_new(
                    config.engine.active_slots_max(),
                    config.engine.watchdog_lease_ns_max(),
                    now,
                )
                .map_err(|err| failure(command.output, &err))?;
                let log = match &witness_path {
                    Some(witness_path) => {
                        let witness = recording_witness(witness_path, command.output)?;
                        FlightLog::create_with_witness(Path::new(path), bounds, witness)
                    }
                    None => FlightLog::create(Path::new(path), bounds),
                }
                .map_err(|err| failure(command.output, &err))?;
                Some((log, key))
            }
            (None, None) => None,
            _ => {
                return Err(output::emit_error(
                    command.output,
                    &Diagnostic::invalid_input(
                        "CLI-03",
                        "InvalidInput",
                        "`--flight-path` and `--audit-key-file` must be supplied together",
                        "pair the flight journal with its audit key or omit both",
                    ),
                ));
            }
        };
        Ok(Self {
            log,
            flight_path: command.flight_path.as_deref().map(PathBuf::from),
            witness_path,
            format: command.output,
        })
    }

    /// Record an inbound event at the exact time the engine will observe.
    ///
    /// # Errors
    ///
    /// Returns the process exit code if the journal cannot be written.
    pub fn step(&mut self, now: MonotonicNanos, event: InboundEvent) -> Result<(), ExitCode> {
        self.record(FlightAction::Step { now, event })
    }

    /// Record a permit claim at the exact time the engine will observe.
    ///
    /// # Errors
    ///
    /// Returns the process exit code if the journal cannot be written.
    pub fn claim(&mut self, now: MonotonicNanos, command_id: CommandId) -> Result<(), ExitCode> {
        self.record(FlightAction::Claim { now, command_id })
    }

    /// Seal the canonical final state after the session succeeds.
    ///
    /// # Errors
    ///
    /// Returns the process exit code if the seal cannot be written.
    pub fn seal(&mut self, engine: &Engine) -> Result<(), ExitCode> {
        let outcome = match self.log.as_mut() {
            Some((log, key)) => log.seal(&engine.state_bytes(), key),
            None => return Ok(()),
        };
        self.resolve(outcome)
    }

    fn record(&mut self, action: FlightAction) -> Result<(), ExitCode> {
        let outcome = match self.log.as_mut() {
            Some((log, key)) => log.append(action, key),
            None => return Ok(()),
        };
        self.resolve(outcome)
    }

    /// Finish one append or seal, re-anchoring a committed but unanchored checkpoint.
    fn resolve(&mut self, outcome: Result<(), Error>) -> Result<(), ExitCode> {
        match outcome {
            Ok(()) => Ok(()),
            Err(err) if unanchored(&err) => self.reconcile_unanchored(&err),
            Err(err) => Err(failure(self.format, &err)),
        }
    }

    /// Re-anchor a committed checkpoint whose witness append failed (`[WIRE-05]`).
    ///
    /// [`FlightLog::reconcile`] verifies the complete audit chain before it
    /// appends anything, so a tampered journal can never grow the witness.
    fn reconcile_unanchored(&mut self, err: &Error) -> Result<(), ExitCode> {
        let (Some(flight_path), Some(witness_path)) = (&self.flight_path, &self.witness_path)
        else {
            return Err(failure(self.format, err));
        };
        let Some((_log, key)) = self.log.as_ref() else {
            return Err(failure(self.format, err));
        };
        let mut witness = AuditWitness::open(witness_path)
            .map_err(|open_err| witness_failure(self.format, &open_err))?;
        FlightLog::reconcile(flight_path, &mut witness, key)
            .map(|_anchored| ())
            .map_err(|reconcile_err| witness_failure(self.format, &reconcile_err))
    }
}

/// Validate an existing witness before any key-bearing I/O (`[WIRE-05]`, `[SEC-03]`).
///
/// A missing witness is left to the recording path, which is the only place that
/// may create one; an existing unsafe witness is rejected here.
///
/// # Errors
///
/// Returns the process exit code after emitting a custody diagnostic.
pub fn precheck_witness(path: &str, format: OutputFormat) -> Result<(), ExitCode> {
    let path = Path::new(path);
    if witness_exists(path, format)? {
        AuditWitness::open(path)
            .map(|_witness| ())
            .map_err(|err| witness_failure(format, &err))?;
    }
    Ok(())
}

/// Open the witness of a fresh recording session, creating it only when absent.
fn recording_witness(path: &Path, format: OutputFormat) -> Result<AuditWitness, ExitCode> {
    if !witness_exists(path, format)? {
        return AuditWitness::create(path).map_err(|err| witness_failure(format, &err));
    }
    let witness = AuditWitness::open(path).map_err(|err| witness_failure(format, &err))?;
    match witness.latest() {
        // A fresh journal restarts checkpoint sequences at its genesis.
        Ok(None) => Ok(witness),
        Ok(Some(_record)) => Err(output::emit_error(
            format,
            &Diagnostic::denied(
                "WIRE-05",
                "WitnessRejected",
                "witness already anchors another flight journal",
                "pass a fresh `--witness-path` for a fresh `--flight-path`",
            ),
        )),
        Err(err) => Err(witness_failure(format, &err)),
    }
}

/// Whether the witness path exists, mapping an unreadable path to a denial.
fn witness_exists(path: &Path, format: OutputFormat) -> Result<bool, ExitCode> {
    path.try_exists().map_err(|err| {
        output::emit_error(
            format,
            &Diagnostic::denied(
                "WIRE-05",
                "WitnessRejected",
                &format!("witness path cannot be inspected: {err}"),
                "choose a readable owner-only witness path",
            ),
        )
    })
}

/// One witness custody, divergence or anchoring failure (exit 3).
fn witness_failure(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::denied(
            "WIRE-05",
            "WitnessRejected",
            &format!("external witness rejected: {err}"),
            "restore the owner-only witness file that anchors this flight journal",
        ),
    )
}

/// Whether one append or seal failed only because the witness anchor failed.
fn unanchored(err: &Error) -> bool {
    err.kind() == PortErrorKind::Ambiguous && err.code() == UNANCHORED_CODE
}

fn failure(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::unavailable(
            "FSM-05",
            "FlightRecorderFailed",
            &err.to_string(),
            "verify the flight database path and free capacity before actuating",
        ),
    )
}

#[cfg(test)]
mod tests {
    use demo_adapter_sqlite::{AuditKey, AuditWitness, FlightConfig, FlightLog};
    use demo_core::MonotonicNanos;
    use demo_ports::{Error, PortErrorKind};

    use super::{Recorder, UNANCHORED_CODE};
    use crate::cli::OutputFormat;

    /// [WIRE-05] An unanchored checkpoint is re-anchored through the path-based reconciler.
    #[test]
    fn reconcile_unanchored_restores_a_committed_checkpoint() {
        let dir = tempfile::tempdir().expect("dir");
        let flight_path = dir.path().join("flight.db");
        let witness_path = dir.path().join("witness.bin");
        let key_path = dir.path().join("audit.key");
        std::fs::write(&key_path, [7_u8; 32]).expect("write key");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600))
                .expect("key mode");
        }
        let key = AuditKey::from_file(&key_path).expect("key");
        let bounds = FlightConfig::try_new(4, 100, MonotonicNanos::new(1)).expect("bounds");
        let witness = AuditWitness::create(&witness_path).expect("witness");
        let mut log =
            FlightLog::create_with_witness(&flight_path, bounds, witness).expect("create");
        log.seal(&[1_u8; 15], &key).expect("seal");
        // Simulate the witness losing its terminal record after the seal committed.
        std::fs::write(&witness_path, b"").expect("rollback");
        let mut recorder = Recorder {
            log: Some((log, key)),
            flight_path: Some(flight_path),
            witness_path: Some(witness_path.clone()),
            format: OutputFormat::Json,
        };
        let unanchored = Error::new(PortErrorKind::Ambiguous, UNANCHORED_CODE);
        recorder.resolve(Err(unanchored)).expect("reconciled");
        let witness = AuditWitness::open(&witness_path).expect("witness");
        assert!(witness.latest().expect("latest").is_some());
    }
}
