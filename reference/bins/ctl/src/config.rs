//! Startup configuration for `demo-ctl`.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use demo_adapter_memory::AdapterConfig;
use demo_adapter_sqlite::AuditKey;
use demo_core::Intent;
use demo_engine_control::EngineConfig;
use hmac::digest::{CtOutput, Output};
use rustix::fs::{FileType, Mode, OFlags, fstat, lstat, open};
use rustix::process::geteuid;
use sha2::{Digest as _, Sha256};

use crate::error::{Error, ErrorKind};

/// Domain separator for the parameter-bound confirmation token digest.
const CONFIRM_DOMAIN: &[u8] = b"demo-ctl/confirm/v1\0";
/// Encoded token width: one 32-byte digest as 64 lowercase hex characters.
const TOKEN_TEXT_BYTES: usize = 64;
/// Longest accepted token file: the encoded digest and one optional newline.
const TOKEN_BYTES_MAX: usize = 65;
/// Read cap: one byte past [`TOKEN_BYTES_MAX`] proves the file is not longer.
const TOKEN_READ_BYTES_MAX: u64 = 66;

/// Validated runtime configuration assembled once at startup.
#[derive(Debug, Clone, Copy)]
pub struct RuntimeConfig {
    /// Engine slot and watchdog bounds.
    pub engine: EngineConfig,
    /// Adapter storage bounds.
    pub adapter: AdapterConfig,
}

impl RuntimeConfig {
    /// Build default bounded runtime limits.
    ///
    /// # Errors
    ///
    /// Returns a typed [`Error`] if any static bound fails validation.
    pub fn default_bounded() -> Result<Self, Error> {
        let engine = EngineConfig::try_new(64, 1_000_000_000).map_err(|err| {
            Error::new(
                ErrorKind::InvalidInput,
                "CONFIG",
                err.to_string(),
                "adjust engine startup bounds",
            )
        })?;
        let adapter = AdapterConfig::try_new(64).map_err(|err| {
            Error::new(
                ErrorKind::InvalidInput,
                "CONFIG",
                err.to_string(),
                "adjust adapter startup bounds",
            )
        })?;
        Ok(Self { engine, adapter })
    }

    /// Load the flight audit key once from its owner-only file.
    ///
    /// Key material is never accepted from `argv` or the environment: only the file
    /// path crosses the CLI boundary ([SEC-03], [SEC-05]).
    ///
    /// # Errors
    ///
    /// Returns an auth [`Error`] if the file is unsafe, unreadable or not 32 bytes.
    pub fn audit_key(path: Option<&str>) -> Result<Option<AuditKey>, Error> {
        path.map(|path| {
            AuditKey::from_file(Path::new(path)).map_err(|err| {
                Error::new(
                    ErrorKind::Auth,
                    "SEC-03",
                    format!("audit key file rejected: {err}"),
                    "provide a regular 0600 file containing exactly 32 key bytes",
                )
            })
        })
        .transpose()
    }
}

/// Validate and consume the single-use confirmation token for exactly `intent`.
///
/// The file is opened once without following a final symlink and validated by
/// `fstat` of that descriptor: regular file, no group/other permission bits, and
/// owned by the effective uid. The token is read through the same descriptor, so
/// a path swap cannot substitute another file. Its content must be the lowercase
/// hex SHA-256 of `demo-ctl/confirm/v1\0 || command_id_be8 || step_mm_be4`,
/// which binds the approval to the exact command. An accepted token is unlinked
/// before the caller actuates, so it can never confirm a second command
/// ([CLI-04], [SEC-03], [SEC-04]).
///
/// # Errors
///
/// Returns an auth [`Error`] for an unsafe file, a malformed or mismatched
/// token, or a token that cannot be consumed.
pub fn consume_confirmation(path: &str, intent: Intent) -> Result<(), Error> {
    let path = Path::new(path);
    let file = open_owner_only(path)?;
    let token = read_token(&file)?;
    let actual = CtOutput::<Sha256>::new(Output::<Sha256>::from(token));
    let expected = CtOutput::<Sha256>::new(Output::<Sha256>::from(confirmation_digest(intent)));
    if actual != expected {
        return Err(Error::new(
            ErrorKind::Auth,
            "CLI-04",
            "confirmation token does not match this command id and step",
            "regenerate the token for the exact command being executed",
        ));
    }
    unlink_same_file(path, &file)
}

/// Digest the domain, command id and step that one token approves.
fn confirmation_digest(intent: Intent) -> [u8; 32] {
    Sha256::new()
        .chain_update(CONFIRM_DOMAIN)
        .chain_update(intent.command_id.as_u64().to_be_bytes())
        .chain_update(intent.step_mm.as_u32().to_be_bytes())
        .finalize()
        .into()
}

