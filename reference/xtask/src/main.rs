//! Workspace gate runner enforcing `CONSTITUTION.md` v4.0.

mod assurance;
mod conformance;
mod error;
mod foundation;
mod gate;
mod hardening;
mod native;
mod release;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicU64, Ordering};

use cargo_metadata::{Metadata, MetadataCommand};

use crate::error::{Error, ErrorKind};

/// Pinned `CONSTITUTION.md` version enforced by this gate (`[CHAR-03]`).
pub const CONSTITUTION_VERSION: &str = "4.0";

/// Diagnostics dropped because the terminal sink was already closed (passive telemetry).
static DROPPED_DIAGNOSTICS: AtomicU64 = AtomicU64::new(0);

fn record_closed_sink() {
    DROPPED_DIAGNOSTICS.fetch_add(1, Ordering::SeqCst);
}

fn main() -> ExitCode {
    let mut arguments = std::env::args().skip(1);
    let task = arguments.next();
    let rest: Vec<String> = arguments.collect();
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("arch-gate") => gate::run_all(&root, CONSTITUTION_VERSION),
        Some("conformance") => conformance::run(&root),
        Some("quick") => run_quick(&root),
        Some("verify") => run_verify(&root),
        Some("semantic") => assurance::run(&root),
        Some("proofs") => run_proofs(&root),
        Some("mutants") => run_mutants(&root),
        Some("fuzz") => run_fuzz(&root, false),
        Some("fuzz-long") => run_fuzz(&root, true),
        Some("nightly") => run_nightly(&root),
        Some("public-api") => release::api::check(&root),
        Some("coverage") => run_coverage(&root),
        Some("reproducible") => run_reproducible(&root),
        Some("release-manifest") => release::run(&root),
        Some("release-sign") => release::sign(&rest),
        Some("release-verify") => release::verify(&rest),
        Some("new") => foundation::run(&root, &rest),
        Some("ci") => run_ci(&root),
        _ => Err(Error::new(
            ErrorKind::Usage,
            "DX-01",
            "unknown or missing xtask subcommand",
            "run `cargo xtask <arch-gate|conformance|quick|verify|semantic|proofs|mutants|fuzz|fuzz-long|public-api|coverage|reproducible|release-manifest|release-sign|release-verify|new|nightly|ci>`",
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            let mut stderr_handle = io::stderr().lock();
            if writeln!(
                stderr_handle,
                "xtask failed (constitution v{CONSTITUTION_VERSION}, {:?}): {err}",
                err.kind()
            )
            .is_err()
            {
                record_closed_sink();
            }
            ExitCode::FAILURE
        }
    }
}

pub(crate) fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or(manifest_dir.clone(), PathBuf::from)
}

