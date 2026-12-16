use demo_core::ActuationPermit;

fn main() {
    let _reuse = |permit: ActuationPermit| {
        let _first = permit.consume();
        let _second = permit.consume();
    };
}
