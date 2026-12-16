//! Engine active state backed by a fixed-capacity ordered index and [`demo_core::FixedArena`].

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
/// iteration never allocate on the hot path (`[SAFE-04]`, `[MEM-01]`).
#[derive(Debug)]
pub struct CommandIndex {
    entries: Vec<(CommandId, SlotId)>,
}

impl CommandIndex {
    /// Reserve the exact active-command capacity once at startup.
    #[must_use]
    pub fn with_capacity(active_slots_max: u32) -> Self {
        let capacity = usize::try_from(active_slots_max).unwrap_or(usize::MAX);
        Self {
            entries: Vec::with_capacity(capacity),
        }
    }

    /// Number of tracked commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Number of pre-reserved index entries, equal to the arena slot capacity.
    #[must_use]
    pub fn capacity_slots(&self) -> u32 {
        u32::try_from(self.entries.capacity()).unwrap_or(u32::MAX)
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
    /// Panics if the index capacity differs from the arena capacity, which is an internal
    /// invariant corruption (`[SAFE-05]`); growing the `Vec` here would allocate on the hot path.
    pub fn insert(&mut self, id: CommandId, slot: SlotId) {
        match self.entries.binary_search_by_key(&id, |(key, _)| *key) {
            Ok(position) => {
                if let Some(entry) = self.entries.get_mut(position) {
                    entry.1 = slot;
                }
            }
            Err(position) => {
                assert!(
                    self.entries.len() < self.entries.capacity(),
                    "command index capacity must match arena capacity"
                );
                self.entries.insert(position, (id, slot));
            }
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
}

#[cfg(test)]
mod tests {
    use super::{CommandId, CommandIndex};
    use demo_core::FixedArena;

    #[test]
    fn command_index_preserves_order() {
        let mut index = CommandIndex::with_capacity(2);
        assert_eq!(index.iter().count(), 0);
        assert_eq!(index.capacity_slots(), 2);
        let mut arena = FixedArena::with_capacity_exact(2);
        assert_eq!(arena.capacity_slots(), 2);
        let later = CommandId::try_new(2).expect("id");
        let earlier = CommandId::try_new(1).expect("id");
        let later_slot = arena.insert(1_u8).expect("slot");
        let earlier_slot = arena.insert(2_u8).expect("slot");
        index.insert(later, later_slot);
        index.insert(earlier, earlier_slot);
        let ordered: Vec<_> = index.iter().map(|(id, _)| id.as_u64()).collect();
        assert_eq!(ordered, [1, 2]);
        assert_eq!(index.get(later), Some(later_slot));
    }

    #[test]
    #[should_panic(expected = "command index capacity must match arena capacity")]
    fn command_index_never_grows_past_reserved_capacity() {
        let mut index = CommandIndex::with_capacity(1);
        let mut arena = FixedArena::with_capacity_exact(2);
        index.insert(
            CommandId::try_new(1).expect("id"),
            arena.insert(1_u8).expect("slot"),
        );
        index.insert(
            CommandId::try_new(2).expect("id"),
            arena.insert(2_u8).expect("slot"),
        );
    }
}