fn run_quick(root: &Path) -> Result<(), Error> {
    run_command(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root, CONSTITUTION_VERSION)?;
    run_command(
        root,
        "cargo",
        &[
            "clippy",
            "--locked",
            "--offline",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_command(
        root,
        "cargo",
        &["test", "--locked", "--offline", "--workspace"],
    )?;
    Ok(())
}

fn run_verify(root: &Path) -> Result<(), Error> {
    run_command(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root, CONSTITUTION_VERSION)?;
    native::run(root)?;
    run_command(
        root,
        "cargo",
        &[
            "clippy",
            "--locked",
            "--offline",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_command(
        root,
        "cargo",
        &[
            "doc",
            "--locked",
            "--offline",
            "--workspace",
            "--no-deps",
            "--document-private-items",
        ],
    )?;
    run_command(
        root,
        "cargo",
        &["test", "--locked", "--offline", "--workspace", "--doc"],
    )?;
    run_command(
        root,
        "cargo",
        &["nextest", "run", "--locked", "--offline", "--workspace"],
    )?;
    run_command(
        root,
        "cargo",
        &["deny", "--offline", "--exclude-dev", "check", "bans"],
    )?;
    run_command(root, "cargo", &["deny", "--offline", "check", "advisories"])?;
    run_command(
        root,
        "cargo",
        &["deny", "--offline", "check", "licenses", "sources"],
    )?;
    run_command(root, "cargo-machete", &["."])?;
    run_command(root, "cargo", &["vet", "--locked"])?;
    Ok(())
}

fn run_proofs(root: &Path) -> Result<(), Error> {
    run_command(root, "cargo", &["kani", "-p", "demo-core"])
}

fn run_mutants(root: &Path) -> Result<(), Error> {
    run_command(root, "cargo", &["mutants", "-p", "demo-core"])
}

fn fuzz_error(path: &Path, err: &std::io::Error) -> Error {
    Error::new(
        ErrorKind::CommandFailed,
        "VER-05",
        format!("{}: {err}", path.display()),
        "check the committed fuzz seeds and a writable target directory",
    )
}

fn fuzz_corpus(root: &Path) -> Result<String, Error> {
    let seeds = root.join("fuzz/seeds/decode_frame");
    let corpus = root.join("target/fuzz-corpus/decode_frame");
    std::fs::create_dir_all(&corpus).map_err(|err| fuzz_error(&corpus, &err))?;
    for entry in std::fs::read_dir(&seeds).map_err(|err| fuzz_error(&seeds, &err))? {
        let entry = entry.map_err(|err| fuzz_error(&seeds, &err))?;
        std::fs::copy(entry.path(), corpus.join(entry.file_name()))
            .map_err(|err| fuzz_error(&corpus, &err))?;
    }
    corpus.to_str().map(str::to_owned).ok_or_else(|| {
        fuzz_error(
            &corpus,
            &std::io::Error::from(std::io::ErrorKind::InvalidData),
        )
    })
}

fn run_fuzz(root: &Path, sustained: bool) -> Result<(), Error> {
    let corpus = fuzz_corpus(root)?;
    let budget = if sustained {
        "-max_total_time=120"
    } else {
        "-runs=2000"
    };
    run_command(
        root,
        "cargo",
        &[
            "+nightly",
            "fuzz",
            "run",
            "decode_frame",
            &corpus,
            "--",
            budget,
        ],
    )
}

fn run_coverage(root: &Path) -> Result<(), Error> {
    run_command(
        root,
        "cargo",
        &[
            "llvm-cov",
            "-p",
            "demo-core",
            "-p",
            "demo-ports",
            "-p",
            "demo-engine-control",
            "-p",
            "demo-adapter-memory",
            "-p",
            "demo-adapter-sqlite",
            "-p",
            "test-support",
            "--fail-under-lines",
            "85",
            "--summary-only",
        ],
    )
}

fn run_miri(root: &Path) -> Result<(), Error> {
    run_command(
        root,
        "cargo",
        &[
            "+nightly",
            "miri",
            "test",
            "--locked",
            "--offline",
            "-p",
            "demo-core",
            "--lib",
        ],
    )?;
    run_command(
        root,
        "cargo",
        &[
            "+nightly",
            "miri",
            "test",
            "--locked",
            "--offline",
            "-p",
            "demo-engine-control",
        ],
    )
}

fn reproducible_error(detail: impl Into<String>) -> Error {
    Error::new(
        ErrorKind::CommandFailed,
        "BLD-05",
        detail,
        "keep the release build offline, locked and path-remapped",
    )
}

/// Resolve the locked offline workspace graph without reading the environment.
fn workspace_metadata(root: &Path) -> Result<Metadata, Error> {
    MetadataCommand::new()
        .current_dir(root)
        .other_options(vec!["--offline".to_owned(), "--locked".to_owned()])
        .exec()
        .map_err(|err| reproducible_error(format!("cargo metadata failed: {err}")))
}

/// Derive the Cargo home from resolved registry package paths without reading the environment.
fn cargo_home(metadata: &Metadata) -> Result<PathBuf, Error> {
    for package in &metadata.packages {
        if package.source.is_none() {
            continue;
        }
        let mut prefix = PathBuf::new();
        for component in package.manifest_path.as_std_path().components() {
            if component.as_os_str() == "registry" {
                return Ok(prefix);
            }
            prefix.push(component);
        }
    }
    Err(reproducible_error(
        "cannot derive Cargo home from the resolved registry graph",
    ))
}

fn run_reproducible(root: &Path) -> Result<(), Error> {
    release::require_clean(root)?;
    let metadata = workspace_metadata(root)?;
    let epoch = Command::new("git")
        .current_dir(root)
        .args(["show", "-s", "--format=%ct", "HEAD"])
        .output()
        .map_err(|err| reproducible_error(format!("cannot read commit time: {err}")))?;
    if !epoch.status.success() {
        return Err(reproducible_error("git cannot resolve HEAD"));
    }
    let epoch = String::from_utf8_lossy(&epoch.stdout).trim().to_owned();
    let source = root.to_str().unwrap_or(".");
    let registry_home = cargo_home(&metadata)?;
    let binaries = release::binaries(&metadata);
    if binaries.is_empty() {
        return Err(reproducible_error("no workspace binaries to reproduce"));
    }
    for (package, executables) in &binaries {
        let mut digests = Vec::new();
        for target in ["target/reproducible-a", "target/reproducible-b"] {
            let target_dir = root.join(target);
            let remap_target = format!("--remap-path-prefix={}=/target", target_dir.display());
            let remap_source = format!("--remap-path-prefix={source}=/constitution");
            let remap_registry = format!("--remap-path-prefix={}=/cargo", registry_home.display());
            let flags =
                format!("-C link-arg=-fuse-ld=mold {remap_source} {remap_registry} {remap_target}");
            let status = Command::new("cargo")
                .current_dir(root)
                .env("CARGO_NET_OFFLINE", "true")
                .env("CARGO_INCREMENTAL", "0")
                .env("CARGO_TARGET_DIR", &target_dir)
                .env("SOURCE_DATE_EPOCH", &epoch)
                .env("RUSTFLAGS", flags)
                .args(["build", "--locked", "--offline", "--release", "-p", package])
                .status()
                .map_err(|err| reproducible_error(format!("cannot spawn cargo: {err}")))?;
            if !status.success() {
                return Err(reproducible_error(format!(
                    "release build of {package} in {} failed with {status}",
                    target_dir.display()
                )));
            }
            let mut produced = Vec::new();
            for executable in executables {
                let binary = target_dir.join(format!("release/{executable}"));
                produced.push(std::fs::read(&binary).map_err(|err| {
                    reproducible_error(format!("read {}: {err}", binary.display()))
                })?);
            }
            digests.push(produced);
        }
        if digests.first() != digests.get(1) {
            return Err(reproducible_error(format!(
                "{package} differs across independent target directories"
            )));
        }
    }
    Ok(())
}

fn run_ci(root: &Path) -> Result<(), Error> {
    run_verify(root)?;
    assurance::run(root)?;
    run_miri(root)?;
    release::api::check(root)?;
    run_coverage(root)?;
    run_fuzz(root, false)?;
    let metadata = workspace_metadata(root)?;
    let binaries = release::binaries(&metadata);
    let mut build = vec!["build", "--locked", "--offline", "--release"];
    for package in binaries.keys() {
        build.push("-p");
        build.push(package);
    }
    run_command(root, "cargo", &build)?;
    Ok(())
}

fn run_nightly(root: &Path) -> Result<(), Error> {
    run_verify(root)?;
    assurance::run(root)?;
    run_miri(root)?;
    hardening::run_careful(root)?;
    hardening::run_sanitizer(root)?;
    run_proofs(root)?;
    release::api::check(root)?;
    run_coverage(root)?;
    run_reproducible(root)?;
    run_fuzz(root, true)?;
    run_command(
        root,
        "cargo",
        &[
            "hack",
            "--workspace",
            "--feature-powerset",
            "check",
            "--locked",
            "--offline",
            "--all-targets",
        ],
    )?;
    run_command(root, "cargo", &["audit", "--no-fetch"])?;
    run_mutants(root)
}

fn run_command(root: &Path, program: &str, args: &[&str]) -> Result<(), Error> {
    // Verification must compare committed compiler diagnostics even in a shell set up
    // to regenerate snapshots.
    let status = Command::new(program)
        .env_remove("TRYBUILD")
        .env_remove("DEMO_SQL_CRASH_POINT")
        .env("CARGO_NET_OFFLINE", "true")
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|err| {
            Error::new(
                ErrorKind::CommandFailed,
                "LINT-04",
                format!("failed to spawn `{program}`: {err}"),
                format!("ensure `{program}` is installed in the provisioned toolchain"),
            )
        })?;
    if !status.success() {
        return Err(Error::new(
            ErrorKind::CommandFailed,
            "LINT-04",
            format!(
                "command `{program} {}` exited with {status}",
                args.join(" ")
            ),
            "inspect command diagnostics above and fix before committing",
        ));
    }
    Ok(())
}
