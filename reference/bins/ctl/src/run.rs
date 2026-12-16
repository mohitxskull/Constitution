//! Composition root wiring `demo-engine-control` (`L2b`) to `demo-adapter-memory` (`L2a`).

use std::process::ExitCode;

use demo_adapter_memory::MemoryDriver;
use demo_core::{CommandId, Digest, Millimeters, MonotonicNanos};
use demo_engine_control::Engine;
use demo_ports::{ActuationBus, InboundEvent, IntentStore, OutboundCommand, Outbox};

use crate::cli::ParsedCommand;
use crate::config::RuntimeConfig;
use crate::output;

/// Execute a validated CLI command and map outcomes to the total exit-code contract.
pub fn execute(cmd: &ParsedCommand) -> ExitCode {
    let config = match RuntimeConfig::default_bounded() {
        Ok(cfg) => cfg,
        Err(err) => {
            output::emit_error(cmd.output, err.code(), "InvalidInput", &err.to_string());
            return ExitCode::from(2);
        }
    };
    let step_mm = match Millimeters::try_new(cmd.step_mm) {
        Ok(mm) => mm,
        Err(err) => {
            output::emit_error(cmd.output, "NUM-03", "BoundExceeded", &err.to_string());
            return ExitCode::from(2);
        }
    };
    if cmd.dry_run {
        output::emit_success(cmd.output, step_mm.as_u32(), true, 0);
        return ExitCode::SUCCESS;
    }
    if let Some(path) = &cmd.confirm_token_file
        && std::fs::metadata(path).is_err()
    {
        let err = crate::error::Error::new(
            crate::error::ErrorKind::Auth,
            "CLI-04",
            "confirmation token file unreadable; provide a 0600 token file",
        );
        output::emit_error(cmd.output, err.code(), "Auth", &err.to_string());
        return match err.kind() {
            crate::error::ErrorKind::Auth => ExitCode::from(3),
            crate::error::ErrorKind::InvalidInput => ExitCode::from(2),
        };
    }
    run_live_step(config, cmd, step_mm)
}

fn run_live_step(config: RuntimeConfig, cmd: &ParsedCommand, step_mm: Millimeters) -> ExitCode {
    let mut engine = Engine::new(config.engine);
    engine.arm_nominal();
    let mut driver = MemoryDriver::new(config.adapter, 42);
    let mut outbox = Outbox::with_capacity_exact(16);
    let Ok(command_id) = CommandId::try_new(1) else {
        return ExitCode::from(1);
    };
    let now = MonotonicNanos::new(1_000);
    let submit = InboundEvent::SubmitActuation {
        command_id,
        step_mm,
        command_hash: Digest::new([1_u8; 32]),
    };
    if let Err(err) = engine.step(now, submit, &mut outbox) {
        output::emit_error(cmd.output, "AUTH-04", "PolicyDenied", &err.to_string());
        return ExitCode::from(5);
    }
    for effect in outbox.as_slice() {
        if let OutboundCommand::PersistIntent {
            command_id: id,
            step_mm: mm,
        } = *effect
            && let Err(err) = driver.persist_intent(id, mm)
        {
            output::emit_error(cmd.output, "STOR-01", "Connectivity", &err.to_string());
            return ExitCode::from(4);
        }
    }
    outbox.clear();
    if let Err(err) = engine.step(
        now,
        InboundEvent::IntentPersisted { command_id },
        &mut outbox,
    ) {
        output::emit_error(cmd.output, "FSM-01", "DomainHalt", &err.to_string());
        return ExitCode::from(5);
    }
    for effect in outbox.as_slice() {
        if let OutboundCommand::TransmitBus {
            command_id: id,
            step_mm: mm,
        } = *effect
            && let Err(err) = driver.transmit(id, mm)
        {
            output::emit_error(cmd.output, "WIRE-02", "Connectivity", &err.to_string());
            return ExitCode::from(4);
        }
    }
    output::emit_success(
        cmd.output,
        step_mm.as_u32(),
        false,
        driver.transmitted().len(),
    );
    ExitCode::SUCCESS
}