/// Open `path` without following a final symlink and validate its descriptor.
fn open_owner_only(path: &Path) -> Result<File, Error> {
    let unreadable = || {
        Error::new(
            ErrorKind::Auth,
            "SEC-03",
            "confirmation token file is unreadable",
            "provide a regular 0600 confirmation token file owned by this user",
        )
    };
    let descriptor = open(
        path,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| unreadable())?;
    let file = File::from(descriptor);
    let stat = fstat(&file).map_err(|_| unreadable())?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(Error::new(
            ErrorKind::Auth,
            "SEC-03",
            "confirmation token is not a regular file",
            "supply a plain 0600 file, never a symlink, device or FIFO",
        ));
    }
    if (stat.st_mode & 0o077) != 0 {
        return Err(Error::new(
            ErrorKind::Auth,
            "SEC-03",
            format!(
                "confirmation token file has insecure permissions {:04o}",
                stat.st_mode & 0o777
            ),
            "restrict file permissions via `chmod 0600 <path>`",
        ));
    }
    if stat.st_uid != geteuid().as_raw() {
        return Err(Error::new(
            ErrorKind::Auth,
            "SEC-03",
            "confirmation token file is not owned by the effective user",
            "supply a token file owned by the invoking user",
        ));
    }
    Ok(file)
}

/// Read and decode the bounded hex token from an already-validated descriptor.
fn read_token(file: &File) -> Result<[u8; 32], Error> {
    let mut raw = Vec::with_capacity(TOKEN_BYTES_MAX);
    file.take(TOKEN_READ_BYTES_MAX)
        .read_to_end(&mut raw)
        .map_err(|_| malformed())?;
    if raw.len() > TOKEN_BYTES_MAX {
        return Err(malformed());
    }
    let text = raw.strip_suffix(b"\n").unwrap_or(&raw);
    if text.len() != TOKEN_TEXT_BYTES {
        return Err(malformed());
    }
    let text = core::str::from_utf8(text).map_err(|_| malformed())?;
    if !text
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
    {
        return Err(malformed());
    }
    let mut digest = [0_u8; 32];
    for (slot, pair) in digest.iter_mut().zip(text.as_bytes().as_chunks::<2>().0) {
        let pair = core::str::from_utf8(pair).map_err(|_| malformed())?;
        *slot = u8::from_str_radix(pair, 16).map_err(|_| malformed())?;
    }
    Ok(digest)
}

/// Unlink `path` only while it still names the descriptor that was validated.
fn unlink_same_file(path: &Path, file: &File) -> Result<(), Error> {
    let consume = || {
        Error::new(
            ErrorKind::Auth,
            "CLI-04",
            "confirmation token could not be consumed",
            "remove the token file and regenerate it for this command",
        )
    };
    let descriptor = fstat(file).map_err(|_| consume())?;
    let named = lstat(path).map_err(|_| consume())?;
    if descriptor.st_dev != named.st_dev || descriptor.st_ino != named.st_ino {
        return Err(consume());
    }
    std::fs::remove_file(path).map_err(|_| consume())
}

/// Malformed token content: never accepted as confirmation.
fn malformed() -> Error {
    Error::new(
        ErrorKind::Auth,
        "CLI-04",
        "confirmation token is malformed",
        "write 64 lowercase hex characters of the token digest",
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use demo_core::{CommandId, Digest, Intent, Millimeters};

    use super::{confirmation_digest, consume_confirmation};

    fn intent(step_mm: u32) -> Intent {
        Intent {
            command_id: CommandId::try_new(7).expect("id"),
            step_mm: Millimeters::try_new(step_mm).expect("step"),
            command_hash: Digest::new([0; 32]),
        }
    }

    fn hex(bytes: &[u8]) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        for byte in bytes {
            write!(out, "{byte:02x}").expect("hex");
        }
        out
    }

    fn token_file(dir: &Path, content: &str) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join("token");
        std::fs::write(&path, content).expect("write token");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("mode");
        path
    }

    /// [CLI-04] A matching token is accepted once, then the file is gone.
    #[test]
    fn confirmation_token_is_accepted_and_consumed_once() {
        let dir = tempfile::tempdir().expect("dir");
        let approved = intent(10);
        let path = token_file(dir.path(), &hex(&confirmation_digest(approved)));
        let text = path.to_str().expect("utf-8");
        consume_confirmation(text, approved).expect("accepted");
        assert!(!path.exists(), "consumed");
        assert!(consume_confirmation(text, approved).is_err(), "single use");
    }

    /// [CLI-04] A token for one parameter set never confirms another.
    #[test]
    fn confirmation_token_binds_exact_parameters() {
        let dir = tempfile::tempdir().expect("dir");
        let path = token_file(dir.path(), &hex(&confirmation_digest(intent(10))));
        let text = path.to_str().expect("utf-8");
        assert!(consume_confirmation(text, intent(11)).is_err());
        assert!(path.exists(), "a rejected token is not consumed");
    }

    /// [CLI-04] Malformed, oversized and symlinked tokens are rejected.
    #[test]
    fn confirmation_token_rejects_malformed_and_symlinked_files() {
        let dir = tempfile::tempdir().expect("dir");
        for content in ["dummy-token", &"zz".repeat(32), &"a".repeat(63)] {
            let path = token_file(dir.path(), content);
            let text = path.to_str().expect("utf-8");
            assert!(consume_confirmation(text, intent(10)).is_err(), "{content}");
        }
        let valid = token_file(dir.path(), &hex(&confirmation_digest(intent(10))));
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&valid, &link).expect("symlink");
        assert!(
            consume_confirmation(link.to_str().expect("utf-8"), intent(10)).is_err(),
            "symlink"
        );
    }
}
