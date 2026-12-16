//! Composition root for the in-memory and durable local simulators.

use std::process::ExitCode;

use demo_adapter_memory::{MemoryDriver, SessionClock};
use demo_adapter_sqlite::{AuditKey, Journal, Recovery, canonical_intent};
use demo_core::{CommandId, Millimeters};
use demo_engine_control::Engine;
use demo_ports::{ActuationBus, InboundEvent, IntentStore, OutboundCommand, Outbox};

use crate::cli::{OutputFormat, ParsedCommand};
use crate::config::RuntimeConfig;
use crate::error::{Error, ErrorKind};
use crate::flight::Recorder;
use crate::output;

/// Execute a validated CLI command and map outcomes to the total exit-code contract.
pub fn execute(command: &ParsedCommand) -> ExitCode {
    let config = match RuntimeConfig::default_bounded() {
        Ok(config) => config,
        Err(err) => {
            output::emit_error(
                command.output,
                err.code(),
                "InvalidInput",
                err.message(),
                err.remediation(),
            );
            return ExitCode::from(2);
        }
    };
    let step_mm = match Millimeters::try_new(command.step_mm) {
        Ok(mm) => mm,
        Err(err) => {
            output::emit_error(
                command.output,
                "NUM-03",
                "BoundExceeded",
                &err.to_string(),
                "specify `--step-mm` within hardware travel limits",
            );
            return ExitCode::from(2);
        }
    };
    if let Err(err) = demo_core::check_displacement(step_mm) {
        output::emit_error(
            command.output,
            "AUTH-04",
            "PolicyDenied",
            &err.to_string(),
            "reduce displacement to the single-step limit",
        );
        return ExitCode::from(5);
    }
    if command.dry_run {
        output::emit_success(command.output, step_mm.as_u32(), true, 0);
        return ExitCode::SUCCESS;
    }
    if let Some(path) = &command.confirm_token_file
        && let Err(err) = verify_confirm_token_file(path)
    {
        output::emit_error(
            command.output,
            err.code(),
            "Auth",
            err.message(),
            err.remediation(),
        );
        return match err.kind() {
            ErrorKind::Auth => ExitCode::from(3),
            ErrorKind::InvalidInput => ExitCode::from(2),
        };
    }
    let audit_key = match RuntimeConfig::audit_key(command.audit_key_file.as_deref()) {
        Ok(key) => key,
        Err(err) => {
            output::emit_error(
                command.output,
                err.code(),
                "Auth",
                err.message(),
                err.remediation(),
            );
            return ExitCode::from(3);
        }
    };
    run_live_step(config, command, step_mm, audit_key)
}

fn verify_confirm_token_file(path: &str) -> Result<(), Error> {
    let metadata = std::fs::metadata(path).map_err(|_| {
        Error::new(
            ErrorKind::Auth,
            "CLI-04",
            "confirmation token file is unreadable",
            "provide an existing owner-only `0600` confirmation token file",
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if (mode & 0o077) != 0 {
            return Err(Error::new(
                ErrorKind::Auth,
                "SEC-03",
                format!("confirmation token file has insecure permissions {mode:04o}"),
                "restrict file permissions via `chmod 0600 <path>`",
            ));
        }
    }
    Ok(())
}

fn run_live_step(
    config: RuntimeConfig,
    command: &ParsedCommand,
    step_mm: Millimeters,
    audit_key: Option<AuditKey>,
) -> ExitCode {
    let Ok(command_id) = CommandId::try_new(command.journal.as_ref().map_or(1, |(_, id)| *id))
    else {
        return ExitCode::from(1);
    };
    let intent = canonical_intent(command_id, step_mm);
    let outcome = match Session::open(config, command, intent, audit_key) {
        Ok(Some(mut session)) => session.run(intent),
        Ok(None) => Ok(0),
        Err(exit) => Err(exit),
    };
    match outcome {
        Ok(count) => {
            output::emit_success(command.output, step_mm.as_u32(), false, count);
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
        let driver = match prepare(config, command, intent) {
            Ok(Some(driver)) => driver,
            Ok(None) => return Ok(None),
            Err(err) => {
                output::emit_error(
                    command.output,
                    "STOR-02",
                    "JournalRejected",
                    &err.to_string(),
                    "verify journal, command ID and original parameters before retry",
                );
                return Err(ExitCode::from(4));
            }
        };
        let clock = SessionClock::start();
        let now = clock.sample();
        if let Err(err) = engine.arm_nominal(now) {
            output::emit_error(
                command.output,
                "AUTH-02",
                "LeaseDenied",
                &err.to_string(),
                "check startup lease bounds",
            );
            return Err(ExitCode::from(5));
        }
        let recorder = Recorder::open(command, config, now, audit_key)?;
        Ok(Some(Self {
            engine,
            driver,
            command,
            clock,
            outbox: Outbox::with_capacity_exact(16),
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
            return Err(ExitCode::from(5));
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
            return Err(ExitCode::from(5));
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
        "AUTH-04",
        "PolicyDenied",
        &err.to_string(),
        "reduce displacement or verify interlock state via `--dry-run`",
    );
    ExitCode::from(5)
}

fn transition_failure(format: OutputFormat, err: &demo_engine_control::Error) -> ExitCode {
    output::emit_error(
        format,
        "FSM-01",
        "DomainHalt",
        &err.to_string(),
        "inspect durable journal and reconcile ambiguous intents",
    );
    ExitCode::from(5)
}

fn claim_failure(format: OutputFormat, err: &demo_engine_control::Error) -> ExitCode {
    output::emit_error(
        format,
        "AUTH-02",
        "DispatchDenied",
        &err.to_string(),
        "check lease and interlock",
    );
    ExitCode::from(5)
}

fn store_failure(format: OutputFormat, err: &demo_ports::Error) -> ExitCode {
    output::emit_error(
        format,
        "STOR-01",
        "IntentRejected",
        &err.to_string(),
        "retry the original pending ID and parameters before starting new work",
    );
    ExitCode::from(4)
}

fn dispatch_failure(format: OutputFormat, err: &demo_ports::Error, driver: &Backend) -> ExitCode {
    let (rule, kind, status) = match (err.kind(), driver) {
        (demo_ports::PortErrorKind::Auth, _) => ("AUTH-02", "DispatchDenied", 5),
        (_, Backend::Local(_)) => ("STOR-01", "JournalRejected", 4),
        (_, Backend::Memory(_)) => ("WIRE-02", "Connectivity", 4),
    };
    output::emit_error(
        format,
        rule,
        kind,
        &err.to_string(),
        "reconcile before retrying",
    );
    ExitCode::from(status)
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

fn prepare(
    config: RuntimeConfig,
    command: &ParsedCommand,
    intent: demo_core::Intent,
) -> Result<Option<Backend>, demo_ports::Error> {
    let Some((path, _)) = &command.journal else {
        return Ok(Some(Backend::Memory(MemoryDriver::new(config.adapter, 42))));
    };
    let journal = Journal::open(std::path::Path::new(path))?;
    match journal.recover(intent)? {
        Recovery::Applied => Ok(None),
        Recovery::Absent | Recovery::Pending => Ok(Some(Backend::Local(journal))),
    }
}
