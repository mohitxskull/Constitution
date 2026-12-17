//! Engine active state backed by a fixed-capacity ordered index and [`demo_core::FixedArena`].

pub(crate) mod active;

#[cfg(test)]
mod tests;

pub use active::{EngineState, TrackedCommand};
