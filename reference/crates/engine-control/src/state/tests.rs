//! Unit tests for active command tracking, ordered-index operations and slot reclamation.

use demo_core::{
    CommandId, Digest, FixedArena, Intent, LifecycleState, Millimeters, evaluate_admission,
};

use super::active::CommandIndex;
use super::{EngineState, TrackedCommand};

fn intent(raw: u64) -> Intent {
    Intent {
        command_id: CommandId::try_new(raw).expect("id"),
        step_mm: Millimeters::try_new(1).expect("step"),
        command_hash: Digest::new([u8::try_from(raw).expect("id fits"); 32]),
    }
}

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
    assert_eq!(index.entry(0).map(|(id, _)| *id), Some(earlier));
    assert!(index.entry(2).is_none());
}

#[test]
fn capacity_slots_reports_configured_bound_not_vec_rounding() {
    let index = CommandIndex::with_capacity(3);
    assert_eq!(index.capacity_slots(), 3);
    assert_eq!(index.len(), 0);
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

#[test]
fn command_index_remove_preserves_order_and_frees_capacity() {
    let mut index = CommandIndex::with_capacity(3);
    let mut arena = FixedArena::with_capacity_exact(3);
    for raw in [2_u64, 1, 3] {
        let id = CommandId::try_new(raw).expect("id");
        index.insert(id, arena.insert(raw).expect("slot"));
    }
    let second = CommandId::try_new(2).expect("id");
    let second_slot = index.get(second).expect("tracked");
    assert_eq!(index.remove(second), Some(second_slot));
    assert_eq!(index.remove(second), None);
    let ordered: Vec<u64> = index.iter().map(|(id, _)| id.as_u64()).collect();
    assert_eq!(ordered, [1, 3]);
    assert_eq!(index.len(), 2);
    arena.remove(second_slot).expect("release slot");
    index.insert(
        CommandId::try_new(4).expect("id"),
        arena.insert(4_u64).expect("slot"),
    );
    assert_eq!(index.len(), 3);
}

#[test]
fn reclaim_terminal_releases_slot_and_ordered_entry() {
    let mut state = EngineState::with_capacity(2);
    let later = intent(2);
    let earlier = intent(1);
    let later_slot = state
        .arena
        .insert(TrackedCommand {
            intent: later,
            permit: None,
            lifecycle: LifecycleState::Completed,
        })
        .expect("slot");
    let earlier_slot = state
        .arena
        .insert(TrackedCommand {
            intent: earlier,
            permit: None,
            lifecycle: LifecycleState::Ambiguous,
        })
        .expect("slot");
    state.by_id.insert(later.command_id, later_slot);
    state.by_id.insert(earlier.command_id, earlier_slot);
    assert!(state.reclaim_terminal(later.command_id).expect("tracked"));
    assert!(state.by_id.get(later.command_id).is_none());
    assert!(state.arena.get(later_slot).is_err());
    assert_eq!(
        state.by_id.entry(0).map(|(id, _)| *id),
        Some(earlier.command_id)
    );
    assert!(!state.reclaim_terminal(earlier.command_id).expect("tracked"));
}

#[test]
fn reclaim_terminal_keeps_pending_authority_tracked() {
    let mut state = EngineState::with_capacity(1);
    let request = intent(1);
    let permit = evaluate_admission(request).expect("admitted");
    let slot = state
        .arena
        .insert(TrackedCommand {
            intent: request,
            permit: Some(permit),
            lifecycle: LifecycleState::Completed,
        })
        .expect("slot");
    state.by_id.insert(request.command_id, slot);
    assert!(!state.reclaim_terminal(request.command_id).expect("tracked"));
    assert_eq!(state.by_id.get(request.command_id), Some(slot));
    assert!(state.arena.get(slot).is_ok());
}

#[test]
fn reclaimed_slot_generation_rejects_stale_handle() {
    let mut state = EngineState::with_capacity(1);
    let first = intent(1);
    let old_handle = state
        .arena
        .insert(TrackedCommand {
            intent: first,
            permit: None,
            lifecycle: LifecycleState::Completed,
        })
        .expect("slot");
    state.by_id.insert(first.command_id, old_handle);
    assert!(state.reclaim_terminal(first.command_id).expect("tracked"));
    let second = intent(2);
    let fresh = state
        .arena
        .insert(TrackedCommand {
            intent: second,
            permit: None,
            lifecycle: LifecycleState::Pending,
        })
        .expect("reused slot");
    assert_ne!(fresh, old_handle);
    assert!(state.arena.get(old_handle).is_err());
    assert!(state.arena.get(fresh).is_ok());
}
