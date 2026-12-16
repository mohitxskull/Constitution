//! Bounded action codec. Every tag consumes its exact payload.

use demo_core::{CommandId, Digest, Intent, Millimeters, MonotonicNanos};
use demo_ports::{Error, InboundEvent};

use crate::error::INVALID;

/// One state-mutating engine input recorded in order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlightAction {
    /// Feed one inbound event at a monotonic time.
    Step {
        /// Monotonic timestamp.
        now: MonotonicNanos,
        /// Sequenced inbound event.
        event: InboundEvent,
    },
    /// Claim the dispatch permit for a command at a monotonic time.
    Claim {
        /// Monotonic timestamp.
        now: MonotonicNanos,
        /// Command whose stored permit moves out.
        command_id: CommandId,
    },
}

const ACTION_BYTES_MAX: usize = 53;
const INTENT_BYTES: usize = 44;

fn field<const N: usize>(bytes: &[u8], offset: usize) -> Result<[u8; N], Error> {
    let end = offset.checked_add(N).ok_or(INVALID)?;
    <[u8; N]>::try_from(bytes.get(offset..end).ok_or(INVALID)?).map_err(|_| INVALID)
}

fn encode_intent(intent: Intent) -> Vec<u8> {
    let mut out = Vec::with_capacity(INTENT_BYTES);
    out.extend_from_slice(&intent.command_id.as_u64().to_be_bytes());
    out.extend_from_slice(&intent.step_mm.as_u32().to_be_bytes());
    out.extend_from_slice(intent.command_hash.as_bytes());
    out
}

fn decode_intent(bytes: &[u8]) -> Result<Intent, Error> {
    if bytes.len() != INTENT_BYTES {
        return Err(INVALID);
    }
    Ok(Intent {
        command_id: CommandId::try_new(u64::from_be_bytes(field(bytes, 0)?))
            .map_err(|_| INVALID)?,
        step_mm: Millimeters::try_new(u32::from_be_bytes(field(bytes, 8)?)).map_err(|_| INVALID)?,
        command_hash: Digest::new(field(bytes, 12)?),
    })
}

pub(super) fn encode_action(action: FlightAction) -> Vec<u8> {
    let (now, tag, body): (MonotonicNanos, u8, Vec<u8>) = match action {
        FlightAction::Step { now, event } => match event {
            InboundEvent::SubmitActuation(intent) => (now, 0, encode_intent(intent)),
            InboundEvent::IntentPersisted(intent) => (now, 1, encode_intent(intent)),
            InboundEvent::BusConfirmed { command_id } => {
                (now, 2, command_id.as_u64().to_be_bytes().to_vec())
            }
            InboundEvent::BusTimedOut { command_id } => {
                (now, 3, command_id.as_u64().to_be_bytes().to_vec())
            }
            InboundEvent::Tick => (now, 4, Vec::new()),
        },
        FlightAction::Claim { now, command_id } => {
            (now, 5, command_id.as_u64().to_be_bytes().to_vec())
        }
    };
    let mut out = Vec::with_capacity(ACTION_BYTES_MAX);
    out.extend_from_slice(&now.as_u64().to_be_bytes());
    out.push(tag);
    out.extend_from_slice(&body);
    out
}

pub(super) fn decode_action(bytes: &[u8]) -> Result<FlightAction, Error> {
    if bytes.len() > ACTION_BYTES_MAX {
        return Err(INVALID);
    }
    let now = MonotonicNanos::new(u64::from_be_bytes(field(bytes, 0)?));
    let tag = *bytes.get(8).ok_or(INVALID)?;
    let body = bytes.get(9..).ok_or(INVALID)?;
    let action = match tag {
        0 | 1 => {
            let intent = decode_intent(body)?;
            let event = if tag == 0 {
                InboundEvent::SubmitActuation(intent)
            } else {
                InboundEvent::IntentPersisted(intent)
            };
            FlightAction::Step { now, event }
        }
        2 | 3 => {
            if body.len() != 8 {
                return Err(INVALID);
            }
            let command_id =
                CommandId::try_new(u64::from_be_bytes(field(body, 0)?)).map_err(|_| INVALID)?;
            let event = if tag == 2 {
                InboundEvent::BusConfirmed { command_id }
            } else {
                InboundEvent::BusTimedOut { command_id }
            };
            FlightAction::Step { now, event }
        }
        4 => {
            if !body.is_empty() {
                return Err(INVALID);
            }
            FlightAction::Step {
                now,
                event: InboundEvent::Tick,
            }
        }
        5 => {
            if body.len() != 8 {
                return Err(INVALID);
            }
            FlightAction::Claim {
                now,
                command_id: CommandId::try_new(u64::from_be_bytes(field(body, 0)?))
                    .map_err(|_| INVALID)?,
            }
        }
        _ => return Err(INVALID),
    };
    Ok(action)
}
