use demo_core::{MonotonicNanos, WallNanos};

fn main() {
    let wall = WallNanos::try_new(1, 0).expect("valid wall timestamp");
    assert_eq!(MonotonicNanos::new(1), wall);
}
