//! Composition root for the in-memory and durable local simulators.

use std::process::ExitCode;

use demo_adapter_memory::{MemoryDriver, SessionClock};
use demo_adapter_sqlite::{Journal, Recovery, canonical_intent};
use demo_core::{CommandId, Millimeters};
use demo_engine_control::Engine;
use demo_ports::{ActuationBus, InboundEvent, IntentStore, OutboundCommand, Outbox};

use crate::cli::ParsedCommand;
use crate::config::RuntimeConfig;
use crate::error::{Error, ErrorKind};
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
    run_live_step(config, command, step_mm)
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

fn run_live_step(config: RuntimeConfig, command: &ParsedCommand, step_mm: Millimeters) -> ExitCode {
    let mut engine = Engine::new(config.engine);

    let mut outbox = Outbox::with_capacity_exact(16);
    let Ok(command_id) = CommandId::try_new(command.journal.as_ref().map_or(1, |(_, id)| *id))
    else {
        return ExitCode::from(1);
    };
    let intent = canonical_intent(command_id, step_mm);
    let mut driver = match prepare(config, command, intent) {
        Ok(Some(driver)) => driver,
        Ok(None) => {
            output::emit_success(command.output, step_mm.as_u32(), false, 0);
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            output::emit_error(
                command.output,
                "STOR-02",
                "JournalRejected",
                &err.to_string(),
                "verify journal, command ID and original parameters before retry",
            );
            return ExitCode::from(4);
        }
    };
    execute_intent(&mut engine, &mut driver, command, intent, &mut outbox)
}

fn execute_intent(
    engine: &mut Engine,
    driver: &mut Backend,
    command: &ParsedCommand,
    intent: demo_core::Intent,
    outbox: &mut Outbox,
) -> ExitCode {
    let step_mm = intent.step_mm;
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
        return ExitCode::from(5);
    }
    if let Err(err) = engine.step(now, InboundEvent::SubmitActuation(intent), outbox) {
        output::emit_error(
            command.output,
            "AUTH-04",
            "PolicyDenied",
            &err.to_string(),
            "reduce displacement or verify interlock state via `--dry-run`",
        );
        return ExitCode::from(5);
    }
    let [OutboundCommand::PersistIntent(pending)] = outbox.as_slice() else {
        return ExitCode::from(5);
    };
    let receipt = *pending;
    if let Err(err) = driver.store().persist_intent(receipt) {
        output::emit_error(
            command.output,
            "STOR-01",
            "IntentRejected",
            &err.to_string(),
            "retry the original pending ID and parameters before starting new work",
        );
        return ExitCode::from(4);
    }
    outbox.clear();
    if let Err(err) = engine.step(
        clock.sample(),
        InboundEvent::IntentPersisted(receipt),
        outbox,
    ) {
        output::emit_error(
            command.output,
            "FSM-01",
            "DomainHalt",
            &err.to_string(),
            "inspect durable journal and reconcile ambiguous intents",
        );
        return ExitCode::from(5);
    }
    let [OutboundCommand::DispatchReady { command_id: ready }] = outbox.as_slice() else {
        return ExitCode::from(5);
    };
    let count = match dispatch(engine, driver, command, *ready, &clock) {
        Ok(count) => count,
        Err(exit) => return exit,
    };
    output::emit_success(command.output, step_mm.as_u32(), false, count);
    ExitCode::SUCCESS
}

fn dispatch(
    engine: &mut Engine,
    driver: &mut Backend,
    command: &ParsedCommand,
    ready: CommandId,
    clock: &SessionClock,
) -> Result<usize, ExitCode> {
    let permit = match engine.claim_dispatch(clock.sample(), ready) {
        Ok(permit) => permit,
        Err(err) => {
            output::emit_error(
                command.output,
                "AUTH-02",
                "DispatchDenied",
                &err.to_string(),
                "check lease and interlock",
            );
            return Err(ExitCode::from(5));
        }
    };
    let result = match driver {
        Backend::Memory(memory) => memory.transmit(permit, clock.sample()).map(|()| 1),
        Backend::Local(journal) => journal.apply(permit, || clock.sample()).map(usize::from),
    };
    result.map_err(|err| {
        let (rule, kind, status) = match (err.kind(), &driver) {
            (demo_ports::PortErrorKind::Auth, _) => ("AUTH-02", "DispatchDenied", 5),
            (_, Backend::Local(_)) => ("STOR-01", "JournalRejected", 4),
            (_, Backend::Memory(_)) => ("WIRE-02", "Connectivity", 4),
        };
        output::emit_error(
            command.output,
            rule,
            kind,
            &err.to_string(),
            "reconcile before retrying",
        );
        ExitCode::from(status)
    })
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
