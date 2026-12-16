//! Workspace manifest, DAG isolation, orphan-library, and layer-skeleton checks (`[ARCH-01]`–`[ARCH-08]`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::error::Error;

/// Verify DAG sibling isolation, `L0`/`L1`/`L2b`/`xtask` deps, orphan libs, skeletons, and metadata.
pub fn check_dag_and_manifests(root: &Path) -> Result<(), Error> {
    check_empty_deps(&root.join("crates/core/Cargo.toml"), "ARCH-01")?;
    check_empty_deps(&root.join("xtask/Cargo.toml"), "ARCH-06")?;
    let _xtask_manifest = check_member_manifest(&root.join("xtask/Cargo.toml"))?;

    let core_lib = fs::read_to_string(root.join("crates/core/src/lib.rs")).map_err(|err| {
        Error::gate(
            "ARCH-01",
            format!("read core lib.rs failed: {err}"),
            "create crates/core/src/lib.rs",
        )
    })?;
    if !core_lib.contains("#![cfg_attr(not(test), no_std)]") {
        return Err(Error::gate(
            "ARCH-01",
            "L0 core must declare `#![cfg_attr(not(test), no_std)]`",
            "add `#![cfg_attr(not(test), no_std)]` to crates/core/src/lib.rs",
        ));
    }

    let mut crate_packages: BTreeMap<String, String> = BTreeMap::new();
    let mut all_manifests: Vec<(String, String)> = Vec::new();
    check_crates_dir(root, &mut crate_packages, &mut all_manifests)?;
    check_bins_dir(root, &mut all_manifests)?;
    check_orphan_libraries(&crate_packages, &all_manifests)?;
    Ok(())
}

fn check_crates_dir(
    root: &Path,
    crate_packages: &mut BTreeMap<String, String>,
    all_manifests: &mut Vec<(String, String)>,
) -> Result<(), Error> {
    let crates_dir = root.join("crates");
    for entry in fs::read_dir(&crates_dir).map_err(|err| {
        Error::gate(
            "ARCH-06",
            format!("read crates/ failed: {err}"),
            "ensure crates/ exists",
        )
    })? {
        let entry = entry.map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("crates/ entry error: {err}"),
                "check permissions",
            )
        })?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let dir_name = entry.file_name().to_string_lossy().into_owned();
        let manifest_path = path.join("Cargo.toml");
        let content = check_member_manifest(&manifest_path)?;
        let package_name = extract_package_name(&content, &manifest_path)?;
        let runtime_deps = extract_runtime_deps(&content);
        check_layer_rules(&dir_name, &path, &manifest_path, &runtime_deps)?;
        crate_packages.insert(dir_name, package_name.clone());
        all_manifests.push((package_name, content));
    }
    Ok(())
}

fn check_layer_rules(
    dir_name: &str,
    path: &Path,
    manifest_path: &Path,
    runtime_deps: &[String],
) -> Result<(), Error> {
    if dir_name == "ports" {
        for dep in runtime_deps {
            if !dep.ends_with("-core") {
                return Err(Error::gate(
                    "ARCH-02",
                    format!(
                        "L1 ports `{}` depends on disallowed crate `{dep}`",
                        manifest_path.display()
                    ),
                    "L1 ports may depend only on L0 core",
                ));
            }
        }
    }
    if dir_name.starts_with("engine-") {
        check_layer_skeleton(
            path,
            &[
                "config.rs",
                "state.rs",
                "step.rs",
                "interlock.rs",
                "reconcile.rs",
                "error.rs",
            ],
        )?;
        for dep in runtime_deps {
            if !dep.ends_with("-core") && !dep.ends_with("-ports") {
                return Err(Error::gate(
                    "ARCH-02",
                    format!(
                        "L2b engine `{}` depends on disallowed crate `{dep}`",
                        manifest_path.display()
                    ),
                    "L2b engines may depend only on L0 core and L1 ports (zero adapters/proc-macros/async)",
                ));
            }
        }
    }
    if dir_name.starts_with("adapter-") {
        check_layer_skeleton(path, &["config.rs", "codec.rs", "driver.rs", "error.rs"])?;
        for dep in runtime_deps {
            if dep.contains("engine-") {
                return Err(Error::gate(
                    "ARCH-04",
                    format!(
                        "L2a adapter `{}` depends on engine `{dep}`",
                        manifest_path.display()
                    ),
                    "adapters and engines are strict siblings; communicate via L1 ports",
                ));
            }
        }
    }
    Ok(())
}

