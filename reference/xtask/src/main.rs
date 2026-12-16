//! Zero-dependency (`std`-only) workspace gate runner enforcing `CONSTITUTION.md` v1.7.

mod gate;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// Pinned `CONSTITUTION.md` version enforced by this gate (`[CHAR-03]`).
pub const CONSTITUTION_VERSION: &str = "1.7";

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("arch-gate") => gate::run_all(&root),
        Some("quick") => run_quick(&root),
        Some("verify") => run_verify(&root),
        Some("ci") => run_ci(&root),
        _ => Err(String::from(
            "usage: cargo xtask <arch-gate|quick|verify|ci>",
        )),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            let mut err = io::stderr().lock();
            if writeln!(
                err,
                "xtask failed (constitution v{CONSTITUTION_VERSION}): {msg}"
            )
            .is_err()
            {
                // Stderr closed.
            }
            ExitCode::FAILURE
        }
    }
}

fn workspace_root() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map_or(manifest_dir.clone(), PathBuf::from)
}

fn run_quick(root: &Path) -> Result<(), String> {
    run_cmd(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root)?;
    run_cmd(
        root,
        "cargo",
        &[
            "clippy",
            "--locked",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_cmd(root, "cargo", &["test", "--locked", "--workspace"])?;
    Ok(())
}

fn run_verify(root: &Path) -> Result<(), String> {
    run_cmd(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root)?;
    run_cmd(
        root,
        "cargo",
        &[
            "clippy",
            "--locked",
            "-p",
            "demo-ctl",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_cmd(
        root,
        "cargo",
        &[
            "clippy",
            "--locked",
            "-p",
            "xtask",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run_cmd(
        root,
        "cargo",
        &[
            "doc",
            "--locked",
            "--workspace",
            "--no-deps",
            "--document-private-items",
        ],
    )?;
    run_cmd(root, "cargo", &["test", "--locked", "--workspace", "--doc"])?;
    run_cmd(
        root,
        "cargo",
        &["nextest", "run", "--locked", "--workspace"],
    )?;
    run_cmd(
        root,
        "cargo",
        &["deny", "--offline", "--exclude-dev", "check", "bans"],
    )?;
    run_cmd(
        root,
        "cargo",
        &["deny", "--offline", "check", "licenses", "sources"],
    )?;
    run_cmd(root, "cargo-machete", &["."])?;
    Ok(())
}

fn run_ci(root: &Path) -> Result<(), String> {
    run_verify(root)?;
    run_cmd(
        root,
        "cargo",
        &["build", "--locked", "--release", "-p", "demo-ctl"],
    )?;
    Ok(())
}

fn run_cmd(root: &Path, program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .current_dir(root)
        .args(args)
        .status()
        .map_err(|err| format!("failed to spawn `{program}`: {err}"))?;
    if !status.success() {
        return Err(format!(
            "command `{program} {}` exited with {status}",
            args.join(" ")
        ));
    }
    Ok(())
}
