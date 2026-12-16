//! Bounded flight-journal location.

use std::path::{Path, PathBuf};

use crate::error::{Error, ErrorKind};

/// Validated flight journal path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplayConfig {
    path: PathBuf,
}

impl ReplayConfig {
    /// Bound the operator path before any filesystem access.
    ///
    /// # Errors
    ///
    /// Returns [`ErrorKind::InvalidInput`] for an empty or oversized path.
    pub fn try_new(path: &str) -> Result<Self, Error> {
        if path.is_empty() || path.len() > 4_096 {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                "CLI-03",
                "journal path must be 1..=4096 bytes",
                "pass a bounded filesystem path",
            ));
        }
        Ok(Self {
            path: PathBuf::from(path),
        })
    }

    /// Filesystem location of the sealed journal.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}
