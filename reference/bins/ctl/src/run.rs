//! Composition root for the in-memory and durable local simulators.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use demo_adapter_memory::{MemoryDriver, SessionClock};
use demo_adapter_sqlite::{AuditKey, AuditWitness, FlightLog, Journal, Recovery, canonical_intent};
use demo_core::{CommandId, Millimeters};
use demo_engine_control::Engine;
use demo_ports::{ActuationBus, InboundEvent, IntentStore, OutboundCommand, Outbox};

use crate::cli::{OutputFormat, ParsedCommand};
use crate::config::RuntimeConfig;
use crate::error::{Diagnostic, Error};
use crate::flight::Recorder;
use crate::output;
use crate::startup::{self, AuditChain, ClockDomain, ClockEvidence, PostInputs, StorageEvidence};

/// Outbox slots reserved for one engine step; bounded by active engine slots at startup.
const OUTBOX_CAPACITY: usize = 16;

/// Execute a validated CLI command and map outcomes to the total exit-code contract.
pub fn execute(command: &ParsedCommand) -> ExitCode {
    let config = match RuntimeConfig::default_bounded() {
        Ok(config) => config,
        Err(err) => return output::emit_error(command.output, &err.diagnostic()),
    };
    let step_mm = match Millimeters::try_new(command.step_mm) {
        Ok(mm) => mm,
        Err(err) => {
            return output::emit_error(
                command.output,
                &Diagnostic::invalid_input(
                    "NUM-03",
                    "BoundExceeded",
                    &err.to_string(),
                    "specify `--step-mm` within hardware travel limits",
                ),
            );
        }
    };
    if let Err(err) = demo_core::check_displacement(step_mm) {
        return output::emit_error(
            command.output,
            &Diagnostic::denied(
                "AUTH-04",
                "PolicyDenied",
                &err.to_string(),
                "reduce displacement to the single-step limit",
            ),
        );
    }
    if command.dry_run {
        output::emit_success(command.output, step_mm.as_u32(), true, 0);
        return ExitCode::SUCCESS;
    }
    if let Err(err) = startup::harden_process() {
        return emit_post_error(command.output, &err);
    }
    // Custody of an existing witness is checked before any key-bearing I/O.
    if let Some(witness_path) = command.witness_path.as_deref()
        && let Err(exit) = crate::flight::precheck_witness(witness_path, command.output)
    {
        return exit;
    }
    let command_id = match CommandId::try_new(command.journal.as_ref().map_or(1, |(_, id)| *id)) {
        Ok(command_id) => command_id,
        Err(err) => {
            return output::emit_error(
                command.output,
                &Diagnostic::invalid_input(
                    "CLI-03",
                    "InvalidInput",
                    &err.to_string(),
                    "supply a nonzero `--command-id`",
                ),
            );
        }
    };
    let intent = canonical_intent(command_id, step_mm);
    if let Some(path) = &command.confirm_token_file
        && let Err(err) = crate::config::consume_confirmation(path, intent)
    {
        return output::emit_error(command.output, &err.diagnostic());
    }
    let audit_key = match RuntimeConfig::audit_key(command.audit_key_file.as_deref()) {
        Ok(key) => key,
        Err(err) => return output::emit_error(command.output, &err.diagnostic()),
    };
    run_live_step(config, command, intent, audit_key)
}

fn run_live_step(
    config: RuntimeConfig,
    command: &ParsedCommand,
    intent: demo_core::Intent,
    audit_key: Option<AuditKey>,
) -> ExitCode {
    let outcome = match Session::open(config, command, intent, audit_key) {
        Ok(Some(mut session)) => session.run(intent),
        Ok(None) => Ok(0),
        Err(exit) => Err(exit),
    };
    match outcome {
        Ok(count) => {
            output::emit_success(command.output, intent.step_mm.as_u32(), false, count);
            ExitCode::SUCCESS
        }
        Err(exit) => exit,
    }
}

struct Session<'a> {
    engine: Engine,
    driver: Backend,
    command: &'a ParsedCommand,
    clock: SessionClock,
    outbox: Outbox,
    recorder: Recorder,
}

impl<'a> Session<'a> {
    fn open(
        config: RuntimeConfig,
        command: &'a ParsedCommand,
        intent: demo_core::Intent,
        audit_key: Option<AuditKey>,
    ) -> Result<Option<Self>, ExitCode> {
        let mut engine = Engine::new(config.engine);
        let prepared = match prepare(config, command, intent) {
            Ok(Some(prepared)) => prepared,
            Ok(None) => return Ok(None),
            Err(err) => {
                return Err(output::emit_error(
                    command.output,
                    &Diagnostic::unavailable(
                        "STOR-02",
                        "JournalRejected",
                        &err.to_string(),
                        "verify journal, command ID and original parameters before retry",
                    ),
                ));
            }
        };
        let clock = SessionClock::start();
        run_post(
            config,
            command,
            prepared.storage,
            &clock,
            audit_key.as_ref(),
        )?;
        let now = clock.sample();
        if let Err(err) = engine.arm_nominal(now) {
            return Err(output::emit_error(
                command.output,
                &Diagnostic::halted(
                    "AUTH-02",
                    "LeaseDenied",
                    &err.to_string(),
                    "check startup lease bounds",
                ),
            ));
        }
        let recorder = Recorder::open(command, config, now, audit_key)?;
        Ok(Some(Self {
            engine,
            driver: prepared.backend,
            command,
            clock,
            outbox: Outbox::with_capacity_exact(OUTBOX_CAPACITY),
            recorder,
        }))
    }

