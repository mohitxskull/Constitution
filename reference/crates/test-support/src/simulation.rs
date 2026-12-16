//! Seeded deterministic simulation with record and replay support.

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_engine_control::{Engine, EngineConfig, Error, ErrorKind};
use demo_ports::{InboundEvent, OutboundCommand, Outbox};

/// Deterministic `(timestamp, intent)` sequence shared by live and replayed runs.
fn seeded_intents(seed: u64, steps: u32) -> Result<Vec<(MonotonicNanos, Intent)>, Error> {
    let capacity = usize::try_from(steps).map_err(|_| Error::new(ErrorKind::OutboxFull, 0))?;
    let mut inputs = Vec::with_capacity(capacity);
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
        inputs.push((
            now,
            Intent {
                command_id,
                step_mm,
                command_hash: Digest::new([digest_byte; 32]),
            },
        ));
    }
    Ok(inputs)
}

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
    let engine_config = EngineConfig::try_new(64, 1_000_000)?;
    let mut engine = Engine::new(engine_config);
    engine.arm_nominal(MonotonicNanos::new(0))?;
    let mut outbox = Outbox::with_capacity_exact(64);
    let mut journal = Vec::new();
    for (now, intent) in seeded_intents(seed, steps)? {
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
            &[OutboundCommand::DispatchReady {
                command_id: intent.command_id
            }]
        );
        journal.extend_from_slice(outbox.as_slice());
        let _verified = engine
            .claim_dispatch(now, intent.command_id)?
            .consume(now)?;
        outbox.clear();
    }
    Ok(journal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, Clone, Copy)]
    enum Action {
        Step(MonotonicNanos, InboundEvent),
        Claim(MonotonicNanos, CommandId),
    }

    struct Recorded {
        config: EngineConfig,
        armed_at: MonotonicNanos,
        actions: Vec<Action>,
        states: Vec<Vec<u8>>,
    }

    fn record(seed: u64, steps: u32) -> Result<Recorded, Error> {
        let config = EngineConfig::try_new(64, 1_000_000)?;
        let armed_at = MonotonicNanos::new(0);
        let mut engine = Engine::new(config);
        engine.arm_nominal(armed_at)?;
        let mut outbox = Outbox::with_capacity_exact(64);
        let mut actions = Vec::new();
        let mut states = Vec::new();
        for (now, intent) in seeded_intents(seed, steps)? {
            for event in [
                InboundEvent::SubmitActuation(intent),
                InboundEvent::IntentPersisted(intent),
            ] {
                actions.push(Action::Step(now, event));
                engine.step(now, event, &mut outbox)?;
                outbox.clear();
                states.push(engine.state_bytes());
            }
            actions.push(Action::Claim(now, intent.command_id));
            let _verified = engine
                .claim_dispatch(now, intent.command_id)?
                .consume(now)?;
            states.push(engine.state_bytes());
        }
        Ok(Recorded {
            config,
            armed_at,
            actions,
            states,
        })
    }

    fn replay(recorded: &Recorded) -> Result<Vec<Vec<u8>>, Error> {
        let mut engine = Engine::new(recorded.config);
        engine.arm_nominal(recorded.armed_at)?;
        let mut outbox = Outbox::with_capacity_exact(64);
        let mut states = Vec::new();
        for action in &recorded.actions {
            match *action {
                Action::Step(now, event) => engine.step(now, event, &mut outbox)?,
                Action::Claim(now, command_id) => {
                    let _authority = engine.claim_dispatch(now, command_id)?;
                }
            }
            outbox.clear();
            states.push(engine.state_bytes());
        }
        Ok(states)
    }

    #[test]
    /// [INV-DST-01] Identical seeds produce bit-identical commands and states.
    fn dst_256_seeds_are_bit_exact_repeatable() {
        for seed in 1_u64..=256 {
            let run_a = run_seeded_simulation(seed, 8).expect("simulation A must succeed");
            let run_b = run_seeded_simulation(seed, 8).expect("simulation B must succeed");
            assert_eq!(run_a, run_b, "[INV-DST-01] seed {seed:#x} diverged");
        }
    }

    /// The nightly DST minimum, replayed from the record after every action.
    #[test]
    /// [INV-DST-01] Ten thousand seeds replay bit-exactly at every step.
    fn dst_10k_seeds_replay_bit_exact_every_step() {
        for seed in 1_u64..=10_000 {
            let recorded = record(seed, 8).expect("recorded run must succeed");
            let replayed = replay(&recorded).expect("replayed run must succeed");
            assert_eq!(
                replayed, recorded.states,
                "[INV-DST-01] seed {seed:#x} diverged"
            );
        }
    }
}
