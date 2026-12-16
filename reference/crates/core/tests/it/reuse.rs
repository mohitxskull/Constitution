use demo_core::{Digest, Millimeters, evaluate_admission};

fn main() {
    let permit =
        evaluate_admission(Millimeters::default(), Digest::new([0; 32])).expect("approved");
    let _first = permit.consume();
    let _second = permit.consume();
}
