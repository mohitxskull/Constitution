//! Ambiguous-record reconciliation helpers for cold-start and timeout recovery.
//!
//! Tick reconciliation is paced: the watchdog renewal is emitted first and at most as many
//! reconciliation queries are appended as the outbox has room for. A rotating cursor over the
//! ordered command index guarantees every ambiguous record is eventually queried without
//! starving the watchdog (`[SAFE-02]`, `[MEM-05]`).

use demo_core::{CommandId, LifecycleState};
use demo_ports::{OutboundCommand, Outbox};

use crate::error::Error;
use crate::state::EngineState;

/// Emit reconciliation queries for every tracked command currently in [`LifecycleState::Ambiguous`].
///
/// # Errors
///
/// Returns [`crate::ErrorKind::OutboxFull`] if `outbox` cannot hold every pending query; the
/// caller's existing prefix is preserved because the batch is atomic.
pub fn queue_ambiguous_queries(state: &EngineState, outbox: &mut Outbox) -> Result<u32, Error> {
    let entry_count = u32::try_from(state.by_id.len()).unwrap_or(u32::MAX);
    let mut scan = TickScan::new(state, 0, entry_count, entry_count);
    outbox.append_batch(core::iter::from_fn(|| scan.next_query()))?;
    Ok(scan.emitted)
}

/// Append one watchdog renewal (when permitted) followed by a bounded slice of queries.
///
/// The renewal is planned first so ambiguous reconciliation can never consume its slot. On
/// success `cursor` advances past the entries examined for this tick.
pub(crate) fn queue_tick(
    state: &EngineState,
    cursor: &mut u32,
    outbox: &mut Outbox,
    renewal: Option<OutboundCommand>,
) -> Result<u32, Error> {
    let entry_count = u32::try_from(state.by_id.len()).unwrap_or(u32::MAX);
    let start = if entry_count == 0 {
        0
    } else {
        cursor.checked_rem(entry_count).unwrap_or(0)
    };
    let available = u32::try_from(
        outbox
            .capacity_max()
            .saturating_sub(outbox.as_slice().len()),
    )
    .unwrap_or(u32::MAX);
    let reserved_for_renewal = u32::from(renewal.is_some());
    let budget = available.saturating_sub(reserved_for_renewal);
    let mut scan = TickScan::new(state, start, entry_count, budget);
    let batch = renewal
        .map(Ok)
        .into_iter()
        .chain(core::iter::from_fn(|| scan.next_query()));
    outbox.append_batch(batch)?;
    *cursor = scan.index;
    Ok(scan.emitted)
}

/// Bounded ring scan over the ordered command index.
struct TickScan<'a> {
    state: &'a EngineState,
    /// Next ordered entry to examine; wraps at `entry_count`.
    index: u32,
    entry_count: u32,
    /// Entries examined in this scan.
    scanned: u32,
    /// Reconciliation queries produced in this scan.
    emitted: u32,
    /// Maximum queries this scan may produce.
    budget: u32,
}

impl<'a> TickScan<'a> {
    const fn new(state: &'a EngineState, start: u32, entry_count: u32, budget: u32) -> Self {
        Self {
            state,
            index: start,
            entry_count,
            scanned: 0,
            emitted: 0,
            budget,
        }
    }

    /// Produce the next reconciliation query, or `None` when the slice is drained.
    fn next_query(&mut self) -> Option<Result<OutboundCommand, Error>> {
        while self.scanned < self.entry_count && self.emitted < self.budget {
            let position = self.index;
            self.advance();
            self.scanned = self.scanned.saturating_add(1);
            let Some((command_id, slot_id)) = self.state.by_id.entry(position) else {
                continue;
            };
            match self.state.arena.get(*slot_id) {
                Ok(record) if record.lifecycle == LifecycleState::Ambiguous => {
                    self.emitted = self.emitted.saturating_add(1);
                    return Some(Ok(OutboundCommand::ReconcileExternal {
                        command_id: *command_id,
                    }));
                }
                Ok(_) => {}
                Err(error) => return Some(Err(Error::from(error))),
            }
        }
        None
    }

    fn advance(&mut self) {
        let last = self.entry_count.saturating_sub(1);
        self.index = if self.index >= last {
            0
        } else {
            self.index.saturating_add(1)
        };
    }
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