    fn run(&mut self, intent: demo_core::Intent) -> Result<usize, ExitCode> {
        let now = self.clock.sample();
        let submit = InboundEvent::SubmitActuation(intent);
        self.recorder.step(now, submit)?;
        if let Err(err) = self.engine.step(now, submit, &mut self.outbox) {
            return Err(step_failure(self.command.output, &err));
        }
        let [OutboundCommand::PersistIntent(pending)] = self.outbox.as_slice() else {
            return Err(output::emit_error(
                self.command.output,
                &Diagnostic::halted(
                    "FSM-01",
                    "DomainHalt",
                    "engine emitted an unexpected outbox shape for a submitted intent",
                    "inspect the engine transition table and durable journal",
                ),
            ));
        };
        let receipt = *pending;
        if let Err(err) = self.driver.store().persist_intent(receipt) {
            return Err(store_failure(self.command.output, &err));
        }
        self.outbox.clear();
        let committed = self.clock.sample();
        let persisted = InboundEvent::IntentPersisted(receipt);
        self.recorder.step(committed, persisted)?;
        if let Err(err) = self.engine.step(committed, persisted, &mut self.outbox) {
            return Err(transition_failure(self.command.output, &err));
        }
        let [OutboundCommand::DispatchReady { command_id: ready }] = self.outbox.as_slice() else {
            return Err(output::emit_error(
                self.command.output,
                &Diagnostic::halted(
                    "FSM-01",
                    "DomainHalt",
                    "engine emitted an unexpected outbox shape after persistence",
                    "inspect the engine transition table and durable journal",
                ),
            ));
        };
        let ready = *ready;
        let claimed_at = self.clock.sample();
        self.recorder.claim(claimed_at, ready)?;
        let permit = match self.engine.claim_dispatch(claimed_at, ready) {
            Ok(permit) => permit,
            Err(err) => return Err(claim_failure(self.command.output, &err)),
        };
        let result = match &mut self.driver {
            Backend::Memory(memory) => memory.transmit(permit, self.clock.sample()).map(|()| 1),
            Backend::Local(journal) => journal
                .apply(permit, || self.clock.sample())
                .map(usize::from),
        };
        let count = match result {
            Ok(count) => count,
            Err(err) => return Err(dispatch_failure(self.command.output, &err, &self.driver)),
        };
        self.recorder.seal(&self.engine)?;
        Ok(count)
    }
}

fn step_failure(format: OutputFormat, err: &demo_engine_control::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::denied(
            "AUTH-04",
            "PolicyDenied",
            &err.to_string(),
            "reduce displacement or verify interlock state via `--dry-run`",
        ),
    )
}

fn transition_failure(format: OutputFormat, err: &demo_engine_control::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::halted(
            "FSM-01",
            "DomainHalt",
            &err.to_string(),
            "inspect durable journal and reconcile ambiguous intents",
        ),
    )
}

fn claim_failure(format: OutputFormat, err: &demo_engine_control::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::halted(
            "AUTH-02",
            "DispatchDenied",
            &err.to_string(),
            "check lease and interlock",
        ),
    )
}

fn store_failure(format: OutputFormat, err: &demo_ports::Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::unavailable(
            "STOR-01",
            "IntentRejected",
            &err.to_string(),
            "retry the original pending ID and parameters before starting new work",
        ),
    )
}

fn dispatch_failure(format: OutputFormat, err: &demo_ports::Error, driver: &Backend) -> ExitCode {
    let message = err.to_string();
    let diagnostic = match (err.kind(), driver) {
        (demo_ports::PortErrorKind::Auth, _) => Diagnostic::denied(
            "AUTH-02",
            "DispatchDenied",
            &message,
            "verify the audit key and policy approval before retrying",
        ),
        (_, Backend::Local(_)) => Diagnostic::unavailable(
            "STOR-01",
            "JournalRejected",
            &message,
            "reconcile before retrying",
        ),
        (_, Backend::Memory(_)) => Diagnostic::unavailable(
            "WIRE-02",
            "Connectivity",
            &message,
            "reconcile before retrying",
        ),
    };
    output::emit_error(format, &diagnostic)
}

enum Backend {
    Memory(MemoryDriver),
    Local(Journal),
}

