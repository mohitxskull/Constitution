//! Pre-allocated contiguous generational slot arena eliminating pointer chasing and ABA bugs.

use alloc::vec::Vec;
use core::num::NonZeroU32;

use crate::error::{Error, ErrorKind};

/// 64-bit ABA-safe handle addressing an entry inside a [`FixedArena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId {
    index: u32,
    generation: NonZeroU32,
}

#[derive(Debug)]
struct Slot<T> {
    generation: NonZeroU32,
    value: Option<T>,
}

/// Pre-allocated fixed-capacity generational arena with O(1) lookup and zero hot-path allocs.
///
/// Generations never wrap: an exhausted slot is permanently retired instead of being
/// reused with an aliased handle (`[MEM-02]`).
#[derive(Debug)]
pub struct FixedArena<T> {
    slots: Vec<Slot<T>>,
    free_indices: Vec<u32>,
    retired_count: u32,
}

impl<T> FixedArena<T> {
    /// Pre-allocate all slots once during startup initialization.
    #[must_use]
    pub fn with_capacity_exact(capacity: u32) -> Self {
        let cap = usize::try_from(capacity).unwrap_or(usize::MAX);
        let mut slots = Vec::with_capacity(cap);
        let mut free_indices = Vec::with_capacity(cap);
        for index in (0..capacity).rev() {
            slots.push(Slot {
                generation: NonZeroU32::MIN,
                value: None,
            });
            free_indices.push(index);
        }
        Self {
            slots,
            free_indices,
            retired_count: 0,
        }
    }

    /// Number of pre-allocated slots in this arena, fixed at construction time.
    #[must_use]
    pub fn capacity_slots(&self) -> u32 {
        u32::try_from(self.slots.len()).unwrap_or(u32::MAX)
    }

    /// Number of slots permanently retired after exhausting their generation space.
    #[must_use]
    pub const fn retired_count(&self) -> u32 {
        self.retired_count
    }

    /// Insert a value into a pre-allocated slot without heap allocation.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::CapacityExceeded`] when all pre-allocated slots are occupied.
    ///
    /// # Panics
    ///
    /// Panics if the internal free-list invariant is corrupted.
    pub fn insert(&mut self, value: T) -> Result<SlotId, Error> {
        let capacity = u64::try_from(self.slots.len()).unwrap_or(u64::MAX);
        let index = self
            .free_indices
            .pop()
            .ok_or(Error::new(ErrorKind::CapacityExceeded, capacity))?;
        let slot_idx = usize::try_from(index).unwrap_or(usize::MAX);
        let slot = self
            .slots
            .get_mut(slot_idx)
            .ok_or(Error::new(ErrorKind::CapacityExceeded, capacity))?;
        assert!(slot.value.is_none(), "free list referenced occupied slot");
        slot.value = Some(value);
        Ok(SlotId {
            index,
            generation: slot.generation,
        })
    }

    /// Borrow an occupied slot if `id`'s generation matches.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::StaleHandle`] if the slot was released or out of range.
    pub fn get(&self, id: SlotId) -> Result<&T, Error> {
        let slot_idx = usize::try_from(id.index).unwrap_or(usize::MAX);
        let slot = self.slots.get(slot_idx).ok_or(Error::new(
            ErrorKind::StaleHandle,
            u64::from(id.generation.get()),
        ))?;
        if slot.generation != id.generation {
            return Err(Error::new(
                ErrorKind::StaleHandle,
                u64::from(id.generation.get()),
            ));
        }
        slot.value.as_ref().ok_or(Error::new(
            ErrorKind::StaleHandle,
            u64::from(id.generation.get()),
        ))
    }

    /// Borrow an occupied slot exclusively without recycling its generation.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::StaleHandle`] for absent or stale slots.
    pub fn get_mut(&mut self, id: SlotId) -> Result<&mut T, Error> {
        let stale = || Error::new(ErrorKind::StaleHandle, u64::from(id.generation.get()));
        let index = usize::try_from(id.index).map_err(|_| stale())?;
        self.slots
            .get_mut(index)
            .filter(|slot| slot.generation == id.generation)
            .and_then(|slot| slot.value.as_mut())
            .ok_or_else(stale)
    }

    /// Release an occupied slot and bump its generation to invalidate existing handles.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::StaleHandle`] if `id` does not match an occupied slot.
    pub fn remove(&mut self, id: SlotId) -> Result<T, Error> {
        let slot_idx = usize::try_from(id.index).unwrap_or(usize::MAX);
        let slot = self.slots.get_mut(slot_idx).ok_or(Error::new(
            ErrorKind::StaleHandle,
            u64::from(id.generation.get()),
        ))?;
        if slot.generation != id.generation {
            return Err(Error::new(
                ErrorKind::StaleHandle,
                u64::from(id.generation.get()),
            ));
        }
        let value = slot.value.take().ok_or(Error::new(
            ErrorKind::StaleHandle,
            u64::from(id.generation.get()),
        ))?;
        let Some(next) = slot.generation.checked_add(1) else {
            self.retired_count = self.retired_count.saturating_add(1);
            return Ok(value);
        };
        slot.generation = next;
        self.free_indices.push(id.index);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capacity_reports_preallocated_slots() {
        let arena = FixedArena::<u8>::with_capacity_exact(3);
        assert_eq!(arena.capacity_slots(), 3);
    }

    #[test]
    fn stale_handle_never_reaches_reused_slot() {
        let mut arena = FixedArena::with_capacity_exact(1);
        let first = arena.insert(10_u8).expect("capacity");
        *arena.get_mut(first).expect("live handle") = 11;
        assert_eq!(arena.get(first).copied().map_err(|err| err.kind()), Ok(11));
        assert_eq!(arena.remove(first), Ok(11));
        let reused = arena.insert(20_u8).expect("released slot");
        assert_eq!(
            arena.get_mut(first).copied().map_err(|err| err.kind()),
            Err(ErrorKind::StaleHandle)
        );
        assert_eq!(
            arena.get_mut(reused).copied().map_err(|err| err.kind()),
            Ok(20)
        );
        assert_eq!(arena.remove(reused), Ok(20));
    }

    #[test]
    fn exhausted_generation_retires_slot_without_reuse() {
        let mut arena = FixedArena::with_capacity_exact(1);
        let live = arena.insert(7_u8).expect("capacity");
        let index = usize::try_from(live.index).expect("index fits");
        arena.slots.get_mut(index).expect("slot exists").generation = NonZeroU32::MAX;
        let last = SlotId {
            index: live.index,
            generation: NonZeroU32::MAX,
        };
        assert_eq!(arena.retired_count(), 0);
        assert_eq!(arena.remove(last), Ok(7));
        assert_eq!(arena.retired_count(), 1);
        assert_eq!(
            arena.insert(8_u8).map_err(|err| err.kind()),
            Err(ErrorKind::CapacityExceeded)
        );
    }
}
