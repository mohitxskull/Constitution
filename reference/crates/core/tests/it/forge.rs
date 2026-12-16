use demo_core::{ActuationPermit, Digest};

fn main() {
    let _forged = ActuationPermit {
        command_hash: Digest::new([0; 32]),
    };
}
