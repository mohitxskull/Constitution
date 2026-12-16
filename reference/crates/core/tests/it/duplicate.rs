use demo_core::ActuationPermit;

fn requires_clone<T: Clone>() {}

fn main() {
    requires_clone::<ActuationPermit>();
}
