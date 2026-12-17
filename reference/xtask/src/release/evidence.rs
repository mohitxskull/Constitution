//! Evidence collection for the release manifest (`[GOV-04]`).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use cargo_metadata::{Metadata, MetadataCommand};
use serde_json::{Value, json};

use super::error::{invalid, tool_failure};
use crate::error::Error;

/// Manifest schema revision; bump when the evidence shape changes.
const SCHEMA_VERSION: u64 = 1;

/// Tools whose versions the existing lanes already pin.
const TOOLS: &[(&str, &str, &[&str])] = &[
    ("cargo", "cargo", &["-V"]),
    ("cargo-dylint", "cargo", &["dylint", "--version"]),
    ("sqlite3", "sqlite3", &["--version"]),
    ("tokei", "tokei", &["--version"]),
];

/// Resolve the locked offline workspace graph.
pub(super) fn metadata(root: &Path) -> Result<Metadata, Error> {
    MetadataCommand::new()
        .current_dir(root)
        .other_options(vec!["--offline".to_owned(), "--locked".to_owned()])
        .exec()
        .map_err(|err| {
            tool_failure(
                format!("cargo metadata failed: {err}"),
                "run inside the locked offline workspace",
            )
        })
}

/// Workspace packages that produce binaries, mapped to their sorted executable target names.
///
/// Discovery comes from Cargo metadata so a new deployment role is attested automatically
/// instead of being silently omitted by a hand-maintained array.
pub(crate) fn binaries(metadata: &Metadata) -> BTreeMap<String, Vec<String>> {
    let mut binaries = BTreeMap::new();
    for package in metadata.workspace_packages() {
        let mut targets: Vec<String> = package
            .targets
            .iter()
            .filter(|target| target.kind.contains(&cargo_metadata::TargetKind::Bin))
            .map(|target| target.name.clone())
            .collect();
        targets.sort();
        if !targets.is_empty() {
            binaries.insert(package.name.to_string(), targets);
        }
    }
    binaries
}

/// Reject a checkout with uncommitted or untracked files before attesting evidence.
pub(crate) fn require_clean(root: &Path) -> Result<(), Error> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()
        .map_err(|err| {
            tool_failure(
                format!("cannot run git status: {err}"),
                "run from a Git checkout",
            )
        })?;
    if !output.status.success() {
        return Err(tool_failure("git status failed", "run from a Git checkout"));
    }
    clean(&String::from_utf8_lossy(&output.stdout))
}

/// Pure dirty-tree decision so tests never depend on the checkout state.
pub(super) fn clean(porcelain: &str) -> Result<(), Error> {
    match porcelain.lines().find(|line| !line.trim().is_empty()) {
        None => Ok(()),
        Some(line) => Err(Error::gate(
            "GOV-04",
            format!("working tree is dirty (`{line}`); evidence would attest uncommitted sources"),
            "commit or stash every change, then regenerate the release evidence",
        )),
    }
}

/// Collect every manifest field from the current workspace state.
pub(super) fn collect(root: &Path, metadata: &Metadata) -> Result<Value, Error> {
    require_clean(root)?;
    let rustc = rustc_vv(root)?;
    let host = host_triple(&rustc)?;
    Ok(json!({
        "schema_version": SCHEMA_VERSION,
        "constitution_version": crate::CONSTITUTION_VERSION,
        "profile": "release",
        "commit": git_head(root)?,
        "host_triple": host,
        "rustc_vv": rustc,
        "features": features(metadata)?,
        "checks": checks(root, metadata)?,
        "tools": tool_versions(root)?,
    }))
}

