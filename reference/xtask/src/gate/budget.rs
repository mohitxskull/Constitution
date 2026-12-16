//! Tokei owns Rust line classification. The gate checks report completeness and local budgets.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::Error;

fn violation(detail: impl Into<String>) -> Error {
    Error::gate(
        "BUD-01",
        detail,
        "check Tokei 15 JSON support, file coverage and §3 limits",
    )
}

pub(super) fn check(root: &Path, files: &[PathBuf]) -> Result<(), Error> {
    let version = Command::new("tokei")
        .arg("--version")
        .output()
        .map_err(|err| violation(format!("cannot query Tokei: {err}")))?;
    if !version.status.success()
        || String::from_utf8_lossy(&version.stdout)
            .split_whitespace()
            .nth(1)
            != Some("15.0.0")
    {
        return Err(violation("expected Tokei 15.0.0"));
    }
    let output = Command::new("tokei")
        .current_dir(root)
        .args([
            "--no-ignore",
            "--hidden",
            "-t",
            "Rust",
            "-o",
            "json",
            "crates",
            "bins",
            "xtask",
        ])
        .output()
        .map_err(|err| violation(format!("cannot run Tokei: {err}")))?;
    if !output.status.success() {
        return Err(violation(String::from_utf8_lossy(&output.stderr)));
    }
    let mut counts = reports(&output.stdout)?;
    let mut totals = BTreeMap::<&Path, u64>::new();
    for path in files {
        let relative = path
            .strip_prefix(root)
            .map_err(|err| violation(err.to_string()))?;
        let count = counts
            .remove(relative)
            .ok_or_else(|| violation(format!("missing Tokei report for {}", path.display())))?;
        let limit = ceiling(path, relative);
        if count > limit {
            return Err(violation(format!(
                "{} has {count} SLOC, limit {limit}",
                path.display()
            )));
        }
        let member = path
            .ancestors()
            .find(|dir| dir.join("Cargo.toml").is_file())
            .ok_or_else(|| violation(format!("no package for {}", path.display())))?;
        let total = totals.entry(member).or_default();
        *total = total
            .checked_add(count)
            .ok_or_else(|| violation("SLOC overflow"))?;
        if *total > 12_000 {
            return Err(violation(format!(
                "{} exceeds 12,000 SLOC",
                member.display()
            )));
        }
    }
    if let Some(path) = counts.keys().next() {
        return Err(violation(format!(
            "unexpected Tokei report for {}",
            path.display()
        )));
    }
    Ok(())
}

fn ceiling(path: &Path, relative: &Path) -> u64 {
    if relative.starts_with("bins") && path.ends_with("src/main.rs") {
        50
    } else if path.ends_with("tests.rs")
        || relative
            .components()
            .any(|part| part.as_os_str() == "tests")
    {
        800
    } else if path.ends_with("lib.rs") || path.with_extension("").is_dir() {
        100
    } else {
        500
    }
}

pub(super) fn reports(bytes: &[u8]) -> Result<BTreeMap<PathBuf, u64>, Error> {
    let document: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|err| violation(err.to_string()))?;
    let rust = document
        .get("Rust")
        .ok_or_else(|| violation("no Rust metrics"))?;
    if rust.get("inaccurate").and_then(serde_json::Value::as_bool) != Some(false) {
        return Err(violation("incomplete Rust statistics"));
    }
    let rows = rust
        .get("reports")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| violation("missing file reports"))?;
    let mut counts = BTreeMap::new();
    for row in rows {
        let name = row
            .get("name")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| violation("missing report name"))?;
        let code = row
            .pointer("/stats/code")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| violation("missing code count"))?;
        if counts.insert(PathBuf::from(name), code).is_some() {
            return Err(violation(format!("duplicate report for {name}")));
        }
    }
    Ok(counts)
}

/// Tokei returns file totals. For one inline module count distinct physical lines
/// touched by Rust tokens inside its own braces, excluding synthesized doc attributes.
pub(super) fn inline_lines(braces: &syn::token::Brace) -> Result<usize, Error> {
    use proc_macro2::{TokenStream, TokenTree};
    let source = braces
        .span
        .join()
        .source_text()
        .ok_or_else(|| violation("unavailable inline module span"))?;
    let mut pending = vec![
        source
            .parse::<TokenStream>()
            .map_err(|err| violation(err.to_string()))?,
    ];
    let mut lines = std::collections::BTreeSet::new();
    while let Some(stream) = pending.pop() {
        for token in stream {
            let span = token.span();
            if span
                .source_text()
                .is_some_and(|text| text.starts_with("//") || text.starts_with("/*"))
            {
                continue;
            }
            if let TokenTree::Group(group) = token {
                lines.insert(group.span_open().start().line);
                lines.insert(group.span_close().end().line);
                pending.push(group.stream());
            } else {
                lines.extend(span.start().line..=span.end().line);
            }
        }
    }
    Ok(lines.len())
}
