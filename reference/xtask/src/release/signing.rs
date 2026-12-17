//! OpenSSH manifest signing and verification (`[GOV-04]`, `[SEC-03]`, `[SEC-04]`).
//!
//! The release manifest is signed as exact bytes with `ssh-keygen -Y sign` under a
//! dedicated namespace. Private keys stay owner-only regular files and are never
//! read or printed by this lane; `ssh-keygen` consumes them directly.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind as IoErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, ErrorKind};

/// Signature namespace bound into every release signature.
const NAMESPACE: &str = "constitution-release";

/// Usage diagnostic naming both signing subcommands.
fn usage(detail: impl Into<String>) -> Error {
    Error::new(
        ErrorKind::Usage,
        "DX-01",
        detail,
        "run `cargo xtask release-sign --manifest <path> --key-file <0600 path> --identity <name>` or `cargo xtask release-verify --manifest <path> --allowed-signers <path> --identity <name>`",
    )
}

/// Release-evidence policy violation.
fn policy(detail: impl Into<String>, remediation: impl Into<String>) -> Error {
    Error::gate("GOV-04", detail, remediation)
}

/// Key-custody violation for owner-only private-key files.
fn custody(detail: impl Into<String>, remediation: impl Into<String>) -> Error {
    Error::gate("SEC-03", detail, remediation)
}

/// Sign the exact manifest bytes with an owner-only OpenSSH private key.
///
/// # Errors
///
/// Returns a `[GOV-04]`/`[SEC-03]` diagnostic for malformed options, a non-regular or
/// group/other-readable key, an unreadable manifest, or a failed `ssh-keygen` run.
pub(crate) fn sign(arguments: &[String]) -> Result<(), Error> {
    let options = options(arguments, &["manifest", "key-file", "identity"])?;
    let manifest = PathBuf::from(required(&options, "manifest")?);
    let key_file = PathBuf::from(required(&options, "key-file")?);
    let identity = required(&options, "identity")?;
    regular(&manifest, "manifest")?;
    owner_only(&key_file)?;
    let signature = signature_path(&manifest);
    replace_signature(&signature)?;
    let status = Command::new("ssh-keygen")
        .args(["-Y", "sign", "-f"])
        .arg(&key_file)
        .args(["-n", NAMESPACE])
        .arg(&manifest)
        .stdin(Stdio::null())
        .status()
        .map_err(|err| {
            policy(
                format!("cannot run ssh-keygen: {err}"),
                "provision OpenSSH ssh-keygen before signing",
            )
        })?;
    if !status.success() {
        return Err(policy(
            format!("ssh-keygen could not sign {}", manifest.display()),
            "check the release key and manifest, then retry",
        ));
    }
    regular(&signature, "signature")?;
    report(&format!(
        "signed {} as `{identity}`; wrote {}",
        manifest.display(),
        signature.display()
    ))
}

/// Verify `<manifest>.sig` against an allowed-signers file, identity, and artifact digests.
///
/// # Errors
///
/// Returns a `[GOV-04]` diagnostic for malformed options, a missing signature,
/// unreadable inputs, an identity, namespace, or digest mismatch, or a manifest
/// that does not match the current workspace artifacts.
pub(crate) fn verify(arguments: &[String]) -> Result<(), Error> {
    let options = options(arguments, &["manifest", "allowed-signers", "identity"])?;
    let manifest = PathBuf::from(required(&options, "manifest")?);
    let allowed = PathBuf::from(required(&options, "allowed-signers")?);
    let identity = required(&options, "identity")?;
    verify_signature(&manifest, &allowed, &identity)?;
    verify_evidence(&manifest, &crate::workspace_root())?;
    report(&format!(
        "verified {} for identity `{identity}` in namespace `{NAMESPACE}` and its artifact digests",
        manifest.display()
    ))
}

/// Check the detached SSH signature over the exact manifest bytes.
pub(super) fn verify_signature(
    manifest: &Path,
    allowed: &Path,
    identity: &str,
) -> Result<(), Error> {
    regular(manifest, "manifest")?;
    regular(allowed, "allowed-signers")?;
    let signature = signature_path(manifest);
    regular(&signature, "signature")?;
    let input = File::open(manifest).map_err(|err| {
        policy(
            format!("cannot read {}: {err}", manifest.display()),
            "check manifest permissions",
        )
    })?;
    let output = Command::new("ssh-keygen")
        .args(["-Y", "verify", "-f"])
        .arg(allowed)
        .args(["-I", identity, "-n", NAMESPACE, "-s"])
        .arg(&signature)
        .stdin(Stdio::from(input))
        .output()
        .map_err(|err| {
            policy(
                format!("cannot run ssh-keygen: {err}"),
                "provision OpenSSH ssh-keygen before verifying",
            )
        })?;
    if !output.status.success() {
        return Err(policy(
            format!(
                "signature verification failed for {} (identity `{identity}`, namespace `{NAMESPACE}`): {}",
                manifest.display(),
                String::from_utf8_lossy(&output.stderr).trim()
            ),
            "re-sign the exact manifest with the release key and verify against the allowed-signers file",
        ));
    }
    Ok(())
}

