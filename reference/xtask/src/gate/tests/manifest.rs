//! Manifest, crate-layer, and `L0` compiler-lock needles.

use std::fs;

use super::scratch_dir;
use crate::gate::manifest;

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

#[test]
fn manifest_target_specific_core_dependency_rejected() {
    let root = scratch_dir("target_dep");
    fs::create_dir_all(root.join("crates/core")).expect("core");
    fs::write(root.join("Cargo.toml"), "[workspace]").expect("workspace");
    fs::write(root.join("crates/core/Cargo.toml"), "[package]\nname = 'demo-core'\ndescription = 'core'\nreadme = false\n[lints]\nworkspace = true\n[target.'cfg(windows)'.dependencies.other]\nversion = '1'").expect("manifest");
    let error = manifest::check_edges(&root, &root.join("crates/core"), &toml::Table::new())
        .expect_err("target dependency");
    assert_eq!(error.rule_id(), "ARCH-01");
    fs::remove_dir_all(root).expect("cleanup");
}

const SAMPLE_PACKAGE: &str =
    "[package]\nname='sample'\ndescription='example'\nreadme=false\n[lints]\nworkspace=true\n";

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
fn needle_member_manifest_requires_workspace_lints() {
    let dir = scratch_dir("workspace_lints");
    let path = dir.join("Cargo.toml");
    fs::write(
        &path,
        "[package]\nname = \"demo\"\ndescription = \"demo\"\nreadme = false\n",
    )
    .expect("manifest");
    let err = manifest::check_member_manifest(&path).expect_err("missing lints must fail");
    assert_eq!(err.rule_id(), "ARCH-08");
    fs::write(
        &path,
        "[package]\nname = \"demo\"\ndescription = \"demo\"\nreadme = false\n[lints]\nworkspace = false\n",
    )
    .expect("manifest");
    assert!(manifest::check_member_manifest(&path).is_err());
    fs::write(
        &path,
        "[package]\nname = \"demo\"\ndescription = \"demo\"\nreadme = false\n[lints]\nworkspace = true\n",
    )
    .expect("manifest");
    manifest::check_member_manifest(&path).expect("workspace lints");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn manifest_build_dependencies_follow_layer_rules() {
    let root = scratch_dir("build_deps").canonicalize().expect("root");
    fs::write(root.join("Cargo.toml"), "[workspace]").expect("workspace");
    for name in ["core", "engine-x", "adapter-x"] {
        fs::create_dir_all(root.join("crates").join(name)).expect("member");
    }
    for (member, section, rule) in [
        (
            "crates/core",
            "[build-dependencies]\nother = '1'",
            "ARCH-01",
        ),
        (
            "crates/engine-x",
            "[build-dependencies]\nalias={path='../adapter-x',package='demo-adapter-x'}",
            "ARCH-02",
        ),
        (
            "crates/adapter-x",
            "[target.'cfg(windows)'.build-dependencies]\nalias={path='../engine-x',package='demo-engine-x'}",
            "ARCH-04",
        ),
    ] {
        let path = root.join(member);
        fs::write(
            path.join("Cargo.toml"),
            format!("{SAMPLE_PACKAGE}{section}"),
        )
        .expect("manifest");
        let err = manifest::check_edges(&root, &path, &toml::Table::new())
            .expect_err("invalid build edge");
        assert_eq!(err.rule_id(), rule, "{member}");
    }
    let engine = root.join("crates/engine-x");
    fs::write(
        engine.join("Cargo.toml"),
        format!(
            "{SAMPLE_PACKAGE}[build-dependencies]\ntrusted-core={{path='../core',package='demo-core'}}"
        ),
    )
    .expect("manifest");
    let edges = manifest::check_edges(&root, &engine, &toml::Table::new())
        .expect("allowed build dependency");
    assert!(
        edges.is_empty(),
        "build dependencies never establish production use"
    );
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn needle_unknown_crate_layer_rejected() {
    let root = scratch_dir("unknown_layer");
    let path = root.join("crates/ledger");
    fs::create_dir_all(&path).expect("crate dir");
    let err = manifest::check_member_skeleton("crates", &path, "ledger")
        .expect_err("unknown layer must fail");
    assert_eq!(err.rule_id(), "ARCH-07");
    fs::create_dir_all(path.join("src")).expect("src");
    fs::write(path.join("src/config.rs"), "").expect("config");
    manifest::check_member_skeleton("crates", &root.join("crates/core"), "core")
        .expect("known layer");
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn needle_no_std_lock_requires_real_attribute() {
    for accepted in [
        "#![cfg_attr(not(test), no_std)]\n",
        "#![cfg_attr( not( test ), no_std )]\n//! docs\npub fn f() {}\n",
    ] {
        assert!(manifest::no_std_lock(accepted), "{accepted}");
    }
    for rejected in [
        "// #![cfg_attr(not(test), no_std)]\n",
        "const LOCK: &str = \"#![cfg_attr(not(test), no_std)]\";\n",
        "#![no_std]\n",
        "#![cfg_attr(test, no_std)]\n",
        "#![cfg_attr(not(test), no_std, other)]\n",
    ] {
        assert!(!manifest::no_std_lock(rejected), "{rejected}");
    }
}

#[test]
fn needle_features_confined_outside_synchronous_layers() {
    let root = scratch_dir("feature_layers").canonicalize().expect("root");
    fs::write(root.join("Cargo.toml"), "[workspace]").expect("workspace");
    for name in ["core", "ports", "engine-x", "adapter-x"] {
        fs::create_dir_all(root.join("crates").join(name)).expect("member");
    }
    for member in ["crates/core", "crates/ports", "crates/engine-x"] {
        let path = root.join(member);
        fs::write(
            path.join("Cargo.toml"),
            format!("{SAMPLE_PACKAGE}[features]\nsim = []\n"),
        )
        .expect("manifest");
        let err = manifest::check_edges(&root, &path, &toml::Table::new())
            .expect_err("features in L0/L1/L2b");
        assert_eq!(err.rule_id(), "ARCH-09", "{member}");
    }
    let adapter = root.join("crates/adapter-x");
    fs::write(
        adapter.join("Cargo.toml"),
        format!("{SAMPLE_PACKAGE}[features]\ndefault = []\n"),
    )
    .expect("manifest");
    manifest::check_edges(&root, &adapter, &toml::Table::new())
        .expect("adapter selection may use features");
    fs::remove_dir_all(root).expect("cleanup");
}

#[test]
fn needle_workspace_hack_and_proc_macro_rejected() {
    let root = scratch_dir("workspace_hack").canonicalize().expect("root");
    fs::write(root.join("Cargo.toml"), "[workspace]").expect("workspace");
    fs::create_dir_all(root.join("crates/engine-x")).expect("engine");
    let engine = root.join("crates/engine-x");
    fs::write(
        engine.join("Cargo.toml"),
        format!("{SAMPLE_PACKAGE}[dependencies]\nworkspace-hack = '1'\n"),
    )
    .expect("manifest");
    let err = manifest::check_edges(&root, &engine, &toml::Table::new())
        .expect_err("workspace-hack dependency");
    assert_eq!(err.rule_id(), "ARCH-09");
    for library in [
        "[lib]\nproc-macro = true\n",
        "[lib]\ncrate-type = [\"rlib\", \"proc-macro\"]\n",
    ] {
        fs::write(
            engine.join("Cargo.toml"),
            format!("{SAMPLE_PACKAGE}{library}"),
        )
        .expect("manifest");
        let err = manifest::check_edges(&root, &engine, &toml::Table::new())
            .expect_err("proc-macro crate in L0/L1/L2b");
        assert_eq!(err.rule_id(), "SAFE-13");
    }
    let err = manifest::check_member_skeleton(
        "crates",
        &root.join("crates/workspace-hack"),
        "workspace-hack",
    )
    .expect_err("workspace-hack crate");
    assert_eq!(err.rule_id(), "ARCH-09");
    fs::remove_dir_all(root).expect("cleanup");
}
