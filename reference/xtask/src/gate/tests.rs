//! Live-needle self-tests proving every `arch-gate` detector fires on synthetic violations (`[LINT-03]`).

use std::path::Path;

use super::*;

#[test]
fn live_needle_rejects_deprecated_attribute() {
    let err = check_rust_source(
        Path::new("crates/core/src/sample.rs"),
        "#[deprecated]\npub fn old() {}\n",
    )
    .expect_err("detector must catch #[deprecated]");
    assert!(err.contains("[EXT-02]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_non_exhaustive_on_internal_enum() {
    let err = check_rust_source(
        Path::new("crates/core/src/sample.rs"),
        "#[non_exhaustive]\npub enum State { A }\n",
    )
    .expect_err("detector must catch #[non_exhaustive]");
    assert!(err.contains("[SAFE-09]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_duplicate_public_path() {
    let err = check_rust_source(
        Path::new("crates/core/src/lib.rs"),
        "pub mod arena;\npub use arena::SlotId;\n",
    )
    .expect_err("detector must catch duplicate pub mod + pub use");
    assert!(err.contains("[MOD-06]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_hashmap_in_engine() {
    let err = check_rust_source(
        Path::new("crates/engine-control/src/sample.rs"),
        "use std::collections::HashMap;\n",
    )
    .expect_err("detector must catch HashMap in engine");
    assert!(err.contains("[SAFE-04]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_env_var_outside_bins() {
    let err = check_rust_source(
        Path::new("crates/adapter-memory/src/sample.rs"),
        "fn f() { let _x = std::env::var(\"FOO\"); }\n",
    )
    .expect_err("detector must catch std::env::var outside bins");
    assert!(err.contains("[MOD-07]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_silent_let_underscore_discard() {
    let err = check_rust_source(
        Path::new("crates/core/src/sample.rs"),
        "fn f() { let _ = fallible(); }\n",
    )
    .expect_err("detector must catch silent Result discard");
    assert!(err.contains("[ERR-03]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_relaxed_atomic_ordering() {
    let err = check_rust_source(
        Path::new("crates/engine-control/src/sample.rs"),
        "fn f(a: &AtomicBool) -> bool { a.load(Ordering::Relaxed) }\n",
    )
    .expect_err("detector must catch Ordering::Relaxed");
    assert!(err.contains("[MEM-07]"), "unexpected error: {err}");
}

#[test]
fn live_needle_sloc_excludes_comments_and_blanks() {
    let source = "//! Spec header\n/// Item doc\n\npub const X: u32 = 1;\n";
    assert_eq!(count_executable_sloc(source), 1);
}
