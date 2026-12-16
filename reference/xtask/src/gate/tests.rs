//! Live-needle self-tests proving every `arch-gate` detector fires on synthetic violations (`[LINT-03]`).

use std::path::Path;

use super::*;

#[test]
fn live_needle_rejects_deprecated_attribute() {
    let err = check_rust_source(
        Path::new("crates/demo-core/src/sample.rs"),
        "#[deprecated]\npub fn old() {}\n",
    )
    .expect_err("detector must catch #[deprecated]");
    assert!(err.contains("[EXT-02]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_silent_let_underscore_discard() {
    let err = check_rust_source(
        Path::new("crates/demo-core/src/sample.rs"),
        "fn f() { let _ = fallible(); }\n",
    )
    .expect_err("detector must catch silent Result discard");
    assert!(err.contains("[ERR-03]"), "unexpected error: {err}");
}

#[test]
fn live_needle_rejects_relaxed_atomic_ordering() {
    let err = check_rust_source(
        Path::new("crates/demo-engine-control/src/sample.rs"),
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
