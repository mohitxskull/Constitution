//! Explicit big-endian framed binary wire codec (`version || u32_be_len || payload`).
//!
//! # Wire Frame Layout (v1)
//!
//! - Bytes `0..2`: `u16` big-endian protocol version (`PROTOCOL_VERSION == 1`).
//! - Bytes `2..6`: `u32` big-endian payload byte length (`8` bytes for a command ID).
//! - Bytes `6..14`: `u64` big-endian non-zero [`demo_core::CommandId`].

use demo_core::CommandId;

use crate::error::{Error, ErrorKind};

/// Active protocol version; mismatched frames fail closed.
pub const PROTOCOL_VERSION: u16 = 1;
/// Hard upper bound on accepted wire frame size in bytes.
pub const FRAME_BYTES_MAX: usize = 64;
/// Exact payload length for a v1 command frame.
pub const COMMAND_FRAME_BYTES: usize = 14;

const _: () = {
    assert!(COMMAND_FRAME_BYTES <= FRAME_BYTES_MAX);
};

/// Encode a [`CommandId`] into a deterministic 14-byte big-endian wire frame.
#[must_use]
pub fn encode_command_frame(command_id: CommandId) -> [u8; COMMAND_FRAME_BYTES] {
    let mut out = [0_u8; COMMAND_FRAME_BYTES];
    let version = PROTOCOL_VERSION.to_be_bytes();
    let payload_len = 8_u32.to_be_bytes();
    let id_bytes = command_id.as_u64().to_be_bytes();
    out[0..2].copy_from_slice(&version);
    out[2..6].copy_from_slice(&payload_len);
    out[6..14].copy_from_slice(&id_bytes);
    out
}

/// Decode and validate a big-endian v1 command frame, rejecting truncated or trailing bytes.
///
/// # Errors
///
/// Returns [`ErrorKind::MalformedFrame`] on bad size/version/length or
/// [`ErrorKind::InvalidPayload`] if the decoded command ID is zero.
pub fn decode_command_frame(bytes: &[u8]) -> Result<CommandId, Error> {
    if bytes.len() > FRAME_BYTES_MAX || bytes.len() != COMMAND_FRAME_BYTES {
        let len = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        return Err(Error::new(ErrorKind::MalformedFrame, len));
    }
    let version_bytes: [u8; 2] = read_fixed_array(bytes, 0..2, 0)?;
    let version = u16::from_be_bytes(version_bytes);
    if version != PROTOCOL_VERSION {
        return Err(Error::new(ErrorKind::MalformedFrame, u32::from(version)));
    }
    let len_bytes: [u8; 4] = read_fixed_array(bytes, 2..6, 2)?;
    let declared_len = u32::from_be_bytes(len_bytes);
    if declared_len != 8 {
        return Err(Error::new(ErrorKind::MalformedFrame, declared_len));
    }
    let id_bytes: [u8; 8] = read_fixed_array(bytes, 6..14, 6)?;
    let raw_id = u64::from_be_bytes(id_bytes);
    CommandId::try_new(raw_id).map_err(|_| Error::new(ErrorKind::InvalidPayload, 0))
}

fn read_fixed_array<const N: usize>(
    bytes: &[u8],
    range: core::ops::Range<usize>,
    offset: u32,
) -> Result<[u8; N], Error> {
    let slice = bytes
        .get(range)
        .ok_or(Error::new(ErrorKind::MalformedFrame, offset))?;
    <[u8; N]>::try_from(slice).map_err(|_| Error::new(ErrorKind::MalformedFrame, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_fixture_command_v1_round_trips() {
        let fixture: &[u8] = include_bytes!("../../../fixtures/command_v1.bin");
        let id = decode_command_frame(fixture).expect("golden fixture must decode");
        assert_eq!(id.as_u64(), 42);
        assert_eq!(encode_command_frame(id).as_slice(), fixture);
    }

    #[test]
    fn truncated_frame_is_rejected() {
        let err = decode_command_frame(&[0, 1, 0, 0]).expect_err("truncated frame must fail");
        assert_eq!(err.kind(), ErrorKind::MalformedFrame);
    }
}
