//! Hazard/invariant traceability needles.

use std::fs;

use super::scratch_dir;
use crate::gate::traceability;

#[test]
fn needle_untraced_invariant_or_hazard_rejected() {
    let dir = scratch_dir("traceability");
    let member = dir.join("crates/demo/src");
    fs::create_dir_all(&member).expect("src");
    let path = member.join("lib.rs");
    let header = "//! # Invariants\n//!\n//! - [INV-DEMO-01] bounded.\n";
    let traced = format!("{header}\n/// [INV-DEMO-01]\n#[test]\nfn bounded() {{}}\n");
    let uncontrolled = "//! # Invariants\n//!\n//! - [INV-DEMO-01] bounded.\n//! - [HAZ-DEMO-01] loss without control.\n\n/// [INV-DEMO-01]\n#[test]\nfn bounded() {}\n\n/// [HAZ-DEMO-01]\n#[test]\nfn loss() {}\n";
    let controlled = uncontrolled.replace("loss without control", "loss; control [INV-DEMO-01]");
    fs::write(&path, header).expect("source");
    let err = traceability::check(std::slice::from_ref(&path)).expect_err("untraced");
    assert_eq!(err.rule_id(), "DOC-03");
    fs::write(&path, &traced).expect("source");
    traceability::check(std::slice::from_ref(&path)).expect("traced");
    fs::write(&path, uncontrolled).expect("source");
    let err = traceability::check(std::slice::from_ref(&path)).expect_err("uncontrolled hazard");
    assert_eq!(err.rule_id(), "DOC-03");
    fs::write(&path, controlled).expect("source");
    traceability::check(&[path]).expect("controlled hazard");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_test_sources_do_not_declare_invariants() {
    let dir = scratch_dir("traceability_test_source");
    let production = dir.join("crates/demo/src/state.rs");
    fs::create_dir_all(production.parent().expect("src")).expect("src");
    let header = "//! [INV-FAKE-01] test-only.\n\n/// [INV-FAKE-01]\n#[test]\nfn cites() {}\n";
    for path in [
        dir.join("crates/demo/tests/it.rs"),
        dir.join("crates/demo/src/state/tests.rs"),
    ] {
        fs::create_dir_all(path.parent().expect("tests")).expect("test dirs");
        fs::write(&path, header).expect("test source");
        let err = traceability::check(std::slice::from_ref(&path))
            .expect_err("test source cannot declare");
        assert_eq!(err.rule_id(), "DOC-03");
    }
    fs::write(
        &production,
        "//! [INV-DEMO-01] production.\n\n/// [INV-DEMO-01]\n#[test]\nfn bounded() {}\n",
    )
    .expect("production");
    fs::write(
        dir.join("crates/demo/tests/it.rs"),
        "/// [INV-DEMO-01]\n#[test]\nfn cites() {}\n",
    )
    .expect("test source");
    traceability::check(&[production, dir.join("crates/demo/tests/it.rs")])
        .expect("production declaration with test citation");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_cfg_test_module_does_not_declare_invariants() {
    let dir = scratch_dir("traceability_cfg_test");
    fs::create_dir_all(dir.join("crates/demo/src")).expect("src");
    let path = dir.join("crates/demo/src/state.rs");
    let fake = "#[cfg(test)]\nmod tests {\n    //! [INV-FAKE-02] test-only.\n\n    /// [INV-FAKE-02]\n    #[test]\n    fn fake() {}\n}\n";
    fs::write(&path, fake).expect("source");
    let err =
        traceability::check(std::slice::from_ref(&path)).expect_err("cfg(test) cannot declare");
    assert_eq!(err.rule_id(), "DOC-03");
    let after = "#[cfg(test)]\nmod tests {\n    /// [INV-AFTER-01]\n    #[test]\n    fn cites() {}\n}\n\nmod production {\n    //! [INV-AFTER-01] declared after the test module.\n}\n";
    fs::write(&path, after).expect("source");
    traceability::check(std::slice::from_ref(&path)).expect("context leaves the module");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_cfg_predicate_test_module_does_not_declare_invariants() {
    let dir = scratch_dir("traceability_cfg_predicate");
    fs::create_dir_all(dir.join("crates/demo/src")).expect("src");
    let path = dir.join("crates/demo/src/state.rs");
    for predicate in ["all(test, unix)", "any(test, unix)"] {
        let fake = format!(
            "#[cfg({predicate})]\nmod tests {{\n    //! [INV-FAKE-04] test-only.\n\n    /// [INV-FAKE-04]\n    #[test]\n    fn fake() {{}}\n}}\n"
        );
        fs::write(&path, fake).expect("source");
        let err = traceability::check(std::slice::from_ref(&path))
            .expect_err("test-gated module cannot declare");
        assert_eq!(err.rule_id(), "DOC-03", "{predicate}");
    }
    let production = "#[cfg(not(test))]\nmod production {\n    //! [INV-PROD-01] production.\n}\n\n/// [INV-PROD-01]\n#[test]\nfn cites() {}\n";
    fs::write(&path, production).expect("source");
    traceability::check(std::slice::from_ref(&path)).expect("not(test) stays production");
    fs::remove_dir_all(dir).expect("cleanup");
}