fn check_bins_dir(root: &Path, all_manifests: &mut Vec<(String, String)>) -> Result<(), Error> {
    let bins_dir = root.join("bins");
    if !bins_dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(&bins_dir).map_err(|err| {
        Error::gate(
            "ARCH-06",
            format!("read bins/ failed: {err}"),
            "check bins/ directory",
        )
    })? {
        let entry = entry.map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("bins/ entry error: {err}"),
                "check bins/ permissions",
            )
        })?;
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        check_layer_skeleton(
            &path,
            &["main.rs", "cli.rs", "config.rs", "run.rs", "output.rs"],
        )?;
        let manifest_path = path.join("Cargo.toml");
        let content = check_member_manifest(&manifest_path)?;
        let package_name = extract_package_name(&content, &manifest_path)?;
        all_manifests.push((package_name, content));
    }
    Ok(())
}

fn check_layer_skeleton(crate_dir: &Path, required_files: &[&str]) -> Result<(), Error> {
    let src_dir = crate_dir.join("src");
    for file in required_files {
        if !src_dir.join(file).exists() {
            return Err(Error::gate(
                "ARCH-07",
                format!(
                    "`{}` is missing mandatory skeleton file `src/{file}`",
                    crate_dir.display()
                ),
                format!(
                    "create `{}/src/{file}` per §1.2 layer anatomy",
                    crate_dir.display()
                ),
            ));
        }
    }
    Ok(())
}

fn check_orphan_libraries(
    crate_packages: &BTreeMap<String, String>,
    all_manifests: &[(String, String)],
) -> Result<(), Error> {
    for (dir_name, package_name) in crate_packages {
        if dir_name == "test-support" {
            continue;
        }
        let has_dependent = all_manifests.iter().any(|(other_pkg, content)| {
            other_pkg != package_name && content.contains(package_name.as_str())
        });
        if !has_dependent {
            return Err(Error::gate(
                "ARCH-05",
                format!(
                    "library crate `{package_name}` (`crates/{dir_name}`) has zero workspace dependents"
                ),
                "wire the crate into a binary/consumer or delete the orphan library",
            ));
        }
    }
    Ok(())
}

/// Verify a member `Cargo.toml` defines `description = "..."` and `readme = false` (`[ARCH-08]`).
pub fn check_member_manifest(manifest: &Path) -> Result<String, Error> {
    let content = fs::read_to_string(manifest).map_err(|err| {
        Error::gate(
            "ARCH-08",
            format!("read {} failed: {err}", manifest.display()),
            "ensure Cargo.toml exists",
        )
    })?;
    let has_desc = content
        .lines()
        .any(|line| line.trim().starts_with("description = \"") && line.trim().len() > 16);
    if !has_desc {
        return Err(Error::gate(
            "ARCH-08",
            format!(
                "`{}` is missing a non-empty `description = \"...\"`",
                manifest.display()
            ),
            "add a concise one-line `description` to `[package]`",
        ));
    }
    if !content.contains("readme = false") {
        return Err(Error::gate(
            "ARCH-08",
            format!("`{}` must set `readme = false`", manifest.display()),
            "add `readme = false` to `[package]` (subcrate README.md files are forbidden)",
        ));
    }
    Ok(content)
}

fn check_empty_deps(cargo_toml: &Path, rule_id: &'static str) -> Result<(), Error> {
    let content = fs::read_to_string(cargo_toml).map_err(|err| {
        Error::gate(
            rule_id,
            format!("read {} failed: {err}", cargo_toml.display()),
            "ensure manifest exists",
        )
    })?;
    let deps = extract_runtime_deps(&content);
    if let Some(first) = deps.first() {
        return Err(Error::gate(
            rule_id,
            format!(
                "`{}` must have an empty `[dependencies]` table; found `{first}`",
                cargo_toml.display()
            ),
            "remove all runtime dependencies from `[dependencies]`",
        ));
    }
    Ok(())
}

fn extract_package_name(content: &str, manifest: &Path) -> Result<String, Error> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("name = \"")
            && let Some(name) = rest.strip_suffix('"')
        {
            return Ok(name.to_owned());
        }
    }
    Err(Error::gate(
        "ARCH-08",
        format!("`{}` is missing `package.name`", manifest.display()),
        "declare `name = \"...\"` in `[package]`",
    ))
}

fn extract_runtime_deps(content: &str) -> Vec<String> {
    let mut deps = Vec::new();
    let mut in_deps = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_deps = trimmed == "[dependencies]";
            continue;
        }
        if in_deps && !trimmed.is_empty() && !trimmed.starts_with('#') {
            let key = trimmed.split(['=', '.', ' ']).next().unwrap_or("").trim();
            if !key.is_empty() {
                deps.push(key.to_owned());
            }
        }
    }
    deps
}
