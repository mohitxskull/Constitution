//! Owner-only regular-file custody shared by audit keys and external witnesses ([SEC-03]).
//!
//! # Invariants
//!
//! - `[INV-CUSTODY-01]`: A path is accepted only through one descriptor opened without
//!   following a final symlink; the file-type, permission and owner checks all run on
//!   `fstat` of that descriptor, and every read or write uses the same descriptor. A path
//!   swapped between check and use therefore cannot redirect custody.
//!
//! # Threat Model
//!
//! An attacker who can write the containing directory may replace the path after a check.
//! Validating one descriptor and keeping all I/O on it removes that race. A symlink,
//! directory, FIFO, socket, device, foreign-owned file, or a file with group/other access
//! is rejected before any byte is read or written.

use std::fs::File;
use std::path::Path;

use demo_ports::Error;
use rustix::fs::{FileType, Mode, OFlags, fstat, open};
use rustix::process::geteuid;

use crate::error::INVALID;

/// Open `path` read-only without following a final symlink or blocking on a FIFO.
pub(super) fn open_owner_only(path: &Path) -> Result<File, Error> {
    open_validated(path, OFlags::RDONLY)
}

/// Open `path` for reads and appends without following a final symlink or blocking on a FIFO.
pub(super) fn open_owner_only_append(path: &Path) -> Result<File, Error> {
    open_validated(path, OFlags::RDWR | OFlags::APPEND)
}

/// Validate an already-open descriptor as an owner-only regular file.
pub(super) fn validate_owner_only(file: &File) -> Result<(), Error> {
    let stat = fstat(file).map_err(|_| INVALID)?;
    if !FileType::from_raw_mode(stat.st_mode).is_file() {
        return Err(INVALID);
    }
    if !owner_only(stat.st_mode, stat.st_uid, geteuid().as_raw()) {
        return Err(INVALID);
    }
    Ok(())
}

fn open_validated(path: &Path, access: OFlags) -> Result<File, Error> {
    let descriptor = open(
        path,
        access | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK,
        Mode::empty(),
    )
    .map_err(|_| INVALID)?;
    let file = File::from(descriptor);
    validate_owner_only(&file)?;
    Ok(file)
}

/// Pure custody predicate over one `fstat`: no group/other bits and the effective owner.
const fn owner_only(st_mode: u32, st_uid: u32, effective_uid: u32) -> bool {
    // The six least significant mode bits are group and other access.
    st_mode.trailing_zeros() >= 6 && st_uid == effective_uid
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::path::Path;

    use super::{open_owner_only, owner_only};

    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("mode");
    }

    /// [INV-CUSTODY-01] Only a same-uid file without group/other access is owner-only.
    #[test]
    fn owner_only_rejects_group_bits_and_foreign_uid() {
        assert!(owner_only(0o600, 1_000, 1_000));
        assert!(!owner_only(0o640, 1_000, 1_000));
        assert!(!owner_only(0o604, 1_000, 1_000));
        assert!(!owner_only(0o600, 1_001, 1_000));
    }

    /// [INV-CUSTODY-01] Reads stay on the validated descriptor after the path is replaced.
    #[test]
    fn validated_descriptor_ignores_a_path_swap() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("key.bin");
        std::fs::write(&path, [1_u8; 32]).expect("write");
        set_mode(&path, 0o600);
        let mut file = open_owner_only(&path).expect("custody");
        let replacement = dir.path().join("replacement.bin");
        std::fs::write(&replacement, [2_u8; 32]).expect("write replacement");
        set_mode(&replacement, 0o600);
        std::fs::rename(&replacement, &path).expect("swap path");
        let mut bytes = [0_u8; 32];
        file.read_exact(&mut bytes).expect("read descriptor");
        assert_eq!(bytes, [1_u8; 32], "reads stay on the validated descriptor");
    }

    /// [INV-CUSTODY-01] Symlinks, directories and sockets are never accepted.
    #[test]
    fn custody_rejects_symlink_and_non_regular_paths() {
        let dir = tempfile::tempdir().expect("dir");
        let real = dir.path().join("real.bin");
        std::fs::write(&real, [3_u8; 32]).expect("write");
        set_mode(&real, 0o600);
        let link = dir.path().join("link.bin");
        std::os::unix::fs::symlink(&real, &link).expect("symlink");
        assert!(open_owner_only(&link).is_err(), "symlink");
        assert!(open_owner_only(dir.path()).is_err(), "directory");
        let socket = dir.path().join("socket");
        let _listener = std::os::unix::net::UnixListener::bind(&socket).expect("socket");
        assert!(open_owner_only(&socket).is_err(), "socket");
    }

    /// [INV-CUSTODY-01] Group or other permission bits are rejected on the descriptor.
    #[test]
    fn custody_rejects_group_or_other_access() {
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("key.bin");
        std::fs::write(&path, [4_u8; 32]).expect("write");
        for mode in [0o640, 0o604, 0o644] {
            set_mode(&path, mode);
            assert!(open_owner_only(&path).is_err(), "{mode:o}");
        }
        set_mode(&path, 0o600);
        open_owner_only(&path).expect("owner-only");
    }
}
