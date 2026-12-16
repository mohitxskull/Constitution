//! Native artifact verification for the `verify` lane (`[MOD-08]`, `[LINT-04]`).
//!
//! Rust tests in the owning crate parse every JSON/TOML document and prepare every SQL
//! statement; this lane independently repeats those checks from outside the crate.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, ErrorKind};

/// Oldest `sqlite3` CLI accepted by the verify lane (`[BLD-06]`); `STRICT` tables need 3.37.
const SQLITE_MIN_VERSION: (u64, u64, u64) = (3, 37, 0);

fn failure(path: &Path, detail: impl Into<String>) -> Error {
    Error::gate(
        "MOD-08",
        format!("{}: {}", path.display(), detail.into()),
        "fix the artifact or its declared native parser",
    )
}

/// Parse every JSON/TOML artifact and prepare every SQL statement against its migrated schema.
///
/// # Errors
///
/// Returns a typed diagnostic when an artifact is malformed, unreadable, or fails preparation.
pub fn run(root: &Path) -> Result<(), Error> {
    let library_root = root.join("crates");
    if !library_root.exists() {
        return Ok(());
    }
    check_sqlite_version()?;
    for entry in
        fs::read_dir(&library_root).map_err(|err| failure(&library_root, err.to_string()))?
    {
        let crate_dir = entry
            .map_err(|err| failure(&library_root, err.to_string()))?
            .path();
        if !crate_dir.is_dir() {
            continue;
        }
        let mut artifacts = Vec::new();
        walk(&crate_dir, &mut artifacts)?;
        for path in &artifacts {
            match extension(path) {
                "json" => parse_json(path)?,
                "toml" => parse_toml(path)?,
                _ => {}
            }
        }
        let mut migrations: Vec<PathBuf> = artifacts
            .iter()
            .filter(|path| belongs_to(path, "migrations"))
            .cloned()
            .collect();
        let statements: Vec<PathBuf> = artifacts
            .iter()
            .filter(|path| belongs_to(path, "sql"))
            .cloned()
            .collect();
        if !statements.is_empty() {
            migrations.sort();
            if let Some(position) = migrations
                .iter()
                .position(|path| path.file_name() == Some(OsStr::new("ledger.sql")))
            {
                let ledger = migrations.remove(position);
                migrations.insert(0, ledger);
            }
            prepare_sql(&crate_dir, &migrations, &statements)?;
        }
    }
    Ok(())
}

fn check_sqlite_version() -> Result<(), Error> {
    let output = Command::new("sqlite3")
        .arg("--version")
        .output()
        .map_err(|err| {
            Error::new(
                ErrorKind::CommandFailed,
                "BLD-06",
                format!("cannot run sqlite3 --version: {err}"),
                "provision the pinned sqlite3 CLI",
            )
        })?;
    let text = String::from_utf8_lossy(&output.stdout);
    let raw = text.split_whitespace().next().unwrap_or("");
    let parsed = raw
        .split('.')
        .take(3)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>();
    let Ok(parts) = parsed else {
        return Err(Error::new(
            ErrorKind::CommandFailed,
            "BLD-06",
            format!("unreadable sqlite3 version `{raw}`"),
            "use an official sqlite3 release",
        ));
    };
    let (Some(&major), Some(&minor), Some(&patch)) = (parts.first(), parts.get(1), parts.get(2))
    else {
        return Err(Error::new(
            ErrorKind::CommandFailed,
            "BLD-06",
            format!("unreadable sqlite3 version `{raw}`"),
            "use an official sqlite3 release",
        ));
    };
    if (major, minor, patch) < SQLITE_MIN_VERSION {
        return Err(Error::new(
            ErrorKind::CommandFailed,
            "BLD-06",
            format!("sqlite3 {raw} is older than the declared minimum"),
            "upgrade sqlite3 before verifying SQL artifacts",
        ));
    }
    Ok(())
}

// Keep in sync with `gate/artifacts.rs::walk`; both enumerate declared native artifacts.
fn walk(dir: &Path, artifacts: &mut Vec<PathBuf>) -> Result<(), Error> {
    for entry in fs::read_dir(dir).map_err(|err| failure(dir, err.to_string()))? {
        let path = entry.map_err(|err| failure(dir, err.to_string()))?.path();
        if path.is_dir() {
            walk(&path, artifacts)?;
        } else if matches!(extension(&path), "sql" | "json" | "toml")
            && path.file_name() != Some(OsStr::new("Cargo.toml"))
        {
            artifacts.push(path);
        }
    }
    Ok(())
}

fn extension(path: &Path) -> &str {
    path.extension().and_then(OsStr::to_str).unwrap_or_default()
}

fn belongs_to(path: &Path, directory: &str) -> bool {
    path.parent()
        .and_then(Path::file_name)
        .and_then(OsStr::to_str)
        == Some(directory)
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|err| failure(path, err.to_string()))
}

fn parse_json(path: &Path) -> Result<(), Error> {
    let text = read(path)?;
    serde_json::from_str::<serde_json::Value>(&text)
        .map(|_| ())
        .map_err(|err| failure(path, format!("JSON parse failed: {err}")))
}

fn parse_toml(path: &Path) -> Result<(), Error> {
    let text = read(path)?;
    text.parse::<toml::Value>()
        .map(|_| ())
        .map_err(|err| failure(path, format!("TOML parse failed: {err}")))
}

fn prepare_sql(
    crate_dir: &Path,
    migrations: &[PathBuf],
    statements: &[PathBuf],
) -> Result<(), Error> {
    let mut script = String::new();
    for path in migrations {
        script.push_str(&read(path)?);
        if !script.ends_with('\n') {
            script.push('\n');
        }
    }
    for path in statements {
        script.push_str("EXPLAIN ");
        script.push_str(read(path)?.trim_end());
        script.push_str(";\n");
    }
    let mut child = Command::new("sqlite3")
        .args(["-bail", ":memory:"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| {
            Error::new(
                ErrorKind::CommandFailed,
                "LINT-04",
                format!("cannot spawn sqlite3: {err}"),
                "provision the sqlite3 CLI for native artifact preparation",
            )
        })?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(script.as_bytes()).map_err(|err| {
            Error::new(
                ErrorKind::CommandFailed,
                "LINT-04",
                format!("cannot feed sqlite3: {err}"),
                "check the sqlite3 process",
            )
        })?;
    }
    let output = child.wait_with_output().map_err(|err| {
        Error::new(
            ErrorKind::CommandFailed,
            "LINT-04",
            format!("sqlite3 failed to run: {err}"),
            "check the sqlite3 process",
        )
    })?;
    if output.status.success() {
        return Ok(());
    }
    Err(Error::gate(
        "MOD-08",
        format!(
            "{}: SQL preparation failed: {}",
            crate_dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ),
        "prepare every statement against the migrated schema before use",
    ))
}
