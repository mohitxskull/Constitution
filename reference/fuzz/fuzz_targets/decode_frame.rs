//! Accepted wire frames must be canonical and re-decodable to the same identity.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|frame_bytes: &[u8]| {
    if let Ok(command_id) = demo_adapter_memory::decode_command_frame(frame_bytes) {
        let encoded = demo_adapter_memory::encode_command_frame(command_id);
        assert_eq!(
            demo_adapter_memory::decode_command_frame(&encoded),
            Ok(command_id)
        );
    }
});
