//! Live-needle self-tests (`[LINT-03]`): every `arch-gate` detector is proven against synthetic violations.

use std::fs;
use std::path::Path;

use super::{
    check_agents_pointer, check_closed_root, check_constitution_version, check_fixtures_manifest,
    check_readme_budget, manifest, source,
};

#[test]
fn needle_mod_rs_rejected() {
    let dir = temp_dir("mod_rs");
    fs::create_dir_all(dir.join("crates/core/src/sub")).expect("create dirs");
    fs::write(dir.join("crates/core/src/sub/mod.rs"), "// bad\n").expect("write mod.rs");
    let err = source::check_tree_rules(&dir).expect_err("mod.rs must fail");
    assert_eq!(err.rule_id(), "MOD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_root_src_tests_rs_rejected() {
    let dir = temp_dir("src_tests_rs");
    fs::create_dir_all(dir.join("crates/core/src")).expect("create dirs");
    fs::write(dir.join("crates/core/src/tests.rs"), "// bad\n").expect("write tests.rs");
    let err = source::check_tree_rules(&dir).expect_err("src/tests.rs must fail");
    assert_eq!(err.rule_id(), "MOD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_docs_folder_rejected() {
    let dir = temp_dir("docs_dir");
    fs::create_dir_all(dir.join("docs")).expect("create docs");
    let err = check_closed_root(&dir).expect_err("docs/ must fail");
    assert_eq!(err.rule_id(), "ARCH-06");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_constitution_version_mismatch_rejected() {
    let dir = temp_dir("const_ver");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "> **Status:** NORMATIVE · **Version:** 9.9 ·\n",
    )
    .expect("write constitution");
    let err = check_constitution_version(&dir, "1.8").expect_err("version drift must fail");
    assert_eq!(err.rule_id(), "CHAR-03");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_agents_pointer_bloat_rejected() {
    let dir = temp_dir("agents_bloat");
    fs::write(dir.join("AGENTS.md"), "1\n2\n3\n4\n5\n6\nCONSTITUTION.md\n").expect("write agents");
    let err = check_agents_pointer(&dir).expect_err("bloated AGENTS.md must fail");
    assert_eq!(err.rule_id(), "ARCH-08");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_readme_over_50_lines_rejected() {
    let dir = temp_dir("readme_budget");
    let big = "line\n".repeat(51);
    fs::write(dir.join("README.md"), big).expect("write README");
    let err = check_readme_budget(&dir).expect_err("51-line README must fail");
    assert_eq!(err.rule_id(), "BUD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_untracked_fixture_file_rejected() {
    let dir = temp_dir("untracked_fixture");
    fs::create_dir_all(dir.join("fixtures")).expect("create fixtures");
    fs::write(dir.join("fixtures/MANIFEST.sha256"), "").expect("write manifest");
    fs::write(dir.join("fixtures/rogue.bin"), b"rogue").expect("write rogue");
    let err = check_fixtures_manifest(&dir).expect_err("untracked fixture must fail");
    assert_eq!(err.rule_id(), "MOD-07");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_weasel_word_filename_rejected() {
    let dir = temp_dir("weasel_name");
    fs::create_dir_all(dir.join("crates/core/src")).expect("create dirs");
    fs::write(dir.join("crates/core/src/helper.rs"), "// bad\n").expect("write helper.rs");
    let err = source::check_tree_rules(&dir).expect_err("helper.rs must fail");
    assert_eq!(err.rule_id(), "NAM-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_duplicate_public_path_rejected() {
    let bad = "pub mod foo;\npub use foo::Bar;\n";
    let err = source::check_rust_source(Path::new("crates/core/src/lib.rs"), bad)
        .expect_err("duplicate public path must fail");
    assert_eq!(err.rule_id(), "MOD-06");
}

#[test]
fn needle_silent_result_discards_and_non_exhaustive_rejected() {
    for (snippet, expected_rule) in [
        ("fn f() { let _ = Ok::<(), ()>(()); }\n", "ERR-03"),
        ("fn f() { let x = Ok::<u32, ()>(1).ok(); }\n", "ERR-03"),
        (
            "fn f() { let x = Ok::<u32, ()>(1).unwrap_or_default(); }\n",
            "ERR-03",
        ),
        ("#[non_exhaustive]\npub enum State { A }\n", "SAFE-09"),
        (
            "#[expect(dead_code, reason = \"x\")]\nfn dead() {}\n",
            "LINT-02",
        ),
        ("impl core::ops::Add for Qty {}\n", "NUM-01"),
    ] {
        let err = source::check_rust_source(Path::new("crates/core/src/a.rs"), snippet)
            .expect_err("forbidden construct must fail");
        assert_eq!(err.rule_id(), expected_rule);
    }
}

#[test]
fn needle_missing_manifest_description_rejected() {
    let dir = temp_dir("missing_desc");
    let manifest_path = dir.join("Cargo.toml");
    fs::write(
        &manifest_path,
        "[package]\nname = \"demo\"\nreadme = false\n",
    )
    .expect("write manifest");
    let err =
        manifest::check_member_manifest(&manifest_path).expect_err("missing description must fail");
    assert_eq!(err.rule_id(), "ARCH-08");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn sloc_counter_ignores_doc_comments_and_blank_lines() {
    let sample = "//! doc\n/// item\n\npub fn a() -> u32 {\n    1\n}\n";
    assert_eq!(source::count_executable_sloc(sample), 3);
}

fn temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "constitution_gate_test_{label}_{}",
        std::process::id()
    ));
    let _existed = fs::remove_dir_all(&dir).is_ok();
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}
