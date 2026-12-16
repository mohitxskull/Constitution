//! Shared `[GOV-04]` diagnostics for the release evidence lane.

use crate::error::{Error, ErrorKind};

/// Build a gate violation pointing at the release owner's regeneration step.
pub(super) fn invalid(detail: impl Into<String>) -> Error {
    Error::gate(
        "GOV-04",
        detail,
        "regenerate the manifest with `cargo xtask release-manifest`",
    )
}

/// Build a tool/command failure with an explicit remediation.
pub(super) fn tool_failure(detail: impl Into<String>, remediation: impl Into<String>) -> Error {
    Error::new(ErrorKind::CommandFailed, "GOV-04", detail, remediation)
}
