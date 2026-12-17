//! `[INV-FLIGHT-01..03]` Exact action round-trip, append-only rows, keyed audit
//! chain and sealed reads.
//!
//! Cases are grouped by concern so every file stays inside the dedicated
//! test-file SLOC budget ([BUD-01]).

mod support;

mod audit;
mod checkpoint;
#[cfg(unix)]
mod crash;
mod init;
mod schema;
mod session;
mod witness;
