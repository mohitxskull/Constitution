//! Concrete synchronous Sans-IO actuation control engine (`L2b`).
//!
//! # Invariants
//!
//! - `[INV-ENG-01]`: Persist-before-effect — [`demo_ports::OutboundCommand::DispatchReady`] is
//!   emitted only after [`demo_ports::InboundEvent::IntentPersisted`] confirms durable storage.
//! - `[INV-ENG-02]`: Watchdog renewals emit only when [`OperatingMode`] is not halted.
//!
//! - `[INV-ENG-03]`: Capacity errors preserve the prior outbox and command lifecycle.
//!   Observed time and safety revocations never roll back.
//! - `[INV-ENG-04]`: [`Engine::claim_dispatch`] releases one permit per matching durable
//!   intent only during a live lease and before any halt.
//! - `[INV-ENG-05]`: [`Engine::arm_nominal`] retains a [`StartupReport`] only after every
//!   engine-internal POST check passes; a rejected arm preserves the previous report.
//! - `[INV-ENG-06]`: A command is reclaimed from the arena and ordered index only after its
//!   lifecycle seals in a terminal state with no pending authority, so `active_slots_max`
//!   bounds concurrent commands rather than lifetime throughput and stale handles fail closed.
//! - `[HAZ-ENG-01]`: duplicate bus ACK releases a second permit; control `[INV-ENG-04]`.
//!
//! # Threat Model
//!
//! Duplicate commands, out-of-order bus ACKs, and stale ticks are handled deterministically using
//! a fixed-capacity ordered index plus [`demo_core::FixedArena`].
//!
//! # Resource Budget
//!
//! Both the arena and the ordered index reserve `active_slots_max` entries at startup; hot-path
//! insertion and reclamation perform zero heap allocations and generations never wrap.
//!
//! # Design Decisions
//!
//! - [`Engine`] is a concrete non-generic Sans-IO struct taking `MonotonicNanos` by value and
//!   emitting intents into a pre-allocated [`demo_ports::Outbox`]. Rejected alternative: embedding
//!   storage/bus traits inside [`Engine`], which blocks zero-mock deterministic simulation.
//! - [AUTH-05] Startup self-test is split by layer. [`Engine::arm_nominal`] runs the Sans-IO
//!   half (mode, monotonic clock, non-zero bounds, arena/index capacity equality, lease deadline)
//!   and retains a redacted [`StartupReport`]. The `L3` composition root must first verify
//!   storage durability pragmas, schema checksums, the latest audit-checkpoint signature, disk
//!   headroom, and crypto known-answer tests; this reference demonstrates only the
//!   engine-internal half, so a successful arm here is necessary but not sufficient.
//! - Terminal commands are reclaimed from the bounded active set, and the durable store owns
//!   [`demo_core::CommandId`] idempotency across the command's whole life, so forgetting a
//!   sealed command cannot authorize a second effect. Rejected alternative: retaining
//!   terminal records, which turns `active_slots_max` into a lifetime throughput cap.

pub(crate) mod config;
pub(crate) mod error;
pub(crate) mod interlock;
pub(crate) mod reconcile;
pub(crate) mod startup;
pub(crate) mod state;
pub(crate) mod step;

#[doc(inline)]
pub use config::EngineConfig;
#[doc(inline)]
pub use error::{Error, ErrorKind};
#[doc(inline)]
pub use interlock::OperatingMode;
#[doc(inline)]
pub use reconcile::{is_ambiguous, queue_ambiguous_queries};
#[doc(inline)]
pub use startup::StartupReport;
#[doc(inline)]
pub use state::{EngineState, TrackedCommand};
#[doc(inline)]
pub use step::Engine;