fn rustc_vv(root: &Path) -> Result<String, Error> {
    let output = Command::new("rustc")
        .current_dir(root)
        .arg("-Vv")
        .output()
        .map_err(|err| {
            tool_failure(
                format!("cannot run rustc -Vv: {err}"),
                "provision the pinned toolchain",
            )
        })?;
    if !output.status.success() {
        return Err(tool_failure(
            "rustc -Vv failed",
            "check the pinned toolchain installation",
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if text.is_empty() {
        return Err(tool_failure(
            "rustc -Vv printed nothing",
            "check the pinned toolchain installation",
        ));
    }
    Ok(text)
}

fn host_triple(rustc_vv: &str) -> Result<String, Error> {
    rustc_vv
        .lines()
        .find_map(|line| line.strip_prefix("host: "))
        .map(str::trim)
        .filter(|host| !host.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| tool_failure("rustc -Vv has no host triple", "check the toolchain"))
}

fn git_head(root: &Path) -> Result<String, Error> {
    let output = Command::new("git")
        .current_dir(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|err| {
            tool_failure(
                format!("cannot run git rev-parse: {err}"),
                "run from a Git checkout",
            )
        })?;
    if !output.status.success() {
        return Err(tool_failure(
            "git cannot resolve HEAD",
            "commit the release candidate before collecting evidence",
        ));
    }
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if commit.is_empty() {
        return Err(tool_failure(
            "git returned an empty HEAD",
            "commit the release candidate before collecting evidence",
        ));
    }
    Ok(commit)
}

fn features(metadata: &Metadata) -> Result<BTreeMap<String, Vec<String>>, Error> {
    let resolve = metadata
        .resolve
        .as_ref()
        .ok_or_else(|| invalid("cargo metadata has no resolved graph"))?;
    let mut features = BTreeMap::new();
    for package_name in binaries(metadata).keys() {
        let package = metadata
            .workspace_packages()
            .into_iter()
            .find(|package| package.name.as_ref() == package_name)
            .ok_or_else(|| {
                invalid(format!(
                    "workspace package `{package_name}` is missing from cargo metadata"
                ))
            })?;
        let node = resolve
            .nodes
            .iter()
            .find(|node| node.id == package.id)
            .ok_or_else(|| {
                invalid(format!(
                    "no resolved feature node for `{}`",
                    package.name.as_ref()
                ))
            })?;
        let mut enabled: Vec<String> = node.features.iter().map(ToString::to_string).collect();
        enabled.sort();
        features.insert(package_name.clone(), enabled);
    }
    if features.is_empty() {
        return Err(invalid("cargo metadata resolved no workspace binaries"));
    }
    Ok(features)
}

fn checks(root: &Path, metadata: &Metadata) -> Result<BTreeMap<String, String>, Error> {
    let mut checks = BTreeMap::new();
    for relative in ["CONSTITUTION.md", "Cargo.lock"] {
        checks.insert(relative.to_owned(), digest(&root.join(relative))?);
    }
    for executable in binaries(metadata).values().flatten() {
        let relative = format!("target/reproducible-a/release/{executable}");
        let path = root.join(&relative);
        if !path.is_file() {
            return Err(tool_failure(
                format!("missing reproducible release binary {}", path.display()),
                "run `cargo xtask reproducible` in this checkout before collecting evidence",
            ));
        }
        checks.insert(relative, digest(&path)?);
    }
    for relative in manifests(root)? {
        let path = root.join(&relative);
        checks.insert(relative, digest(&path)?);
    }
    for relative in artifacts(root)? {
        let path = root.join(&relative);
        checks.insert(relative, digest(&path)?);
    }
    Ok(checks)
}

fn manifests(root: &Path) -> Result<Vec<String>, Error> {
    let mut files = Vec::new();
    walk_files(&root.join("crates"), &mut files)?;
    let mut manifests: Vec<String> = files
        .iter()
        .filter(|path| path.file_name() == Some(OsStr::new("MANIFEST.sha256")))
        .map(|path| relative(root, path))
        .collect::<Result<_, _>>()?;
    manifests.push("fixtures/MANIFEST.sha256".to_owned());
    manifests.sort();
    Ok(manifests)
}

fn artifacts(root: &Path) -> Result<Vec<String>, Error> {
    let mut files = Vec::new();
    walk_files(&root.join("crates"), &mut files)?;
    let mut artifacts: Vec<String> = files
        .iter()
        .filter(|path| is_native_artifact(path))
        .map(|path| relative(root, path))
        .collect::<Result<_, _>>()?;
    artifacts.sort();
    Ok(artifacts)
}

fn is_native_artifact(path: &Path) -> bool {
    path.file_name() != Some(OsStr::new("MANIFEST.sha256"))
        && path
            .components()
            .any(|component| matches!(component.as_os_str().to_str(), Some("migrations" | "sql")))
}

/// Iterative walk so the release lane obeys the zero-recursion rule (`[SAFE-01]`).
fn walk_files(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    if !dir.is_dir() {
        return Ok(());
    }
    let mut pending = vec![dir.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).map_err(|err| {
            tool_failure(
                format!("cannot read {}: {err}", directory.display()),
                "check workspace permissions",
            )
        })? {
            let path = entry
                .map_err(|err| {
                    tool_failure(
                        format!("cannot read entry in {}: {err}", directory.display()),
                        "check workspace permissions",
                    )
                })?
                .path();
            queue(path, &mut pending, files);
        }
    }
    Ok(())
}

fn queue(path: PathBuf, pending: &mut Vec<PathBuf>, files: &mut Vec<PathBuf>) {
    if path.is_dir() {
        pending.push(path);
    } else if path.is_file() {
        files.push(path);
    }
}

fn relative(root: &Path, path: &Path) -> Result<String, Error> {
    let relative = path.strip_prefix(root).map_err(|err| {
        invalid(format!(
            "{} is outside the workspace: {err}",
            path.display()
        ))
    })?;
    relative
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid(format!("non-UTF-8 workspace path {}", relative.display())))
}

pub(super) fn digest(path: &Path) -> Result<String, Error> {
    let output = Command::new("sha256sum")
        .arg(path)
        .output()
        .map_err(|err| {
            tool_failure(
                format!("cannot run sha256sum on {}: {err}", path.display()),
                "provision coreutils sha256sum; never hand-roll crypto ([ARCH-06])",
            )
        })?;
    if !output.status.success() {
        return Err(tool_failure(
            format!(
                "sha256sum failed for {}: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            "check that the artifact exists and is readable",
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let digest = text.split_whitespace().next().unwrap_or_default();
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(tool_failure(
            format!("unexpected sha256sum output for {}", path.display()),
            "use the OS sha256sum implementation",
        ));
    }
    Ok(digest.to_owned())
}

fn tool_versions(root: &Path) -> Result<BTreeMap<String, String>, Error> {
    let mut tools = BTreeMap::new();
    for (name, program, args) in TOOLS {
        tools.insert((*name).to_owned(), tool_version(root, program, args)?);
    }
    Ok(tools)
}

fn tool_version(root: &Path, program: &str, args: &[&str]) -> Result<String, Error> {
    let output = Command::new(program)
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|err| {
            tool_failure(
                format!("cannot run `{program} {}`: {err}", args.join(" ")),
                format!("provision `{program}` in the pinned toolchain"),
            )
        })?;
    if !output.status.success() {
        return Err(tool_failure(
            format!("`{program} {}` failed", args.join(" ")),
            "check the provisioned toolchain",
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().next().unwrap_or_default().trim();
    if line.is_empty() {
        return Err(tool_failure(
            format!("`{program} {}` printed no version", args.join(" ")),
            "check the provisioned toolchain",
        ));
    }
    Ok(line.to_owned())
}
