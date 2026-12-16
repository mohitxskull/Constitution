//! Owner-only regular-file policy shared by audit keys and external witnesses ([SEC-03]).

use std::path::Path;

use demo_ports::Error;

use crate::error::INVALID;

/// Require an existing regular file that is not a symlink and, on Unix, carries no
/// group or other permission bits.
pub(super) fn owner_only_regular(path: &Path) -> Result<(), Error> {
    let metadata = path.symlink_metadata().map_err(|_| INVALID)?;
    if !metadata.file_type().is_file() {
        return Err(INVALID);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = metadata.permissions().mode() & 0o777;
        if (mode & 0o077) != 0 {
            return Err(INVALID);
        }
    }
    Ok(())
}
