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
    queue_tick(state, outbox, None)
}

pub(crate) fn queue_tick(
    state: &EngineState,
    outbox: &mut Outbox,
    renewal: Option<OutboundCommand>,
) -> Result<u32, Error> {
    let mut queued: u32 = 0;
    let queries =
        state
            .by_id
            .iter()
            .filter_map(|(command_id, slot_id)| match state.arena.get(*slot_id) {
                Err(err) => Some(Err(Error::from(err))),
                Ok(record) if record.lifecycle == LifecycleState::Ambiguous => {
                    queued = queued.saturating_add(1);
                    Some(Ok(OutboundCommand::ReconcileExternal {
                        command_id: *command_id,
                    }))
                }
                Ok(_) => None,
            });
    outbox.append_batch(queries.chain(renewal.map(Ok)))?;
    Ok(queued)
}

/// Check whether `command_id` is currently blocked in an ambiguous state.
#[must_use]
pub fn is_ambiguous(state: &EngineState, command_id: CommandId) -> bool {
    let Some(slot_id) = state.by_id.get(command_id) else {
        return false;
    };
    state
        .arena
        .get(slot_id)
        .is_ok_and(|rec| matches!(rec.lifecycle, LifecycleState::Ambiguous))
}
