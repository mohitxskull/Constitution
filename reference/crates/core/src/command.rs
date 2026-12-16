//! Command lifecycle state machine.
//!
//! # Single-Writer Table
//!
//! | State | Sole Writer | Authority Source |
//! | :--- | :--- | :--- |
//! | [`LifecycleState::Pending`] | Admission kernel | Local validated request |
//! | [`LifecycleState::Ready`] | Control engine | Durable intent commit |
//! | [`LifecycleState::Dispatched`] | Control engine | One-time permit handoff |
//! | [`LifecycleState::Ambiguous`] | Control engine | Timeout / undecodable ACK |
//! | [`LifecycleState::Completed`] | Reconciler | Authoritative external fact |
//!
//! # Transition Matrix (`[INV-CORE-04]`)
//!
//! | From | Event | Guard | Emitted Effect | To |
//! | :--- | :--- | :--- | :--- | :--- |
//! | [`LifecycleState::Pending`] | [`LifecycleEvent::PersistCommitted`] | matching receipt | [`Effect::OfferDispatch`] | [`LifecycleState::Ready`] |
//! | [`LifecycleState::Ready`] | [`LifecycleEvent::DispatchClaimed`] | live lease and permit | none | [`LifecycleState::Dispatched`] |
//! | [`LifecycleState::Dispatched`] | [`LifecycleEvent::TransportTimeout`] | none | [`Effect::QueryAuthoritativeState`] | [`LifecycleState::Ambiguous`] |
//! | [`LifecycleState::Dispatched`] | [`LifecycleEvent::Confirmed`] | matching id | none | [`LifecycleState::Completed`] |
//! | [`LifecycleState::Ambiguous`] | [`LifecycleEvent::Confirmed`] | authoritative fact | none | [`LifecycleState::Completed`] |

use crate::error::{Error, ErrorKind};
use crate::id::CommandId;
use crate::time::MonotonicNanos;

/// Closed lifecycle state for a critical actuation command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleState {
    /// Intent received and awaiting durable persistence.
    Pending,
    /// Durable intent committed, awaiting an authorized handoff.
    Ready,
    /// Permit handed off. The external outcome remains unknown.
    Dispatched,
    /// External outcome uncertain; awaiting authoritative reconciliation.
    Ambiguous,
    /// Terminal sealed state; zero further effects permitted.
    Completed,
}

/// Closed lifecycle event driving [`transition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleEvent {
    /// Durable intent write succeeded.
    PersistCommitted {
        /// Command identifier being dispatched.
        command_id: CommandId,
    },
    /// The single writer is releasing authority to the adapter.
    DispatchClaimed,
    /// Transport timed out or returned an undecodable ACK.
    TransportTimeout {
        /// Command identifier entering ambiguous state.
        command_id: CommandId,
    },
    /// Authoritative external confirmation received.
    Confirmed,
}

/// Pure side-effect description emitted by [`transition`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Notify the caller that it can request a permit.
    OfferDispatch {
        /// Command identifier to transmit.
        command_id: CommandId,
    },
    /// Query external authority to reconcile an ambiguous command.
    QueryAuthoritativeState {
        /// Command identifier requiring reconciliation.
        command_id: CommandId,
    },
}

/// Pure deterministic state transition (`[INV-CORE-04]`) with exhaustive closed-enum matching.
///
/// # Errors
///
/// Returns [`ErrorKind::IllegalTransition`] if `event` is invalid for `state`.
pub const fn transition(
    state: LifecycleState,
    event: LifecycleEvent,
    _now_mono_ns: MonotonicNanos,
) -> Result<(LifecycleState, Option<Effect>), Error> {
    match (state, event) {
        (LifecycleState::Pending, LifecycleEvent::PersistCommitted { command_id }) => Ok((
            LifecycleState::Ready,
            Some(Effect::OfferDispatch { command_id }),
        )),
        (LifecycleState::Ready, LifecycleEvent::DispatchClaimed) => {
            Ok((LifecycleState::Dispatched, None))
        }
        (LifecycleState::Dispatched, LifecycleEvent::TransportTimeout { command_id }) => Ok((
            LifecycleState::Ambiguous,
            Some(Effect::QueryAuthoritativeState { command_id }),
        )),
        (LifecycleState::Dispatched | LifecycleState::Ambiguous, LifecycleEvent::Confirmed) => {
            Ok((LifecycleState::Completed, None))
        }
        (
            LifecycleState::Pending,
            LifecycleEvent::DispatchClaimed
            | LifecycleEvent::TransportTimeout { .. }
            | LifecycleEvent::Confirmed,
        )
        | (
            LifecycleState::Ready,
            LifecycleEvent::PersistCommitted { .. }
            | LifecycleEvent::TransportTimeout { .. }
            | LifecycleEvent::Confirmed,
        )
        | (
            LifecycleState::Dispatched | LifecycleState::Ambiguous,
            LifecycleEvent::PersistCommitted { .. } | LifecycleEvent::DispatchClaimed,
        )
        | (LifecycleState::Ambiguous, LifecycleEvent::TransportTimeout { .. })
        | (
            LifecycleState::Completed,
            LifecycleEvent::PersistCommitted { .. }
            | LifecycleEvent::DispatchClaimed
            | LifecycleEvent::TransportTimeout { .. }
            | LifecycleEvent::Confirmed,
        ) => Err(Error::new(ErrorKind::IllegalTransition, 1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completed_state_rejects_further_events() {
        let id = CommandId::try_new(7).expect("7 is non-zero");
        let err = transition(
            LifecycleState::Completed,
            LifecycleEvent::TransportTimeout { command_id: id },
            MonotonicNanos::new(10),
        )
        .expect_err("terminal state must reject all events");
        assert_eq!(err.kind(), ErrorKind::IllegalTransition);
    }
}
