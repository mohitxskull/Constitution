//! Shared diagnostics for the foundation generator.

use crate::error::{Error, ErrorKind};

/// Invalid project name or derived identifier (`[NAM-01]`).
pub(super) fn naming(detail: impl Into<String>) -> Error {
    Error::gate(
        "NAM-01",
        detail,
        "use ASCII lowercase kebab-case starting with a letter and no NAM-01 banned token",
    )
}

/// Invalid destination or materialization policy (`[ARCH-06]`).
pub(super) fn policy(detail: impl Into<String>) -> Error {
    Error::gate(
        "ARCH-06",
        detail,
        "choose an empty destination outside the reference workspace, never a filesystem root",
    )
}

/// Invalid command-line usage (`[DX-01]`).
pub(super) fn usage(detail: impl Into<String>) -> Error {
    Error::new(
        ErrorKind::Usage,
        "DX-01",
        detail,
        "run `cargo xtask new --name <project-kebab> --destination <path>`",
    )
}

/// Failed filesystem or tool operation.
pub(super) fn tool(detail: impl Into<String>, remediation: impl Into<String>) -> Error {
    Error::new(ErrorKind::CommandFailed, "LINT-04", detail, remediation)
}
