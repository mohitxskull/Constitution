//! Synchronous in-memory implementation of [`demo_ports`] driver contracts.

use std::collections::BTreeMap;

use demo_core::{CommandId, Millimeters};
use demo_ports::{
    Error as PortError, PortErrorKind, bus::ActuationBus, entropy::Entropy, store::IntentStore,
};

use crate::config::AdapterConfig;

/// Bounded deterministic in-memory storage, bus, and seeded PRNG adapter.
#[derive(Debug)]
pub struct MemoryDriver {
    config: AdapterConfig,
    persisted: BTreeMap<CommandId, Millimeters>,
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
    fn persist_intent(
        &mut self,
        command_id: CommandId,
        step_mm: Millimeters,
    ) -> Result<(), PortError> {
        if self.persisted.contains_key(&command_id) {
            return Ok(());
        }
        if self.persisted.len() >= self.config.records_max() {
            let cap = u32::try_from(self.config.records_max()).unwrap_or(u32::MAX);
            return Err(PortError::new(PortErrorKind::Transient, cap));
        }
        self.persisted.insert(command_id, step_mm);
        Ok(())
    }
}

impl ActuationBus for MemoryDriver {
    fn transmit(&mut self, command_id: CommandId, step_mm: Millimeters) -> Result<(), PortError> {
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
