//! Zero-dependency (`std`-only) workspace gate runner enforcing `CONSTITUTION.md` v1.5.

mod gate;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

/// Pinned `CONSTITUTION.md` version enforced by this gate (`[CHAR-03]`).
pub const CONSTITUTION_VERSION: &str = "1.5";

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("arch-gate") => gate::run_all(&root),
        Some("quick") => run_quick(&root),
        Some("verify") => run_verify(&root),
        _ => Err(String::from("usage: cargo xtask <arch-gate|quick|verify>")),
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

fn run_quick(root: &PathBuf) -> Result<(), String> {
    run_cmd(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root)?;
    run_cmd(
        root,
        "cargo",
        &["clippy", "--all-targets", "--", "-D", "warnings"],
    )?;
    run_cmd(root, "cargo", &["test", "--workspace"])?;
    Ok(())
}

fn run_verify(root: &PathBuf) -> Result<(), String> {
    run_cmd(root, "cargo", &["fmt", "--all", "--", "--check"])?;
    gate::run_all(root)?;
    run_cmd(
        root,
        "cargo",
        &[
            "clippy",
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
            "--workspace",
            "--no-deps",
            "--document-private-items",
        ],
    )?;
    run_cmd(root, "cargo", &["test", "--workspace", "--doc"])?;
    run_cmd(root, "cargo", &["nextest", "run", "--workspace"])?;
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

fn run_cmd(root: &PathBuf, program: &str, args: &[&str]) -> Result<(), String> {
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
