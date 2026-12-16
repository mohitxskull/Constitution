//! Workspace gate runner enforcing `CONSTITUTION.md` v1.9.

mod assurance;
mod error;
mod gate;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::error::{Error, ErrorKind};

/// Pinned `CONSTITUTION.md` version enforced by this gate (`[CHAR-03]`).
pub const CONSTITUTION_VERSION: &str = "1.9";

fn main() -> ExitCode {
    let task = std::env::args().nth(1);
    let root = workspace_root();
    let result = match task.as_deref() {
        Some("arch-gate") => gate::run_all(&root, CONSTITUTION_VERSION),
        Some("quick") => run_quick(&root),
        Some("verify") => run_verify(&root),
        Some("semantic") => assurance::run(&root),
        Some("proofs") => run_proofs(&root),
        Some("mutants") => run_mutants(&root),
        Some("fuzz") => run_fuzz(&root),
        Some("ci") => run_ci(&root),
        _ => Err(Error::new(
            ErrorKind::Usage,
            "DX-01",
            "unknown or missing xtask subcommand",
            "run `cargo xtask <arch-gate|quick|verify|semantic|proofs|mutants|fuzz|ci>`",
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
    run_command(
        root,
        "cargo",
        &["deny", "--offline", "check", "licenses", "sources"],
    )?;
    run_command(root, "cargo-machete", &["."])?;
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

fn run_fuzz(root: &Path) -> Result<(), Error> {
    let seeds = root.join("fuzz/seeds/decode_frame");
    let corpus = root.join("target/fuzz-corpus/decode_frame");
    std::fs::create_dir_all(&corpus).map_err(|err| fuzz_error(&corpus, &err))?;
    for entry in std::fs::read_dir(&seeds).map_err(|err| fuzz_error(&seeds, &err))? {
        let entry = entry.map_err(|err| fuzz_error(&seeds, &err))?;
        std::fs::copy(entry.path(), corpus.join(entry.file_name()))
            .map_err(|err| fuzz_error(&corpus, &err))?;
    }
    let corpus = corpus.to_str().ok_or_else(|| {
        fuzz_error(
            &corpus,
            &std::io::Error::from(std::io::ErrorKind::InvalidData),
        )
    })?;
    run_command(
        root,
        "cargo",
        &[
            "+nightly",
            "fuzz",
            "run",
            "decode_frame",
            corpus,
            "--",
            "-runs=2000",
        ],
    )
}

fn run_ci(root: &Path) -> Result<(), Error> {
    run_verify(root)?;
    assurance::run(root)?;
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
    )?;
    run_fuzz(root)?;
    run_command(
        root,
        "cargo",
        &[
            "build",
            "--locked",
            "--offline",
            "--release",
            "-p",
            "demo-ctl",
        ],
    )?;
    Ok(())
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
