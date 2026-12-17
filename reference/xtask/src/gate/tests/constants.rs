//! Repeated-literal needles (`[NUM-06]`).

use std::fs;
use std::path::{Path, PathBuf};

use super::scratch_dir;
use crate::gate::checks;

fn member(root: &Path, name: &str, files: &[(&str, &str)]) -> Vec<PathBuf> {
    let directory = root.join("crates").join(name);
    let source_dir = directory.join("src");
    fs::create_dir_all(&source_dir).expect("src");
    fs::write(
        directory.join("Cargo.toml"),
        format!("[package]\nname = \"demo-{name}\"\n"),
    )
    .expect("manifest");
    files
        .iter()
        .map(|(file, code)| {
            let path = source_dir.join(file);
            fs::write(&path, code).expect("source");
            path
        })
        .collect()
}

#[test]
fn needle_named_value_repeated_raw_rejected() {
    let root = scratch_dir("constants");
    let mut files = member(
        &root,
        "demo",
        &[(
            "step.rs",
            "const RETRY_LIMIT: u32 = 5;\nfn f(retries: u32) { if retries == 5 { } }\n",
        )],
    );
    let err = checks::check_constants(&root, &files).expect_err("repeated numeric literal");
    assert_eq!(err.rule_id(), "NUM-06");
    files = member(
        &root,
        "demo",
        &[(
            "step.rs",
            "const RETRY_LIMIT: u32 = 5;\nfn f(retries: u32) { if retries == RETRY_LIMIT { } }\n",
        )],
    );
    checks::check_constants(&root, &files).expect("named constant is referenced");
    files = member(
        &root,
        "demo",
        &[(
            "driver.rs",
            "const JOURNAL_MODE: &str = \"WAL\";\nfn f(mode: &str) { if mode == \"WAL\" { } }\n",
        )],
    );
    let err = checks::check_constants(&root, &files).expect_err("repeated string literal");
    assert_eq!(err.rule_id(), "NUM-06");
    files = member(
        &root,
        "demo",
        &[("step.rs", "fn f(retries: u32) { if retries == 5 { } }\n")],
    );
    checks::check_constants(&root, &files)
        .expect("an unnamed comparison is not a repeated constant");
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn literals_are_crate_local() {
    let root = scratch_dir("constants_local");
    let mut files = member(
        &root,
        "producer",
        &[("config.rs", "const TIMEOUT_MS: u64 = 500;\n")],
    );
    files.extend(member(
        &root,
        "validator",
        &[("check.rs", "fn f(timeout: u64) { if timeout == 500 { } }\n")],
    ));
    checks::check_constants(&root, &files).expect("different crates keep independent literals");
    let files = member(
        &root,
        "producer",
        &[(
            "config.rs",
            "const TIMEOUT_MS: u64 = 500;\nfn f(timeout: u64) { if timeout == 500 { } }\n",
        )],
    );
    let err = checks::check_constants(&root, &files).expect_err("same module repeats the literal");
    assert_eq!(err.rule_id(), "NUM-06");
    fs::remove_dir_all(root).expect("cleanup");
}
