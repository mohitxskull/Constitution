//! Exact fixture inventory and digest verification.
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use crate::error::Error;

fn fixture_error(detail: impl Into<String>) -> Error {
    Error::gate(
        "MOD-07",
        detail,
        "restore regular fixture files and one SHA-256 line per vector in fixtures/MANIFEST.sha256",
    )
}

fn fixture_io(error: &std::io::Error) -> Error {
    fixture_error(format!("cannot inspect fixtures/: {error}"))
}

/// Validate filenames before handing the manifest to an external checksum reader.
/// In particular, a lone hyphen would instruct the reader to consume standard input.
pub(super) fn fixture_name(line: &str) -> Option<&str> {
    let (digest, name) = line.split_once("  ")?;
    let valid_digest = digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit());
    let valid_name = !matches!(name, "" | "." | ".." | "-" | "MANIFEST.sha256")
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
    (valid_digest && valid_name).then_some(name)
}

/// Verify exact fixture inventory and contents (`[MOD-07]`).
pub fn check_fixtures_manifest(root: &Path) -> Result<(), Error> {
    let fixtures_dir = root.join("fixtures");
    if !fixtures_dir
        .symlink_metadata()
        .map_err(|err| fixture_io(&err))?
        .is_dir()
    {
        return Err(fixture_error("fixtures/ must be a real directory"));
    }
    let mut files = BTreeSet::new();
    for entry in fs::read_dir(&fixtures_dir).map_err(|err| fixture_io(&err))? {
        let entry = entry.map_err(|err| fixture_io(&err))?;
        if !entry.file_type().map_err(|err| fixture_io(&err))?.is_file() {
            return Err(fixture_error(format!(
                "non-regular fixture {}",
                entry.path().display()
            )));
        }
        files.insert(entry.file_name());
    }
    if !files.remove(std::ffi::OsStr::new("MANIFEST.sha256")) || files.is_empty() {
        return Err(fixture_error("missing manifest or empty fixture inventory"));
    }
    let content =
        fs::read_to_string(fixtures_dir.join("MANIFEST.sha256")).map_err(|err| fixture_io(&err))?;
    for (index, line) in content.lines().enumerate() {
        let name = fixture_name(line).ok_or_else(|| {
            fixture_error(format!(
                "invalid fixtures/MANIFEST.sha256 line {}",
                index.saturating_add(1)
            ))
        })?;
        if !files.remove(std::ffi::OsStr::new(name)) {
            return Err(fixture_error(format!("duplicate or absent fixture {name}")));
        }
    }
    if let Some(name) = files.first() {
        return Err(fixture_error(format!(
            "unlisted fixture {}",
            name.to_string_lossy()
        )));
    }
    verify_digests(&fixtures_dir)
}

fn verify_digests(fixtures_dir: &Path) -> Result<(), Error> {
    let status = Command::new("sha256sum")
        .current_dir(fixtures_dir)
        .args(["-c", "--quiet", "MANIFEST.sha256"])
        .status()
        .map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("failed to run sha256sum: {err}"),
                "install coreutils sha256sum",
            )
        })?;
    if !status.success() {
        return Err(Error::gate(
            "ARCH-06",
            "fixtures/MANIFEST.sha256 verification failed",
            "regenerate hashes for intentionally modified fixtures",
        ));
    }
    Ok(())
}
