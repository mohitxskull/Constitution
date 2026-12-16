//! Live-needle self-tests (`[LINT-03]`): every `arch-gate` detector is proven against synthetic violations.

use std::fs;
use std::path::Path;

use super::{
    artifacts, check_agents_pointer, check_closed_root, check_constitution_version,
    check_fixtures_manifest, check_readme_budget, manifest, root, source,
};

#[test]
fn needle_mod_rs_rejected() {
    let dir = scratch_dir("mod_rs");
    fs::create_dir_all(dir.join("crates/core/src/sub")).expect("create dirs");
    fs::write(dir.join("crates/core/src/sub/mod.rs"), "// bad\n").expect("write mod.rs");
    let err = source::check_tree_rules(&dir).expect_err("mod.rs must fail");
    assert_eq!(err.rule_id(), "MOD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_root_src_tests_rs_rejected() {
    let dir = scratch_dir("src_tests_rs");
    fs::create_dir_all(dir.join("crates/core/src")).expect("create dirs");
    fs::write(dir.join("crates/core/src/tests.rs"), "// bad\n").expect("write tests.rs");
    let err = source::check_tree_rules(&dir).expect_err("src/tests.rs must fail");
    assert_eq!(err.rule_id(), "MOD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_docs_folder_rejected() {
    let dir = scratch_dir("docs_dir");
    fs::create_dir_all(dir.join("docs")).expect("create docs");
    let err = check_closed_root(&dir).expect_err("docs/ must fail");
    assert_eq!(err.rule_id(), "ARCH-06");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_constitution_version_mismatch_rejected() {
    let dir = scratch_dir("const_ver");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "> **Status:** NORMATIVE · **Version:** 9.9 ·\n",
    )
    .expect("write constitution");
    let err = check_constitution_version(&dir, "3.0").expect_err("version drift must fail");
    assert_eq!(err.rule_id(), "CHAR-03");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_agents_pointer_bloat_rejected() {
    let dir = scratch_dir("agents_bloat");
    fs::write(dir.join("AGENTS.md"), "1\n2\n3\n4\n5\n6\nCONSTITUTION.md\n").expect("write agents");
    let err = check_agents_pointer(&dir).expect_err("bloated AGENTS.md must fail");
    assert_eq!(err.rule_id(), "ARCH-08");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_readme_over_50_lines_rejected() {
    let dir = scratch_dir("readme_budget");
    let big = "line\n".repeat(51);
    fs::write(dir.join("README.md"), big).expect("write README");
    let err = check_readme_budget(&dir).expect_err("51-line README must fail");
    assert_eq!(err.rule_id(), "BUD-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_untracked_fixture_file_rejected() {
    let dir = scratch_dir("untracked_fixture");
    fs::create_dir_all(dir.join("fixtures")).expect("create fixtures");
    fs::write(dir.join("fixtures/empty.bin"), []).expect("write vector");
    fs::write(dir.join("fixtures/MANIFEST.sha256"), EMPTY_VECTOR).expect("write manifest");
    fs::write(dir.join("fixtures/rogue.bin"), b"rogue").expect("write rogue");
    let err = check_fixtures_manifest(&dir).expect_err("untracked fixture must fail");
    assert_eq!(err.rule_id(), "MOD-07");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_weasel_word_filename_rejected() {
    let dir = scratch_dir("weasel_name");
    fs::create_dir_all(dir.join("crates/core/src")).expect("create dirs");
    fs::write(dir.join("crates/core/src/helper.rs"), "// bad\n").expect("write helper.rs");
    let err = source::check_tree_rules(&dir).expect_err("helper.rs must fail");
    assert_eq!(err.rule_id(), "NAM-01");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn needle_banned_identifier_rejected() {
    let path = Path::new("crates/core/src/a.rs");
    for code in [
        "struct CommandManager;",
        "fn process_data() {}",
        "fn f() { let tmp = 1; }",
        "fn f(service: u8) {}",
        "type CommandData = u8;",
        "impl CommandIndex { fn handle_data(&self) {} }",
    ] {
        let err = source::check_rust_source(path, code).expect_err("banned identifier");
        assert_eq!(err.rule_id(), "NAM-01", "{code}");
    }
}

#[test]
fn needle_domain_identifier_and_foreign_path_accepted() {
    let path = Path::new("crates/core/src/a.rs");
    for code in [
        "struct CommandIndex;",
        "fn f() { let active_leases = 1; }",
        "fn f() { external_crate::data::Manager::new(); }",
        "struct CanFrameCodec;",
        "fn f() { let base64_payload = 1; }",
        "impl CommandIndex { fn admit(&self) {} }",
    ] {
        source::check_rust_source(path, code).expect("domain identifiers");
    }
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
        (
            "fn f(result: Result<(), ()>) { if result.is_err() {} }\n",
            "ERR-03",
        ),
        ("#[non_exhaustive]\npub enum State { A }\n", "SAFE-09"),
        (
            "#[expect(dead_code, reason = \"x\")]\nfn dead() {}\n",
            "LINT-02",
        ),
    ] {
        let err = source::check_rust_source(Path::new("crates/core/src/a.rs"), snippet)
            .expect_err("forbidden construct must fail");
        assert_eq!(err.rule_id(), expected_rule);
    }
}

#[test]
fn needle_missing_manifest_description_rejected() {
    let dir = scratch_dir("missing_desc");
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

fn write_manifest(directory: &Path) {
    let output = std::process::Command::new("sha256sum")
        .arg("config.json")
        .current_dir(directory)
        .output()
        .expect("digest artifact");
    fs::write(directory.join("MANIFEST.sha256"), output.stdout).expect("write manifest");
}

fn scratch_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "constitution_gate_test_{label}_{}",
        std::process::id()
    ));
    let _existed = fs::remove_dir_all(&dir).is_ok();
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

const EMPTY_VECTOR: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  empty.bin\n";

#[test]
fn fixture_inventory_requires_exact_matching_regular_files() {
    let root = scratch_dir("inventory");
    let fixtures = root.join("fixtures");
    let manifest = fixtures.join("MANIFEST.sha256");
    fs::create_dir(&fixtures).expect("fixtures");
    fs::write(fixtures.join("empty.bin"), []).expect("vector");
    fs::write(&manifest, EMPTY_VECTOR).expect("manifest");
    check_fixtures_manifest(&root).expect("known digest");
    for extra in [
        EMPTY_VECTOR,
        "junk\n",
        "\n",
        &EMPTY_VECTOR.replace("empty.bin", "../other.bin"),
        &EMPTY_VECTOR.replace("empty.bin", "absent.bin"),
    ] {
        fs::write(&manifest, format!("{EMPTY_VECTOR}{extra}")).expect("manifest");
        let error = check_fixtures_manifest(&root).expect_err("invalid inventory");
        assert_eq!(error.rule_id(), "MOD-07");
    }
    fs::write(&manifest, EMPTY_VECTOR).expect("manifest");
    fs::write(fixtures.join("empty.bin"), [1]).expect("alter vector");
    assert!(check_fixtures_manifest(&root).is_err());
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn fixture_directory_missing_rejected() {
    let root = scratch_dir("missing_vectors");
    let error = check_fixtures_manifest(&root).expect_err("missing fixtures");
    assert_eq!(error.rule_id(), "MOD-07");
    fs::remove_dir_all(root).expect("cleanup");
}

#[cfg(unix)]
#[test]
fn fixture_symlink_rejected_even_with_matching_digest() {
    let root = scratch_dir("linked_vector");
    let fixtures = root.join("fixtures");
    fs::create_dir(&fixtures).expect("fixtures");
    fs::write(root.join("other.bin"), []).expect("outside vector");
    std::os::unix::fs::symlink("../other.bin", fixtures.join("empty.bin")).expect("link");
    fs::write(fixtures.join("MANIFEST.sha256"), EMPTY_VECTOR).expect("manifest");
    let error = check_fixtures_manifest(&root).expect_err("linked fixture");
    assert_eq!(error.rule_id(), "MOD-07");
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn fixture_line_requires_single_portable_filename_and_hex_digest() {
    for name in [
        "",
        ".",
        "..",
        "-",
        "/absolute",
        "../other",
        "a/b",
        "a b",
        "MANIFEST.sha256",
    ] {
        assert_eq!(
            super::fixtures::fixture_name(&EMPTY_VECTOR.replace("empty.bin", name)),
            None
        );
    }
    assert_eq!(
        super::fixtures::fixture_name(&EMPTY_VECTOR.replacen('e', "g", 1)),
        None
    );
    assert_eq!(
        super::fixtures::fixture_name(&EMPTY_VECTOR.replace("  ", " ")),
        None
    );
}

#[test]
fn manifest_target_specific_core_dependency_rejected() {
    let root = scratch_dir("target_dep");
    fs::create_dir_all(root.join("crates/core")).expect("core");
    fs::write(root.join("Cargo.toml"), "[workspace]").expect("workspace");
    fs::write(root.join("crates/core/Cargo.toml"), "[package]\nname = 'demo-core'\ndescription = 'core'\nreadme = false\n[target.'cfg(windows)'.dependencies.other]\nversion = '1'").expect("manifest");
    let error = manifest::check_edges(&root, &root.join("crates/core"), &toml::Table::new())
        .expect_err("target dependency");
    assert_eq!(error.rule_id(), "ARCH-01");
    fs::remove_dir_all(root).expect("cleanup");
}

const SAMPLE_PACKAGE: &str = "[package]\nname='sample'\ndescription='example'\nreadme=false\n";

#[test]
fn manifest_inherited_alias_uses_actual_path() {
    let root = scratch_dir("inherited_alias").canonicalize().expect("root");
    let member = root.join("crates/engine-sample");
    fs::create_dir_all(&member).expect("engine");
    fs::write(
        member.join("Cargo.toml"),
        format!("{SAMPLE_PACKAGE}[dependencies]\ntrusted-core.workspace=true"),
    )
    .expect("manifest");
    for target in ["core", "adapter-memory"] {
        let path = root.join("crates").join(target);
        fs::create_dir_all(&path).expect("target");
        let workspace = format!("[workspace.dependencies]\ntrusted-core={{package='demo-{target}',path='crates/{target}'}}").parse().expect("workspace");
        let edges = manifest::check_edges(&root, &member, &workspace);
        if target == "core" {
            assert!(edges.expect("allowed").contains(&path));
        } else {
            assert_eq!(edges.expect_err("adapter").rule_id(), "ARCH-02");
        }
    }
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn manifest_comments_and_dev_edges_do_not_establish_production_use() {
    let root = scratch_dir("dev_only");
    fs::write(
        root.join("Cargo.toml"),
        format!("{SAMPLE_PACKAGE}# demo-core\n[dev-dependencies]\ndemo-core={{path='../core'}}"),
    )
    .expect("manifest");
    assert!(
        manifest::check_edges(&root, &root, &toml::Table::new())
            .expect("edges")
            .is_empty()
    );
    fs::write(
        root.join("Cargo.toml"),
        SAMPLE_PACKAGE.replace("readme=false", "# readme = false"),
    )
    .expect("manifest");
    assert_eq!(
        manifest::check_member_manifest(&root.join("Cargo.toml"))
            .expect_err("comment")
            .rule_id(),
        "ARCH-08"
    );
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn manifest_layer_allowlists_reject_misleading_names() {
    let root = scratch_dir("false_identity").canonicalize().expect("root");
    fs::create_dir_all(root.join("crates/engine-x")).expect("engine");
    for (member, dep, rule) in [
        ("crates/ports", "fake-core='1'", "ARCH-02"),
        (
            "crates/adapter-x",
            "alias={path='../engine-x',package='demo-engine-x'}",
            "ARCH-04",
        ),
        ("xtask", "toml={package='other',version='1'}", "ARCH-06"),
        ("xtask", "toml={git='example'}", "ARCH-06"),
        ("bins/ctl", "tool={path='../../xtask'}", "ARCH-05"),
    ] {
        let path = root.join(member);
        fs::create_dir_all(&path).expect("member");
        fs::write(
            path.join("Cargo.toml"),
            format!("{SAMPLE_PACKAGE}[dependencies]\n{dep}"),
        )
        .expect("manifest");
        let err =
            manifest::check_edges(&root, &path, &toml::Table::new()).expect_err("invalid edge");
        assert_eq!(err.rule_id(), rule);
    }
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn resolved_graph_checks_longest_chain_even_with_shortcut() {
    let root = Path::new("workspace");
    let bin = root.join("bins/ctl");
    let engine = root.join("crates/engine-x");
    let ports = root.join("crates/ports");
    let core = root.join("crates/core");
    let extra = root.join("crates/extra");
    let mut graph = std::collections::BTreeMap::from([
        (bin, [engine.clone(), core.clone()].into()),
        (engine, [ports.clone()].into()),
        (ports, [core.clone()].into()),
        (core.clone(), std::collections::BTreeSet::new()),
    ]);
    super::graph::compare(root, &graph, &graph).expect("four crates");
    graph.insert(extra.clone(), std::collections::BTreeSet::new());
    graph.insert(core, [extra].into());
    let err = super::graph::compare(root, &graph, &graph).expect_err("five crates");
    assert_eq!(err.rule_id(), "ARCH-10");
}

#[test]
fn resolved_graph_requires_exact_members_and_production_reachability() {
    let root = Path::new("workspace");
    let core = root.join("crates/core");
    let bin = root.join("bins/ctl");
    let mut declared = std::collections::BTreeMap::from([
        (bin.clone(), [core.clone()].into()),
        (core.clone(), std::collections::BTreeSet::new()),
        (root.join("crates/test-support"), [core.clone()].into()),
    ]);
    let mut actual = declared.clone();
    actual.remove(&core);
    let mismatch = super::graph::compare(root, &declared, &actual).expect_err("missing member");
    assert_eq!(mismatch.rule_id(), "ARCH-06");
    actual.insert(core, std::collections::BTreeSet::new());
    actual.insert(bin.clone(), std::collections::BTreeSet::new());
    let mismatch = super::graph::compare(root, &declared, &actual).expect_err("missing edge");
    assert_eq!(mismatch.rule_id(), "ARCH-06");
    declared.insert(bin, std::collections::BTreeSet::new());
    let orphan = super::graph::compare(root, &declared, &actual).expect_err("test-only consumer");
    assert_eq!(orphan.rule_id(), "ARCH-05");
}

#[test]
fn syntax_ignores_examples_and_checks_multiline_constructs() {
    let path = Path::new("crates/core/src/lib.rs");
    for (code, rule) in [
        ("fn f() { let\n _=task(); }", "ERR-03"),
        ("#[cfg_attr(test, allow(dead_code))] struct X;", "LINT-02"),
        ("#[expect(unused, dead_code)] struct X;", "LINT-02"),
        ("pub mod math {} pub use self::{math::X};", "MOD-06"),
        ("pub use x::{A, *};", "MOD-06"),
        ("fn f() { std :: env :: var(\"KEY\"); }", "MOD-07"),
        ("fn f() { Command::new(\"sh\").arg(\"-c\"); }", "SEC-04"),
        ("fn incomplete(", "LINT-03"),
    ] {
        let error = source::check_rust_source(path, code).expect_err("blocked syntax");
        assert_eq!(error.rule_id(), rule, "{code}");
    }
    let examples = r#"
/* let _ = task(); */
const EXAMPLE: &str = "HashMap .ok() #[deprecated]";
struct HashMapStats;
mod nested { pub mod math {} }
pub use math::X;
"#;
    source::check_rust_source(path, examples).expect("examples and unrelated scopes");
}

#[test]
fn syntax_checks_renamed_imports() {
    let path = Path::new("crates/engine-demo/src/state.rs");
    for (code, rule) in [
        ("use std::{env::{var as fetch}};", "MOD-07"),
        ("use std::collections::HashMap as Table;", "SAFE-04"),
        (
            "use std::sync::atomic::Ordering::{Relaxed as Weak};",
            "MEM-07",
        ),
        (
            "use tokio::sync::mpsc::unbounded_channel as channel;",
            "MEM-04",
        ),
        (
            "type Contended = std::sync::Arc<std::sync::Mutex<u8>>;",
            "MEM-04",
        ),
    ] {
        let err = source::check_rust_source(path, code).expect_err("restricted syntax");
        assert_eq!(err.rule_id(), rule, "{code}");
    }
    let err = source::check_rust_source(
        Path::new("xtask/src/gate/tests.rs"),
        "fn f() {\n let _ = task();\n}",
    )
    .expect_err("no file exemptions");
    assert!(err.to_string().contains("tests.rs:2 "), "{err}");
}

#[test]
fn syntax_checks_control_flow_nesting_depth() {
    let path = Path::new("crates/core/src/a.rs");
    for accepted in [
        "fn f() { if a { if b { if c {} } } }",
        "fn f() { if a {} else if b {} else if c {} }",
        "fn f() { match x { _ => { for y in z { while w {} } } } }",
        "fn f() { let g = || { if a { if b { if c {} } } }; }",
    ] {
        source::check_rust_source(path, accepted).expect("depth 3 is allowed");
    }
    for rejected in [
        "fn f() { if a { if b { if c { if d {} } } } }",
        "fn f() { if a {} else if b {} else if c {} else if d {} }",
        "fn f() { match x { _ => { for y in z { while w { loop {} } } } } }",
        "fn f() { let g = || { if a { if b { if c { if d {} } } } }; }",
    ] {
        let err = source::check_rust_source(path, rejected).expect_err("depth 4 is rejected");
        assert_eq!(err.rule_id(), "BUD-01", "{rejected}");
    }
}

#[test]
fn syntax_checks_every_environment_accessor() {
    let crate_path = Path::new("crates/core/src/a.rs");
    for code in [
        "fn f() { std::env::var(\"K\"); }",
        "fn f() { std::env::var_os(\"K\"); }",
        "fn f() { std::env::vars(); }",
        "fn f() { std::env::vars_os(); }",
        "use std::env::var_os;",
        "use std::{env::{vars, vars_os}};",
    ] {
        let err = source::check_rust_source(crate_path, code).expect_err("env outside bins");
        assert_eq!(err.rule_id(), "MOD-07", "{code}");
    }
    let bin_path = Path::new("bins/ctl/src/config.rs");
    for code in [
        "fn f() { std::env::var_os(\"K\"); }",
        "fn f() { std::env::vars_os(); }",
        "use std::env::{var_os, vars};",
    ] {
        source::check_rust_source(bin_path, code).expect("bins parse configuration");
    }
}

#[test]
fn syntax_checks_print_macros_outside_operator_output() {
    for (path, code) in [
        (
            Path::new("crates/core/src/a.rs"),
            "fn f() { println!(\"x\"); }",
        ),
        (
            Path::new("crates/core/src/a.rs"),
            "fn f() { eprintln!(\"x\"); }",
        ),
        (
            Path::new("bins/ctl/src/main.rs"),
            "fn main() { println!(\"x\"); }",
        ),
        (
            Path::new("crates/core/src/a.rs"),
            "#[cfg(test)] mod tests { #[test] fn t() { println!(\"x\"); } }",
        ),
    ] {
        let err = source::check_rust_source(path, code).expect_err("print macro");
        assert_eq!(err.rule_id(), "LINT-03", "{code}");
    }
    for path in [
        Path::new("bins/ctl/src/output.rs"),
        Path::new("bins/replay/src/output.rs"),
    ] {
        for code in [
            "pub fn emit() { println!(\"x\"); }",
            "pub fn emit_error() { eprintln!(\"x\"); }",
        ] {
            source::check_rust_source(path, code).expect("operator output sink");
        }
    }
    source::check_rust_source(
        Path::new("bins/ctl/build.rs"),
        "fn main() { println!(\"cargo::rustc-env=BUILD_TARGET={target}\"); }",
    )
    .expect("build scripts emit Cargo protocol directives");
}

#[test]
fn clippy_resolves_result_methods_without_banning_unrelated_names() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let run = |body: &str| {
        let mut child = Command::new("clippy-driver")
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .env("CLIPPY_CONF_DIR", super::super::workspace_root())
            .args([
                "--edition=2024",
                "--emit=metadata",
                "-o",
                "-",
                "-Dclippy::disallowed_methods",
                "-",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start pinned Clippy");
        writeln!(child.stdin.take().expect("stdin"), "fn main() {{ {body} }}").expect("source");
        child.wait_with_output().expect("Clippy output")
    };
    for bad in [
        "let _value = Err::<u8, ()>(()).ok();",
        "let _value = Result::ok(Ok::<u8, ()>(1));",
        "let _value = Err::<u8, ()>(()).unwrap_or_default();",
        "macro_rules! discard { ($e:expr) => { $e.ok() }; } let _value = discard!(Err::<u8, ()>(()));",
    ] {
        let output = run(bad);
        let diagnostic = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success() && diagnostic.contains("[ERR-03]"),
            "{diagnostic}"
        );
    }
    let good = "struct Status; impl Status { fn ok(self) -> bool {true} } let _ready = Status.ok(); let _size = std::env::args().next().unwrap_or_default();";
    source::check_rust_source(
        Path::new("crates/core/src/a.rs"),
        &format!("fn main() {{ {good} }}"),
    )
    .expect("unrelated names");
    let output = run(good);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn inline_test_budget_ends_at_its_own_closing_brace() {
    let path = Path::new("crates/core/src/example.rs");
    let code = |count| {
        format!(
            "#[cfg( test )] mod checks {{\n{}{}{}\n}}\n{}",
            "/// sample\n".repeat(20),
            "/* outer /* nested */ */\n".repeat(20),
            "const _: u8 = 0;\n".repeat(count),
            "const _: u8 = 1;\n".repeat(160)
        )
    };
    source::check_rust_source(path, &code(148)).expect("150 including braces");
    let err = source::check_rust_source(path, &code(149)).expect_err("151 lines");
    assert_eq!(err.rule_id(), "BUD-01");
}

#[test]
fn tokei_checks_coverage_and_nested_comment_classification() {
    let root = scratch_dir("tokei");
    for name in ["bins", "crates", "xtask/src"] {
        fs::create_dir_all(root.join(name)).expect("create directory");
    }
    fs::write(root.join("xtask/Cargo.toml"), "").expect("manifest");
    let file = root.join("xtask/src/lib.rs");
    let code = |count| {
        format!(
            "{}{}",
            "/* nested /* block */ */\n".repeat(20),
            "const _: &str = \"//\";\n".repeat(count)
        )
    };
    fs::write(&file, code(100)).expect("source");
    super::budget::check(&root, std::slice::from_ref(&file)).expect("100 code lines");
    assert!(super::budget::check(&root, &[]).is_err());
    fs::write(&file, code(101)).expect("source");
    let err = super::budget::check(&root, &[file]).expect_err("101 lines");
    assert_eq!(err.rule_id(), "BUD-01");
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn needle_dangling_constitution_reference_rejected() {
    let dir = scratch_dir("constitution_refs");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "> **Version:** 1.9\n\n**[ABC-01]** rule\n\nSee [ABC-02] and §1.1.\n\n## 1. Scope\n",
    )
    .expect("write constitution");
    let err = root::check_constitution_integrity(&dir).expect_err("undefined rule");
    assert_eq!(err.rule_id(), "CHAR-03");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "> **Version:** 1.9\n\n**[ABC-01]** rule\n\nSee [ABC-01], [INV-CORE-01] and §1.\n\n## 1. Scope\n",
    )
    .expect("write constitution");
    root::check_constitution_integrity(&dir).expect("resolved references");
    fs::remove_dir_all(dir).expect("cleanup");
}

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
    let err = super::traceability::check(std::slice::from_ref(&path)).expect_err("untraced");
    assert_eq!(err.rule_id(), "DOC-03");
    fs::write(&path, &traced).expect("source");
    super::traceability::check(std::slice::from_ref(&path)).expect("traced");
    fs::write(&path, uncontrolled).expect("source");
    let err =
        super::traceability::check(std::slice::from_ref(&path)).expect_err("uncontrolled hazard");
    assert_eq!(err.rule_id(), "DOC-03");
    fs::write(&path, controlled).expect("source");
    super::traceability::check(&[path]).expect("controlled hazard");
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
        let err = super::traceability::check(std::slice::from_ref(&path))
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
    super::traceability::check(&[production, dir.join("crates/demo/tests/it.rs")])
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
    let err = super::traceability::check(std::slice::from_ref(&path))
        .expect_err("cfg(test) cannot declare");
    assert_eq!(err.rule_id(), "DOC-03");
    let after = "#[cfg(test)]\nmod tests {\n    /// [INV-AFTER-01]\n    #[test]\n    fn cites() {}\n}\n\nmod production {\n    //! [INV-AFTER-01] declared after the test module.\n}\n";
    fs::write(&path, after).expect("source");
    super::traceability::check(std::slice::from_ref(&path)).expect("context leaves the module");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_unlisted_compile_time_crate_rejected() {
    let mut found: std::collections::BTreeMap<&str, String> = super::compile_time::ALLOWLIST
        .iter()
        .map(|(name, _, _)| (*name, "id".to_owned()))
        .collect();
    super::compile_time::audit(&found).expect("allowlisted");
    found.insert("serde_derive", "id".to_owned());
    let err = super::compile_time::audit(&found).expect_err("unlisted");
    assert_eq!(err.rule_id(), "DEP-04");
    let stale = std::collections::BTreeMap::new();
    let err = super::compile_time::audit(&stale).expect_err("stale allowlist");
    assert_eq!(err.rule_id(), "DEP-04");
}

#[test]
fn needle_duplicate_constitution_rule_and_broken_anchor_rejected() {
    let dir = scratch_dir("constitution_self_check");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "**[ABC-01]** one\n\n**[ABC-01]** two\n",
    )
    .expect("write constitution");
    let err = root::check_constitution_integrity(&dir).expect_err("duplicate rule");
    assert_eq!(err.rule_id(), "CHAR-03");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "- [Scope](#1-scope)\n- [Missing](#2-missing)\n\n## 1. Scope\n",
    )
    .expect("write constitution");
    let err = root::check_constitution_integrity(&dir).expect_err("dangling anchor");
    assert_eq!(err.rule_id(), "CHAR-03");
    fs::write(
        dir.join("CONSTITUTION.md"),
        "- [Scope](#1-scope)\n\n## 1. Scope\n",
    )
    .expect("write constitution");
    root::check_constitution_integrity(&dir).expect("resolved anchor");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_unloaded_or_misplaced_native_artifact_rejected() {
    let dir = scratch_dir("native_artifact");
    let member = dir.join("crates/demo");
    fs::create_dir_all(member.join("src")).expect("src");
    fs::create_dir_all(member.join("migrations")).expect("migrations");
    fs::write(member.join("src/lib.rs"), "").expect("lib");
    fs::write(
        member.join("migrations/0001_init.sql"),
        "CREATE TABLE t(x);",
    )
    .expect("sql");
    let err = artifacts::check_native_artifacts(&dir).expect_err("unloaded artifact");
    assert_eq!(err.rule_id(), "MOD-08");
    fs::write(
        member.join("src/lib.rs"),
        "const SCHEMA: &str = include_str!(\"../migrations/0001_init.sql\");",
    )
    .expect("lib");
    artifacts::check_native_artifacts(&dir).expect("loaded artifact");
    fs::write(member.join("src/rogue.sql"), "SELECT 1;").expect("rogue");
    assert!(artifacts::check_native_artifacts(&dir).is_err());
    fs::remove_file(member.join("src/rogue.sql")).expect("cleanup rogue");
    fs::create_dir_all(member.join("resources")).expect("resources");
    fs::write(member.join("resources/config.json"), "{}").expect("json");
    assert!(artifacts::check_native_artifacts(&dir).is_err());
    fs::write(
        member.join("src/lib.rs"),
        "const SCHEMA: &str = include_str!(\"../migrations/0001_init.sql\");
         const CONFIG: &str = include_str!(\"../resources/config.json\");",
    )
    .expect("lib");
    assert!(artifacts::check_native_artifacts(&dir).is_err());
    write_manifest(&member.join("resources"));
    artifacts::check_native_artifacts(&dir).expect("loaded resources");
    fs::write(member.join("resources/config.json"), "{\"changed\":true}").expect("mutate");
    assert!(artifacts::check_native_artifacts(&dir).is_err());
    fs::write(member.join("resources/config.json"), "{}").expect("restore");
    fs::write(member.join("migrations/0002_config.json"), "{}").expect("wrong extension");
    assert!(artifacts::check_native_artifacts(&dir).is_err());
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_binary_native_artifact_rejected() {
    let dir = scratch_dir("binary_artifact");
    let member = dir.join("bins/ctl");
    fs::create_dir_all(member.join("src")).expect("src");
    fs::write(
        member.join("Cargo.toml"),
        "[package]\nname = \"demo-ctl\"\n",
    )
    .expect("manifest");
    fs::write(member.join("src/main.rs"), "fn main() {}\n").expect("main");
    artifacts::check_native_artifacts(&dir).expect("clean binary tree");
    fs::create_dir_all(member.join("sql")).expect("sql");
    fs::write(member.join("sql/rogue.sql"), "SELECT 1;").expect("rogue");
    let err = artifacts::check_native_artifacts(&dir).expect_err("binary artifact");
    assert_eq!(err.rule_id(), "MOD-08");
    fs::remove_dir_all(dir).expect("cleanup");
}
