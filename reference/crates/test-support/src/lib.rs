//! Dev-only deterministic simulator (DST) and port contract harness.
//!
//! # Invariants
//!
//! - `[INV-DST-01]`: Identical seeds produce bit-identical outbound command sequences across runs.
//!
//! # Design Decisions
//!
//! - Uses a deterministic xorshift64 generator seeded explicitly by callers so any failure prints
//!   a single reproducible seed without ambient OS entropy.

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig, Error, ErrorKind};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

/// Run a single-threaded seeded deterministic simulation and return all emitted outbound commands.
///
/// # Errors
///
/// Returns an [`Error`] if configuration or engine steps reject the simulated sequence.
///
/// # Panics
///
/// Panics if `[INV-ENG-01]` persist-before-effect ordering is violated during simulation.
pub fn run_seeded_simulation(seed: u64, steps: u32) -> Result<Vec<OutboundCommand>, Error> {
    let config = EngineConfig::try_new(64, 1_000_000)?;
    let mut engine = Engine::new(config);
    engine.arm_nominal(MonotonicNanos::new(0))?;
    let mut outbox = Outbox::with_capacity_exact(64);
    let capacity = usize::try_from(steps).map_err(|_| Error::new(ErrorKind::OutboxFull, 0))?;
    let mut journal = Vec::with_capacity(capacity);
    let mut rng = seed.max(1);

    for step_index in 1..=steps {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let now = MonotonicNanos::new(u64::from(step_index).saturating_mul(1_000));
        let command_id = CommandId::try_new(u64::from(step_index))?;
        let step_millimeters = u32::try_from(rng % 200)
            .map_err(|_| Error::new(ErrorKind::OutboxFull, 0))?
            .max(1);
        let step_mm = Millimeters::try_new(step_millimeters)?;
        let digest_byte =
            u8::try_from(rng & 0xFF).map_err(|_| Error::new(ErrorKind::OutboxFull, 0))?;
        let intent = Intent {
            command_id,
            step_mm,
            command_hash: Digest::new([digest_byte; 32]),
        };
        engine.step(now, InboundEvent::SubmitActuation(intent), &mut outbox)?;
        assert!(
            outbox
                .as_slice()
                .contains(&OutboundCommand::PersistIntent(intent)),
            "[INV-ENG-01] persist intent must precede transmission"
        );
        journal.extend_from_slice(outbox.as_slice());
        outbox.clear();

        engine.step(now, InboundEvent::IntentPersisted(intent), &mut outbox)?;
        assert_eq!(
            outbox.as_slice(),
            &[OutboundCommand::DispatchReady { command_id }]
        );
        assert_eq!(
            engine.claim_dispatch(now, command_id)?.consume(now)?,
            intent
        );
        journal.extend_from_slice(outbox.as_slice());
        outbox.clear();
    }
    Ok(journal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dst_256_seeds_are_bit_exact_repeatable() {
        for seed in 1_u64..=256 {
            let run_a = run_seeded_simulation(seed, 8).expect("simulation A must succeed");
            let run_b = run_seeded_simulation(seed, 8).expect("simulation B must succeed");
            assert_eq!(run_a, run_b, "[INV-DST-01] seed {seed:#x} diverged");
        }
    }
}
