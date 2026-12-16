//! Compiler and behavior evidence for the policy boundary.

use demo_core::{Digest, ErrorKind, Millimeters, SINGLE_STEP_MM_MAX, evaluate_admission};

/// [INV-CORE-02] Only the policy may create a permit. Pin each failure separately.
#[test]
fn permit_unauthorized_usage_rejected() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/it/forge.rs");
    cases.compile_fail("tests/it/mint.rs");
    cases.compile_fail("tests/it/duplicate.rs");
    cases.compile_fail("tests/it/default.rs");
    cases.compile_fail("tests/it/reuse.rs");
}

/// [INV-CORE-02] Admission preserves the exact digest through single consumption.
#[test]
fn permit_boundary_enforces_limit_and_preserves_digest() {
    let digest = Digest::new([42; 32]);
    let limit = Millimeters::try_new(SINGLE_STEP_MM_MAX).expect("valid limit");
    let approved = evaluate_admission(limit, digest).expect("inclusive limit");
    assert_eq!(approved.consume(), digest);
    let above = Millimeters::try_new(SINGLE_STEP_MM_MAX.checked_add(1).expect("successor"))
        .expect("first step above policy limit");
    let denied = evaluate_admission(above, digest).expect_err("excess denied");
    assert_eq!(denied.kind(), ErrorKind::PolicyDenied);
}
