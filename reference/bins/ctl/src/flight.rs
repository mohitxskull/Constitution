//! Optional flight recording of every state-mutating engine input (`[FSM-05]`).

use std::path::Path;
use std::process::ExitCode;

use demo_adapter_sqlite::{AuditKey, FlightAction, FlightConfig, FlightLog};
use demo_core::{CommandId, MonotonicNanos};
use demo_engine_control::Engine;
use demo_ports::{Error, InboundEvent};

use crate::cli::{OutputFormat, ParsedCommand};
use crate::config::RuntimeConfig;
use crate::output;

/// Records actions before the engine applies them, then seals the final state.
#[derive(Debug)]
pub struct Recorder {
    log: Option<(FlightLog, AuditKey)>,
    format: OutputFormat,
}

impl Recorder {
    /// Create a fresh journal when `--flight-path` is present.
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
        let log = match (&command.flight_path, key) {
            (Some(path), Some(key)) => {
                let bounds = FlightConfig::try_new(
                    config.engine.active_slots_max(),
                    config.engine.watchdog_lease_ns_max(),
                    now,
                )
                .map_err(|err| failure(command.output, &err))?;
                let log = FlightLog::create(Path::new(path), bounds)
                    .map_err(|err| failure(command.output, &err))?;
                Some((log, key))
            }
            (None, None) => None,
            _ => return Err(ExitCode::from(2)),
        };
        Ok(Self {
            log,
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
        let format = self.format;
        if let Some((log, key)) = self.log.as_mut() {
            log.seal(&engine.state_bytes(), key)
                .map_err(|err| failure(format, &err))?;
        }
        Ok(())
    }

    fn record(&mut self, action: FlightAction) -> Result<(), ExitCode> {
        let format = self.format;
        if let Some((log, key)) = self.log.as_mut() {
            log.append(action, key)
                .map_err(|err| failure(format, &err))?;
        }
        Ok(())
    }
}

fn failure(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(
        format,
        "FSM-05",
        "FlightRecorderFailed",
        &err.to_string(),
        "verify the flight database path and free capacity before actuating",
    );
    ExitCode::from(4)
}
