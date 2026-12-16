//! Synchronous in-memory implementation of [`demo_ports`] driver contracts.

use std::collections::BTreeMap;

use demo_core::{CommandId, DispatchPermit, Intent, Millimeters, MonotonicNanos};
use demo_ports::{ActuationBus, Entropy, Error as PortError, IntentStore, PortErrorKind};

use crate::config::AdapterConfig;

/// Bounded deterministic in-memory storage, bus, and seeded PRNG adapter.
#[derive(Debug)]
pub struct MemoryDriver {
    config: AdapterConfig,
    persisted: BTreeMap<CommandId, Intent>,
    transmitted: Vec<(CommandId, Millimeters)>,
    prng_state: u64,
}

impl MemoryDriver {
    /// Construct a pre-sized driver seeded for deterministic operation.
    #[must_use]
    pub fn new(config: AdapterConfig, seed: u64) -> Self {
        Self {
            config,
            persisted: BTreeMap::new(),
            transmitted: Vec::with_capacity(config.records_max()),
            prng_state: seed.max(1),
        }
    }

    /// Borrow transmitted actuation commands for verification.
    #[must_use]
    pub fn transmitted(&self) -> &[(CommandId, Millimeters)] {
        &self.transmitted
    }
}

impl IntentStore for MemoryDriver {
    fn persist_intent(&mut self, intent: Intent) -> Result<(), PortError> {
        if let Some(stored) = self.persisted.get(&intent.command_id) {
            return if *stored == intent {
                Ok(())
            } else {
                Err(PortError::new(PortErrorKind::Permanent, 1))
            };
        }
        if self.persisted.len() >= self.config.records_max() {
            let cap = u32::try_from(self.config.records_max()).unwrap_or(u32::MAX);
            return Err(PortError::new(PortErrorKind::Transient, cap));
        }
        self.persisted.insert(intent.command_id, intent);
        Ok(())
    }
}

impl ActuationBus for MemoryDriver {
    fn transmit(
        &mut self,
        permit: DispatchPermit<'_>,
        now: MonotonicNanos,
    ) -> Result<(), PortError> {
        let intent = permit
            .consume(now)
            .map_err(|_| PortError::new(PortErrorKind::Auth, 4))?;
        let Intent {
            command_id,
            step_mm,
            ..
        } = intent;
        if self.persisted.get(&command_id) != Some(&intent) {
            return Err(PortError::new(PortErrorKind::Auth, 2));
        }
        if self.transmitted.iter().any(|(id, _)| *id == command_id) {
            return Err(PortError::new(PortErrorKind::Permanent, 3));
        }
        if self.transmitted.len() >= self.config.records_max() {
            let cap = u32::try_from(self.config.records_max()).unwrap_or(u32::MAX);
            return Err(PortError::new(PortErrorKind::Transient, cap));
        }
        self.transmitted.push((command_id, step_mm));
        Ok(())
    }
}

impl Entropy for MemoryDriver {
    fn fill_bytes(&mut self, target: &mut [u8]) {
        for byte in target {
            self.prng_state ^= self.prng_state << 13;
            self.prng_state ^= self.prng_state >> 7;
            self.prng_state ^= self.prng_state << 17;
            *byte = u8::try_from(self.prng_state & 0xFF).unwrap_or(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use demo_core::{Digest, evaluate_admission};

    /// [INV-ENG-01] The sink independently rejects absent, conflicting and repeated intents.
    #[test]
    fn transmission_requires_exact_record_and_rejects_replay() {
        let intent = Intent {
            command_id: CommandId::try_new(1).expect("id"),
            step_mm: Millimeters::try_new(2).expect("step"),
            command_hash: Digest::new([1; 32]),
        };
        let mut driver = MemoryDriver::new(AdapterConfig::try_new(1).expect("capacity"), 1);
        let now = MonotonicNanos::new(0);
        let lease = demo_core::WatchdogLease::confirmed(now, 10).expect("lease");
        let approve = |request| {
            lease
                .claim(
                    now,
                    &mut Some(evaluate_admission(request).expect("approved")),
                )
                .expect("claim")
        };
        assert_eq!(
            driver
                .transmit(approve(intent), now)
                .expect_err("missing")
                .kind(),
            PortErrorKind::Auth
        );
        driver.persist_intent(intent).expect("persist");
        driver.persist_intent(intent).expect("idempotent replay");
        let different = Intent {
            command_hash: Digest::new([2; 32]),
            ..intent
        };
        assert_eq!(
            driver
                .persist_intent(different)
                .expect_err("conflict")
                .kind(),
            PortErrorKind::Permanent
        );
        assert_eq!(
            driver
                .transmit(approve(different), now)
                .expect_err("mismatch")
                .kind(),
            PortErrorKind::Auth
        );
        assert_eq!(
            driver
                .transmit(approve(intent), MonotonicNanos::new(10))
                .expect_err("expired at sink")
                .kind(),
            PortErrorKind::Auth
        );
        assert!(driver.transmitted().is_empty());
        driver.transmit(approve(intent), now).expect("authorized");
        assert_eq!(
            driver
                .transmit(approve(intent), now)
                .expect_err("duplicate")
                .kind(),
            PortErrorKind::Permanent
        );
        assert_eq!(driver.transmitted(), &[(intent.command_id, intent.step_mm)]);
    }
}