impl Backend {
    fn store(&mut self) -> &mut dyn IntentStore {
        match self {
            Self::Memory(memory) => memory,
            Self::Local(journal) => journal,
        }
    }
}

/// Evidence carried from a successful adapter startup into the POST.
struct Prepared {
    backend: Backend,
    storage: StorageEvidence,
}

/// Run the external half of the `[AUTH-05]` POST and print its redacted one-line report.
fn run_post(
    config: RuntimeConfig,
    command: &ParsedCommand,
    storage: StorageEvidence,
    clock: &SessionClock,
    audit_key: Option<&AuditKey>,
) -> Result<(), ExitCode> {
    let intent_directory = command
        .journal
        .as_ref()
        .map_or_else(|| PathBuf::from("."), |(path, _)| parent_directory(path));
    let flight_directory = command.flight_path.as_deref().map(parent_directory);
    let disk = match startup::probe_disk(&intent_directory, flight_directory.as_deref()) {
        Ok(disk) => disk,
        Err(err) => return Err(emit_post_error(command.output, &err)),
    };
    let clock_start = clock.sample();
    let clock_end = clock.sample();
    let inputs = PostInputs {
        storage,
        audit: audit_chain(command, audit_key),
        clock: ClockEvidence {
            domain: ClockDomain::Monotonic,
            start: clock_start,
            end: clock_end,
        },
        crypto: startup::crypto_kat(),
        disk,
        active_slots_max: config.engine.active_slots_max(),
        watchdog_lease_ns_max: config.engine.watchdog_lease_ns_max(),
        outbox_capacity: OUTBOX_CAPACITY,
        flight_path_requested: command.flight_path.is_some(),
        audit_key_requested: command.audit_key_file.is_some(),
    };
    match startup::check(&inputs) {
        Ok(report) => {
            output::write_stderr_line(&report.to_string());
            Ok(())
        }
        Err(err) => Err(emit_post_error(command.output, &err)),
    }
}

fn emit_post_error(format: OutputFormat, err: &Error) -> ExitCode {
    output::emit_error(
        format,
        &Diagnostic::halted(
            err.code(),
            "StartupSelfTest",
            err.message(),
            err.remediation(),
        ),
    )
}

/// Classify audit-chain evidence for the optional flight journal before arming.
fn audit_chain(command: &ParsedCommand, key: Option<&AuditKey>) -> AuditChain {
    let Some(path) = command.flight_path.as_deref() else {
        return AuditChain::Absent;
    };
    let Some(key) = key else {
        return AuditChain::Rejected;
    };
    let path = Path::new(path);
    match path.try_exists() {
        Ok(false) => return AuditChain::Fresh,
        Ok(true) => {}
        Err(_err) => return AuditChain::Rejected,
    }
    match command.witness_path.as_deref() {
        Some(witness_path) => verify_with_witness(path, Path::new(witness_path), key),
        None => match FlightLog::open(path, key) {
            Ok(_session) => AuditChain::Verified,
            Err(_err) => AuditChain::Rejected,
        },
    }
}

/// Verify an existing journal against its witness, re-anchoring a checkpoint the
/// witness never received after a crash (`[WIRE-05]`).
///
/// The path-based reconciler re-verifies the complete audit chain before it
/// appends, so a tampered journal is rejected without growing the witness.
fn verify_with_witness(path: &Path, witness_path: &Path, key: &AuditKey) -> AuditChain {
    let Ok(mut witness) = AuditWitness::open(witness_path) else {
        return AuditChain::Rejected;
    };
    if FlightLog::open_with_witness(path, key, &witness).is_ok() {
        return AuditChain::Verified;
    }
    match FlightLog::reconcile(path, &mut witness, key) {
        Ok(_anchored) => match FlightLog::open_with_witness(path, key, &witness) {
            Ok(_session) => AuditChain::Verified,
            Err(_err) => AuditChain::Rejected,
        },
        Err(_err) => AuditChain::Rejected,
    }
}

/// Directory whose free space bounds growth of `path`.
fn parent_directory(path: &str) -> PathBuf {
    match Path::new(path).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn prepare(
    config: RuntimeConfig,
    command: &ParsedCommand,
    intent: demo_core::Intent,
) -> Result<Option<Prepared>, demo_ports::Error> {
    let Some((path, _)) = &command.journal else {
        return Ok(Some(Prepared {
            backend: Backend::Memory(MemoryDriver::new(config.adapter, 42)),
            storage: StorageEvidence::MemoryEphemeral,
        }));
    };
    let journal = Journal::open(Path::new(path))?;
    let storage = StorageEvidence::JournalVerified;
    match journal.recover(intent)? {
        Recovery::Applied => Ok(None),
        Recovery::Absent | Recovery::Pending => Ok(Some(Prepared {
            backend: Backend::Local(journal),
            storage,
        })),
    }
}
