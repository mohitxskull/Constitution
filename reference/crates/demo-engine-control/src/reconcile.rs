//! Ambiguous-record reconciliation helpers for cold-start and timeout recovery.

use demo_core::{CommandId, LifecycleState};
use demo_ports::{OutboundCommand, Outbox};

use crate::error::Error;
use crate::state::EngineState;

/// Emit reconciliation queries for every tracked command currently in [`LifecycleState::Ambiguous`].
///
/// # Errors
///
/// Returns [`crate::ErrorKind::OutboxFull`] if `outbox` reaches its pre-allocated capacity.
pub fn queue_ambiguous_queries(state: &EngineState, outbox: &mut Outbox) -> Result<u32, Error> {
    let mut queued: u32 = 0;
    for (&command_id, &slot_id) in &state.by_id {
        let record = state.arena.get(slot_id)?;
        if matches!(record.lifecycle, LifecycleState::Ambiguous) {
            outbox.push(OutboundCommand::ReconcileExternal { command_id })?;
            queued = queued.saturating_add(1);
        }
    }
    Ok(queued)
}

/// Check whether `command_id` is currently blocked in an ambiguous state.
#[must_use]
pub fn is_ambiguous(state: &EngineState, command_id: CommandId) -> bool {
    let Some(&slot_id) = state.by_id.get(&command_id) else {
        return false;
    };
    state
        .arena
        .get(slot_id)
        .is_ok_and(|rec| matches!(rec.lifecycle, LifecycleState::Ambiguous))
}
