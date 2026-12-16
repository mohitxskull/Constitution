// Compile the real policy as a sibling. An external client alone cannot distinguish
// private visibility from pub(crate), which also grants unrelated modules authority.
mod error {
    pub use demo_core::{Error, ErrorKind};
}
mod id {
    pub use demo_core::Digest;
}
mod unit {
    pub use demo_core::Millimeters;
}
#[path = "../../src/policy.rs"]
mod policy;

fn main() {
    let _forged = policy::ActuationPermit::mint_internal(id::Digest::new([0; 32]));
}