/// Recompute current evidence and require every recorded digest to match it.
fn verify_evidence(manifest: &Path, root: &Path) -> Result<(), Error> {
    let recorded = super::manifest::read_json(manifest)?;
    let metadata = super::evidence::metadata(root)?;
    let mut current = super::evidence::collect(root, &metadata)?;
    let sbom = root.join(super::SBOM_CHECK);
    let digest = super::evidence::digest(&sbom)?;
    super::manifest::record_check(&mut current, super::SBOM_CHECK, digest)?;
    super::manifest::verify(&recorded, &current)
}

/// Parse `--flag value` pairs, rejecting unknown or repeated flags.
fn options<'a>(
    arguments: &'a [String],
    allowed: &[&str],
) -> Result<BTreeMap<&'a str, &'a str>, Error> {
    let mut options = BTreeMap::new();
    let mut arguments = arguments.iter();
    while let Some(flag) = arguments.next() {
        let Some(name) = flag.strip_prefix("--") else {
            return Err(usage(format!("unexpected argument `{flag}`")));
        };
        if !allowed.contains(&name) {
            return Err(usage(format!("unknown option `--{name}`")));
        }
        let Some(value) = arguments.next() else {
            return Err(usage(format!("`--{name}` requires a value")));
        };
        if options.insert(name, value.as_str()).is_some() {
            return Err(usage(format!("`--{name}` is repeated")));
        }
    }
    Ok(options)
}

/// Require one non-empty option value.
fn required(options: &BTreeMap<&str, &str>, name: &str) -> Result<String, Error> {
    options
        .get(name)
        .map(|value| (*value).to_owned())
        .filter(|value| !value.is_empty())
        .ok_or_else(|| usage(format!("missing required `--{name}`")))
}

/// Require an existing regular file that is not a symlink.
fn regular(path: &Path, label: &str) -> Result<(), Error> {
    let metadata = path.symlink_metadata().map_err(|err| {
        policy(
            format!("cannot inspect {label} {}: {err}", path.display()),
            format!("provide an existing regular {label} file"),
        )
    })?;
    if !metadata.file_type().is_file() {
        return Err(policy(
            format!("{label} {} is not a regular file", path.display()),
            format!("pass a regular {label} file, never a symlink or directory"),
        ));
    }
    Ok(())
}

/// Require an owner-only regular key file with no group/other permission bits.
fn owner_only(path: &Path) -> Result<(), Error> {
    regular(path, "release key")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let metadata = fs::symlink_metadata(path).map_err(|err| {
            custody(
                format!("cannot inspect release key {}: {err}", path.display()),
                "keep the release key owner-only",
            )
        })?;
        let mode = metadata.permissions().mode() & 0o777;
        if (mode & 0o077) != 0 {
            return Err(custody(
                format!(
                    "release key {} has group/other permission bits ({mode:04o})",
                    path.display()
                ),
                format!(
                    "run `chmod 0600 {}` before signing; never expose key material",
                    path.display()
                ),
            ));
        }
    }
    Ok(())
}

/// Replace any existing signature so `ssh-keygen` never prompts interactively.
fn replace_signature(signature: &Path) -> Result<(), Error> {
    match fs::remove_file(signature) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == IoErrorKind::NotFound => Ok(()),
        Err(err) => Err(policy(
            format!("cannot replace {}: {err}", signature.display()),
            "remove the stale signature and retry",
        )),
    }
}

/// `<manifest>.sig`, the name `ssh-keygen -Y sign` produces.
fn signature_path(manifest: &Path) -> PathBuf {
    let mut name = manifest.as_os_str().to_os_string();
    name.push(".sig");
    PathBuf::from(name)
}

/// Write one completed-action line to stdout.
fn report(message: &str) -> Result<(), Error> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{message}").map_err(|err| {
        policy(
            format!("cannot report release action: {err}"),
            "ensure stdout is writable",
        )
    })
}
