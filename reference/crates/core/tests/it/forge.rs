use demo_core::{ActuationPermit, Intent};

fn main() {
    let _forge = |intent: Intent| ActuationPermit { intent };
}
