//! Active command records, the ordered command index and terminal slot reclamation.

use demo_core::{ActuationPermit, CommandId, FixedArena, Intent, LifecycleState, SlotId};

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

/// Fixed-capacity ordered index from [`CommandId`] to arena [`SlotId`].
///
/// Backed by a sorted `Vec` whose capacity is reserved at startup, so insertion and
/// iteration never allocate on the hot path (`[SAFE-04]`, `[MEM-01]`). The configured bound is
/// tracked explicitly because `Vec::capacity` is allocator-rounded and may exceed the request.
#[derive(Debug)]
pub struct CommandIndex {
    entries: Vec<(CommandId, SlotId)>,
    capacity_max: u32,
}

impl CommandIndex {
    /// Reserve the exact active-command capacity once at startup.
    #[must_use]
    pub fn with_capacity(active_slots_max: u32) -> Self {
        let capacity = usize::try_from(active_slots_max).unwrap_or(usize::MAX);
        Self {
            entries: Vec::with_capacity(capacity),
            capacity_max: active_slots_max,
        }
    }

    /// Number of tracked commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Configured number of index entries, equal to the arena slot capacity.
    #[must_use]
    pub const fn capacity_slots(&self) -> u32 {
        self.capacity_max
    }

    /// Whether no command is tracked.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate in ascending [`CommandId`] order for canonical replay encoding.
    pub fn iter(&self) -> impl Iterator<Item = (&CommandId, &SlotId)> {
        self.entries.iter().map(|(id, slot)| (id, slot))
    }

    /// Borrow the ordered entry at `index` for bounded cursor scans.
    #[must_use]
    pub fn entry(&self, index: u32) -> Option<(&CommandId, &SlotId)> {
        match usize::try_from(index) {
            Ok(position) => self.entries.get(position).map(|(id, slot)| (id, slot)),
            Err(_) => None,
        }
    }

    /// Resolve a command to its arena slot.
    #[must_use]
    pub fn get(&self, id: CommandId) -> Option<SlotId> {
        match self.entries.binary_search_by_key(&id, |(key, _)| *key) {
            Ok(position) => self.entries.get(position).map(|(_, slot)| *slot),
            Err(_) => None,
        }
    }

    /// Insert a command whose arena slot is already reserved, preserving order.
    ///
    /// # Panics
    ///
    /// Panics if the index is already at its configured capacity, which is an internal
    /// invariant corruption (`[SAFE-05]`); growing the `Vec` here would allocate on the hot path.
    pub fn insert(&mut self, id: CommandId, slot: SlotId) {
        match self.entries.binary_search_by_key(&id, |(key, _)| *key) {
            Ok(position) => {
                if let Some(entry) = self.entries.get_mut(position) {
                    entry.1 = slot;
                }
            }
            Err(position) => {
                let capacity = usize::try_from(self.capacity_max).unwrap_or(usize::MAX);
                assert!(
                    self.entries.len() < capacity,
                    "command index capacity must match arena capacity"
                );
                self.entries.insert(position, (id, slot));
            }
        }
    }

    /// Remove a tracked command, preserving ascending order, and return its arena slot.
    ///
    /// Shifts at most the currently tracked entries inside the pre-reserved buffer, so the
    /// operation never allocates on the hot path (`[MEM-01]`, `[SAFE-04]`). Returns [`None`]
    /// when the command is not tracked, which keeps stale notifications failing closed.
    pub fn remove(&mut self, id: CommandId) -> Option<SlotId> {
        match self.entries.binary_search_by_key(&id, |(key, _)| *key) {
            Ok(position) => Some(self.entries.remove(position).1),
            Err(_) => None,
        }
    }
}

/// Deterministic working state owned exclusively by [`crate::Engine`].
#[derive(Debug)]
pub struct EngineState {
    /// Contiguous pre-allocated command arena.
    pub arena: FixedArena<TrackedCommand>,
    /// Deterministic ordered index from [`CommandId`] to [`SlotId`].
    pub by_id: CommandIndex,
}

impl EngineState {
    /// Pre-allocate active state storage at startup.
    #[must_use]
    pub fn with_capacity(active_slots_max: u32) -> Self {
        Self {
            arena: FixedArena::with_capacity_exact(active_slots_max),
            by_id: CommandIndex::with_capacity(active_slots_max),
        }
    }

    /// Release the arena slot and ordered-index entry of a sealed terminal command.
    ///
    /// A command is reclaimed only when its lifecycle is terminal and it holds no pending
    /// authority, so an unconsumed [`ActuationPermit`] is never dropped silently. The arena
    /// bumps the released slot's generation before it can be reused, so every previously
    /// issued [`SlotId`] keeps failing with `StaleHandle` (`[MEM-02]`).
    ///
    /// Returns `true` when the command was reclaimed.
    ///
    /// # Errors
    ///
    /// Propagates `StaleHandle` when the index references a slot the arena no longer holds,
    /// which is internal invariant corruption rather than an operational fault.
    pub(crate) fn reclaim_terminal(&mut self, id: CommandId) -> Result<bool, demo_core::Error> {
        let Some(slot) = self.by_id.get(id) else {
            return Ok(false);
        };
        let tracked = self.arena.get(slot)?;
        if tracked.lifecycle != LifecycleState::Completed || tracked.permit.is_some() {
            return Ok(false);
        }
        let released = self.arena.remove(slot)?;
        assert!(
            released.permit.is_none(),
            "terminal reclamation must not drop pending authority"
        );
        let removed = self.by_id.remove(id);
        assert!(removed == Some(slot), "command index must mirror the arena");
        Ok(true)
    }
}
