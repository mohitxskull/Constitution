//! Engine active state backed by deterministic `BTreeMap` and [`demo_core::FixedArena`].

use alloc::collections::BTreeMap;

use demo_core::{ActuationPermit, CommandId, FixedArena, Intent, LifecycleState, SlotId};

extern crate alloc;

/// Tracked active command record stored in contiguous arena memory.
#[derive(Debug)]
pub struct TrackedCommand {
    /// Immutable input retained for duplicate and receipt checks.
    pub intent: Intent,
    /// Moves out exactly once on the Ready to Dispatched edge.
    pub(crate) permit: Option<ActuationPermit>,
    /// Current lifecycle state.
    pub lifecycle: LifecycleState,
}

/// Deterministic working state owned exclusively by [`crate::Engine`].
#[derive(Debug)]
pub struct EngineState {
    /// Contiguous pre-allocated command arena.
    pub arena: FixedArena<TrackedCommand>,
    /// Deterministic ordered index from [`CommandId`] to [`SlotId`].
    pub by_id: BTreeMap<CommandId, SlotId>,
}

impl EngineState {
    /// Pre-allocate active state storage at startup.
    #[must_use]
    pub fn with_capacity(active_slots_max: u32) -> Self {
        Self {
            arena: FixedArena::with_capacity_exact(active_slots_max),
            by_id: BTreeMap::new(),
        }
    }
}
