//! Pre-allocated contiguous generational slot arena eliminating pointer chasing and ABA bugs.

use alloc::vec::Vec;

use crate::error::{Error, ErrorKind};

/// 64-bit ABA-safe handle addressing an entry inside a [`FixedArena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId {
    index: u32,
    generation: u32,
}

#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// Pre-allocated fixed-capacity generational arena with O(1) lookup and zero hot-path allocs.
#[derive(Debug)]
pub struct FixedArena<T> {
    slots: Vec<Slot<T>>,
    free_indices: Vec<u32>,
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
                generation: 1,
                value: None,
            });
            free_indices.push(index);
        }
        Self {
            slots,
            free_indices,
        }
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
        let slot = self
            .slots
            .get(slot_idx)
            .ok_or(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)))?;
        if slot.generation != id.generation {
            return Err(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)));
        }
        slot.value
            .as_ref()
            .ok_or(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)))
    }

    /// Borrow an occupied slot exclusively without recycling its generation.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::StaleHandle`] for absent or stale slots.
    pub fn get_mut(&mut self, id: SlotId) -> Result<&mut T, Error> {
        let stale = || Error::new(ErrorKind::StaleHandle, u64::from(id.generation));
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
        let slot = self
            .slots
            .get_mut(slot_idx)
            .ok_or(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)))?;
        if slot.generation != id.generation {
            return Err(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)));
        }
        let value = slot
            .value
            .take()
            .ok_or(Error::new(ErrorKind::StaleHandle, u64::from(id.generation)))?;
        slot.generation = slot.generation.wrapping_add(1).max(1);
        self.free_indices.push(id.index);
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
