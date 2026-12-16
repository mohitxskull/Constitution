//! Minimal build metadata script for `demo-ctl` (`[ARCH-06]`, `[CLI-05]`).

use std::process::Command;

#[expect(
    clippy::disallowed_methods,
    reason = "Cargo injects TARGET into build scripts via environment variables"
)]
fn main() {
    println!("cargo::rerun-if-changed=../../.git/HEAD");
    println!("cargo::rerun-if-changed=build.rs");

    let git_sha = run_tool("git", &["rev-parse", "--short=12", "HEAD"])
        .unwrap_or_else(|| String::from("unknown"));
    let rustc_version =
        run_tool("rustc", &["--version"]).unwrap_or_else(|| String::from("rustc unknown"));
    let target = match std::env::var("TARGET") {
        Ok(value) => value,
        Err(_) => String::from("unknown-target"),
    };

    println!("cargo::rustc-env=BUILD_GIT_SHA={git_sha}");
    println!("cargo::rustc-env=BUILD_TARGET={target}");
    println!("cargo::rustc-env=BUILD_RUSTC_VERSION={rustc_version}");
}

fn run_tool(program: &str, args: &[&str]) -> Option<String> {
    let output = match Command::new(program).args(args).output() {
        Ok(output) if output.status.success() => output,
        Ok(_) | Err(_) => return None,
    };
    let Ok(text) = String::from_utf8(output.stdout) else {
        return None;
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(String::from(trimmed))
    }
}
