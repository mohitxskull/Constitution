//! External half of the startup POST that gates `SafeHold -> Nominal` arming (`[AUTH-05]`).
//!
//! The engine's `arm_nominal` runs the Sans-IO half of the self-test. This module gathers the
//! external evidence - storage durability, audit chain, clock domain, crypto KAT, disk
//! headroom and cross-field configuration - and refuses to produce a report on any failure.
//!
//! # Invariants
//!
//! - `[INV-POST-01]`: [`check`] returns `Ok` only when every startup check passes; the
//!   composition root never calls `arm_nominal` on `Err`.
//! - `[INV-POST-02]`: [`StartupReport`] is redacted: bounds, presence and outcomes only,
//!   never paths, key bytes or unbounded identifiers.
//! - `[INV-POST-03]`: Disk-headroom arithmetic and comparison are pure over injected bytes;
//!   [`free_bytes`] is the only impure probe.
//! - `[INV-POST-04]`: [`harden_process`] disables core dumps and process tracing before any
//!   secret-bearing startup work, and its `RLIMIT_CORE` value comes from the pure [`core_limit`].
//! - `[HAZ-POST-01]`: Arming on unverified external state; controlled by `[INV-POST-01]`.
//!
//! # Threat Model
//!
//! A stale or foreign journal, a wrong audit key, a wall-clock sample, a broken crypto
//! provider, a full disk or mismatched bounds could each let the engine arm against state
//! that cannot be trusted. The operator owns the journal paths and key files; the POST treats
//! every observed value as untrusted input and refuses to arm unless all agree. Assets are
//! actuation authority and durable audit state. No check reads a secret: the audit key is
//! used only by the adapter that owns it.
//!
//! # Resource Budget
//!
//! At most two `statvfs` calls (one per distinct journal directory), one SHA-256
//! compression of three bytes, two process-hardening syscalls, and constant-size value
//! checks; no allocation beyond error text and the one-line report.
//!
//! # Design Decisions
//!
//! - [`PostInputs`] carries observed values and [`check`] is pure, so every fault is injected
//!   by a unit test instead of requiring a real full disk or broken hash provider.
//! - An existing sealed flight journal is verified, reported, and then refused for a new
//!   recording session: the recorder only creates fresh journals, so reusing one would fail
//!   after arming. Verification still distinguishes "valid old journal" from "wrong key".
//! - The KAT compares public test-vector digests through constant-time `CtOutput`
//!   (`[SEC-04]`); no secret participates, but the comparison discipline stays uniform.

use core::fmt;
use std::path::Path;

use demo_core::MonotonicNanos;
use hmac::digest::{CtOutput, Output};
use rustix::process::{DumpableBehavior, Resource, Rlimit, set_dumpable_behavior, setrlimit};
use sha2::{Digest as _, Sha256};

use crate::error::{Error, ErrorKind};

/// Minimum free bytes required in the journal directory before arming.
///
/// Covers the `SQLite` WAL, the flight journal and its audit chain plus one migration
/// rewrite; capacity beyond this is the operator's retention budget.
pub const DISK_HEADROOM_BYTES_MIN: u64 = 16 * 1024 * 1024;

/// Published SHA-256 known-answer vector input (FIPS 180-4 example `abc`).
pub const CRYPTO_KAT_INPUT: &[u8] = b"abc";

/// Published SHA-256 digest of [`CRYPTO_KAT_INPUT`].
pub const CRYPTO_KAT_DIGEST: [u8; 32] = [
    0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22, 0x23,
    0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00, 0x15, 0xad,
];

/// Evidence that durable storage was actually verified before arming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageEvidence {
    /// The intent journal opened: durability pragmas and schema checksums verified.
    JournalVerified,
    /// No durable journal: the in-memory adapter holds no persistent state.
    MemoryEphemeral,
}

/// Presence and verification state of the flight-journal audit chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuditChain {
    /// No flight journal was requested; no chain exists to verify.
    Absent,
    /// A new flight journal will be created; no checkpoint exists yet to verify.
    Fresh,
    /// An existing flight journal was opened and its checkpoint verified with the key.
    Verified,
    /// A flight journal was requested but could not be opened or verified.
    Rejected,
}

/// Time domain of the startup clock sample (`[NUM-05]`, `[NUM-07]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockDomain {
    /// Process-local monotonic session clock.
    Monotonic,
    /// Wall clock: rejected because lease math must never mix domains.
    #[cfg(test)]
    Wall,
}

/// Outcome of the SHA-256 known-answer test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoKat {
    /// SHA-256 of the published vector equals its known digest.
    Match,
    /// SHA-256 of the published vector differs from its known digest.
    Mismatch,
}

/// Two monotonic samples that prove the session clock moves forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockEvidence {
    /// Time domain the samples came from.
    pub domain: ClockDomain,
    /// First monotonic sample.
    pub start: MonotonicNanos,
    /// Second monotonic sample; must not be earlier than `start`.
    pub end: MonotonicNanos,
}

/// Free-byte evidence for each distinct journal directory probed at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskEvidence {
    /// Free bytes in the intent-journal directory.
    pub intent_free_bytes: u64,
    /// Free bytes in the flight-journal directory; `None` without `--flight-path`.
    pub flight_free_bytes: Option<u64>,
}

/// Every observed value the startup POST checks, injected so tests can fault each one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PostInputs {
    /// Storage verification evidence from the adapter that opened the journal.
    pub storage: StorageEvidence,
    /// Audit-chain presence and verification state.
    pub audit: AuditChain,
    /// Session clock samples and their domain.
    pub clock: ClockEvidence,
    /// Crypto known-answer result.
    pub crypto: CryptoKat,
    /// Free bytes for the intent and optional flight journal directories.
    pub disk: DiskEvidence,
    /// Engine active command slots.
    pub active_slots_max: u32,
    /// Engine watchdog lease ceiling in nanoseconds.
    pub watchdog_lease_ns_max: u64,
    /// Outbox slots reserved by the composition root.
    pub outbox_capacity: usize,
    /// Whether `--flight-path` was supplied.
    pub flight_path_requested: bool,
    /// Whether `--audit-key-file` was supplied.
    pub audit_key_requested: bool,
}

/// Redacted effective configuration recorded by a passing startup POST.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupReport {
    storage: StorageEvidence,
    audit: AuditChain,
    clock: MonotonicNanos,
    disk: DiskEvidence,
    crypto: CryptoKat,
    active_slots_max: u32,
    watchdog_lease_ns_max: u64,
    outbox_capacity: usize,
}

impl StartupReport {
    /// Audit-chain state observed at startup.
    #[cfg(test)]
    #[must_use]
    pub const fn audit(&self) -> AuditChain {
        self.audit
    }
}

impl fmt::Display for StartupReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flight = match self.disk.flight_free_bytes {
            Some(bytes) => bytes.to_string(),
            None => String::from("absent"),
        };
        write!(
            f,
            "startup-post ok storage={} audit={} clock_domain=monotonic clock_mono_ns={} \
             free_bytes_intent={} free_bytes_flight={flight} crypto_kat={} active_slots_max={} \
             watchdog_lease_ns_max={} outbox_capacity={}",
            self.storage.label(),
            self.audit.label(),
            self.clock.as_u64(),
            self.disk.intent_free_bytes,
            self.crypto.label(),
            self.active_slots_max,
            self.watchdog_lease_ns_max,
            self.outbox_capacity
        )
    }
}

impl StorageEvidence {
    const fn label(self) -> &'static str {
        match self {
            Self::JournalVerified => "journal_verified",
            Self::MemoryEphemeral => "memory_ephemeral",
        }
    }
}

impl AuditChain {
    const fn label(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Fresh => "fresh",
            Self::Verified => "verified",
            Self::Rejected => "rejected",
        }
    }
}

impl CryptoKat {
    const fn label(self) -> &'static str {
        match self {
            Self::Match => "match",
            Self::Mismatch => "mismatch",
        }
    }
}

/// Run the external startup checks and build the redacted report.
///
/// # Errors
///
/// Returns an operational [`Error`] owned by `[AUTH-05]` when any check fails; the caller
/// must not arm the engine.
pub fn check(inputs: &PostInputs) -> Result<StartupReport, Error> {
    check_audit(inputs)?;
    check_clock(inputs)?;
    check_crypto(inputs)?;
    check_disk(inputs)?;
    check_config(inputs)?;
    Ok(StartupReport {
        storage: inputs.storage,
        audit: inputs.audit,
        clock: inputs.clock.end,
        disk: inputs.disk,
        crypto: inputs.crypto,
        active_slots_max: inputs.active_slots_max,
        watchdog_lease_ns_max: inputs.watchdog_lease_ns_max,
        outbox_capacity: inputs.outbox_capacity,
    })
}

/// Probe free bytes of the filesystem holding `path` via `statvfs`.
///
/// # Errors
///
/// Returns an operational [`Error`] when the directory cannot be queried.
pub fn free_bytes(path: &Path) -> Result<u64, Error> {
    let stats = rustix::fs::statvfs(path).map_err(|err| {
        failure(
            format!("disk headroom probe failed: {err}"),
            "choose a readable journal directory on a mounted filesystem",
        )
    })?;
    Ok(free_bytes_from(stats.f_bavail, stats.f_frsize))
}

/// Pure headroom arithmetic: available blocks times fragment size, saturating.
#[must_use]
pub const fn free_bytes_from(available_blocks: u64, fragment_size: u64) -> u64 {
    available_blocks.saturating_mul(fragment_size)
}

/// Probe every distinct journal directory with `statvfs`.
///
/// # Errors
///
/// Returns an operational [`Error`] when either directory cannot be queried.
pub fn probe_disk(
    intent_directory: &Path,
    flight_directory: Option<&Path>,
) -> Result<DiskEvidence, Error> {
    probe_disk_with(intent_directory, flight_directory, free_bytes)
}

/// Probe once per distinct directory; identical roots share the measured value.
///
/// # Errors
///
/// Propagates the first probe failure.
pub fn probe_disk_with(
    intent_directory: &Path,
    flight_directory: Option<&Path>,
    mut probe: impl FnMut(&Path) -> Result<u64, Error>,
) -> Result<DiskEvidence, Error> {
    let intent_free_bytes = probe(intent_directory)?;
    let flight_free_bytes = match flight_directory {
        Some(flight) if flight == intent_directory => Some(intent_free_bytes),
        Some(flight) => Some(probe(flight)?),
        None => None,
    };
    Ok(DiskEvidence {
        intent_free_bytes,
        flight_free_bytes,
    })
}

/// Pin both `RLIMIT_CORE` limits to `core_bytes_max`; pure so tests can check the value.
#[must_use]
pub const fn core_limit(core_bytes_max: u64) -> Rlimit {
    Rlimit {
        current: Some(core_bytes_max),
        maximum: Some(core_bytes_max),
    }
}

/// Disable core dumps and process tracing before any secret-bearing work (`[SEC-08]`).
///
/// # Errors
///
/// Returns an operational [`Error`] if either kernel control cannot be applied.
pub fn harden_process() -> Result<(), Error> {
    set_dumpable_behavior(DumpableBehavior::NotDumpable).map_err(|err| {
        failure(
            format!("PR_SET_DUMPABLE=0 failed: {err}"),
            "run on Linux with permission to change process attributes",
        )
    })?;
    setrlimit(Resource::Core, core_limit(0)).map_err(|err| {
        failure(
            format!("RLIMIT_CORE=0 failed: {err}"),
            "raise the inherited core hard limit or run with CAP_SYS_RESOURCE",
        )
    })
}

/// Run the SHA-256 known-answer test against the published vector.
#[must_use]
pub fn crypto_kat() -> CryptoKat {
    let digest: [u8; 32] = Sha256::digest(CRYPTO_KAT_INPUT).into();
    let actual = CtOutput::<Sha256>::new(Output::<Sha256>::from(digest));
    let expected = CtOutput::<Sha256>::new(Output::<Sha256>::from(CRYPTO_KAT_DIGEST));
    if actual == expected {
        CryptoKat::Match
    } else {
        CryptoKat::Mismatch
    }
}

fn check_audit(inputs: &PostInputs) -> Result<(), Error> {
    match (inputs.flight_path_requested, inputs.audit) {
        (false, AuditChain::Absent) | (true, AuditChain::Fresh) => Ok(()),
        (true, AuditChain::Verified) => Err(failure(
            "existing flight journal already holds a verified sealed audit chain",
            "choose a fresh --flight-path so this session records and seals its own chain",
        )),
        (true, AuditChain::Rejected) => Err(failure(
            "flight journal audit checkpoint failed verification",
            "confirm the audit key matches the journal and the database is intact",
        )),
        (true, AuditChain::Absent) => Err(failure(
            "audit chain is absent while --flight-path was supplied",
            "verify the flight journal or omit --flight-path; absent is never reported as verified",
        )),
        (false, _) => Err(failure(
            "audit state was supplied without --flight-path",
            "pair --flight-path with --audit-key-file or remove both",
        )),
    }
}

fn check_clock(inputs: &PostInputs) -> Result<(), Error> {
    if inputs.clock.domain != ClockDomain::Monotonic {
        return Err(failure(
            "session clock is not in the monotonic domain",
            "sample MonotonicNanos from the process session clock; never compare wall clocks",
        ));
    }
    if inputs.clock.end < inputs.clock.start {
        return Err(failure(
            "session clock regressed between startup samples",
            "restart the process on a stable monotonic clock",
        ));
    }
    Ok(())
}

fn check_crypto(inputs: &PostInputs) -> Result<(), Error> {
    match inputs.crypto {
        CryptoKat::Match => Ok(()),
        CryptoKat::Mismatch => Err(failure(
            "SHA-256 known-answer test mismatched the published digest",
            "verify the crypto provider build; never arm with a failing KAT",
        )),
    }
}

fn check_disk(inputs: &PostInputs) -> Result<(), Error> {
    let minimum = DISK_HEADROOM_BYTES_MIN;
    if inputs.disk.intent_free_bytes < minimum {
        return Err(failure(
            format!(
                "intent journal directory has {} free bytes below the {minimum} byte minimum",
                inputs.disk.intent_free_bytes
            ),
            "free disk space or move the intent journal to a filesystem with headroom",
        ));
    }
    if let Some(flight_free_bytes) = inputs.disk.flight_free_bytes
        && flight_free_bytes < minimum
    {
        return Err(failure(
            format!(
                "flight journal directory has {flight_free_bytes} free bytes below the {minimum} byte minimum"
            ),
            "free disk space or move the flight journal to a filesystem with headroom",
        ));
    }
    Ok(())
}

fn check_config(inputs: &PostInputs) -> Result<(), Error> {
    if inputs.active_slots_max == 0 || inputs.watchdog_lease_ns_max == 0 {
        return Err(failure(
            "engine bounds must be nonzero",
            "configure positive active slots and watchdog lease",
        ));
    }
    let capacity_fits = u32::try_from(inputs.outbox_capacity)
        .is_ok_and(|capacity| capacity <= inputs.active_slots_max);
    if inputs.outbox_capacity == 0 || !capacity_fits {
        return Err(failure(
            format!(
                "outbox capacity {} is outside 1..={}",
                inputs.outbox_capacity, inputs.active_slots_max
            ),
            "size the outbox to at most one command per active engine slot",
        ));
    }
    if inputs.flight_path_requested != inputs.audit_key_requested {
        return Err(failure(
            "--flight-path and --audit-key-file must be supplied together",
            "pair the flight journal with its audit key or omit both",
        ));
    }
    Ok(())
}

fn failure(message: impl Into<String>, remediation: &'static str) -> Error {
    Error::new(ErrorKind::Operational, "AUTH-05", message, remediation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inputs() -> PostInputs {
        PostInputs {
            storage: StorageEvidence::JournalVerified,
            audit: AuditChain::Fresh,
            clock: ClockEvidence {
                domain: ClockDomain::Monotonic,
                start: MonotonicNanos::new(10),
                end: MonotonicNanos::new(20),
            },
            crypto: CryptoKat::Match,
            disk: DiskEvidence {
                intent_free_bytes: DISK_HEADROOM_BYTES_MIN,
                flight_free_bytes: Some(DISK_HEADROOM_BYTES_MIN),
            },
            active_slots_max: 64,
            watchdog_lease_ns_max: 1_000_000_000,
            outbox_capacity: 16,
            flight_path_requested: true,
            audit_key_requested: true,
        }
    }

    fn rejected(inputs: PostInputs, needle: &str) {
        let error = check(&inputs).expect_err("POST must reject");
        assert_eq!(error.kind(), ErrorKind::Operational);
        assert_eq!(error.code(), "AUTH-05");
        assert!(error.message().contains(needle), "{}", error.message());
    }

    /// [INV-POST-03] Headroom arithmetic saturates and both filesystems are checked.
    #[test]
    fn headroom_checks_each_filesystem_and_boundary() {
        assert_eq!(free_bytes_from(2, 4), 8);
        assert_eq!(free_bytes_from(u64::MAX, 2), u64::MAX);
        assert!(check(&inputs()).is_ok(), "both at the minimum pass");
        let mut intent_low = inputs();
        intent_low.disk.intent_free_bytes = DISK_HEADROOM_BYTES_MIN.saturating_sub(1);
        rejected(intent_low, "intent journal");
        let mut flight_low = inputs();
        flight_low.disk.flight_free_bytes = Some(DISK_HEADROOM_BYTES_MIN.saturating_sub(1));
        rejected(flight_low, "flight journal");
    }

    /// [INV-POST-03] Identical directories are probed once and share the measured value.
    #[test]
    fn identical_roots_are_probed_once() {
        let mut probes = 0_u64;
        let evidence =
            probe_disk_with(Path::new("/journal"), Some(Path::new("/journal")), |_dir| {
                probes = probes.saturating_add(1);
                Ok(42)
            })
            .expect("probe succeeds");
        assert_eq!(probes, 1);
        assert_eq!(evidence.intent_free_bytes, 42);
        assert_eq!(evidence.flight_free_bytes, Some(42));
        let distinct = probe_disk_with(Path::new("/journal"), Some(Path::new("/flight")), |_dir| {
            Ok(7)
        })
        .expect("probe succeeds");
        assert_eq!(distinct.intent_free_bytes, 7);
        assert_eq!(distinct.flight_free_bytes, Some(7));
    }

    /// [INV-POST-04] The `RLIMIT_CORE` target pins both soft and hard limits.
    #[test]
    fn core_limit_pins_soft_and_hard() {
        assert_eq!(
            core_limit(0),
            Rlimit {
                current: Some(0),
                maximum: Some(0)
            }
        );
        assert_eq!(core_limit(4096).maximum, Some(4096));
    }

    /// [INV-POST-01] A failing SHA-256 known-answer test blocks arming.
    #[test]
    fn kat_mismatch_fails() {
        assert_eq!(crypto_kat(), CryptoKat::Match);
        let mut kat = inputs();
        kat.crypto = CryptoKat::Mismatch;
        rejected(kat, "known-answer");
    }

    /// [INV-POST-01] [HAZ-POST-01] An absent or rejected audit chain never counts as verified.
    #[test]
    fn absent_audit_chain_with_flight_path_fails() {
        let mut absent = inputs();
        absent.audit = AuditChain::Absent;
        rejected(absent, "absent");
        let mut unverified = inputs();
        unverified.audit = AuditChain::Rejected;
        rejected(unverified, "checkpoint");
    }

    /// [INV-POST-02] Without a flight path the report records `absent`, not verified.
    #[test]
    fn absent_audit_chain_without_flight_path_is_recorded() {
        let mut none = inputs();
        none.audit = AuditChain::Absent;
        none.flight_path_requested = false;
        none.audit_key_requested = false;
        let report = check(&none).expect("absent chain is allowed without a flight path");
        assert_eq!(report.audit(), AuditChain::Absent);
        assert!(report.to_string().contains("audit=absent"));
    }

    /// [INV-POST-01] Capacity mismatches and zero engine bounds block arming.
    #[test]
    fn capacity_and_bounds_mismatch_fails() {
        let mut oversized = inputs();
        oversized.outbox_capacity = 65;
        rejected(oversized, "outbox capacity");
        let mut empty = inputs();
        empty.outbox_capacity = 0;
        rejected(empty, "outbox capacity");
        let mut no_slots = inputs();
        no_slots.active_slots_max = 0;
        rejected(no_slots, "engine bounds");
        let mut no_lease = inputs();
        no_lease.watchdog_lease_ns_max = 0;
        rejected(no_lease, "engine bounds");
    }

    /// [INV-POST-01] Clock domain and monotonicity are enforced.
    #[test]
    fn clock_domain_and_regression_fail() {
        let mut wall = inputs();
        wall.clock.domain = ClockDomain::Wall;
        rejected(wall, "monotonic");
        let mut regressed = inputs();
        regressed.clock.start = MonotonicNanos::new(20);
        regressed.clock.end = MonotonicNanos::new(10);
        rejected(regressed, "regressed");
    }

    /// [INV-POST-01] Key/path pairing is enforced before arming.
    #[test]
    fn pairing_mismatch_fails() {
        let mut unpaired = inputs();
        unpaired.audit_key_requested = false;
        rejected(unpaired, "supplied together");
    }

    /// [INV-POST-02] A passing report is one redacted line carrying bounds and outcomes.
    #[test]
    fn passing_report_is_one_redacted_line() {
        let report = check(&inputs()).expect("all checks pass");
        let line = report.to_string();
        assert!(!line.contains('\n'));
        for field in [
            "storage=journal_verified",
            "audit=fresh",
            "clock_domain=monotonic",
            "free_bytes_intent=16777216",
            "free_bytes_flight=16777216",
            "crypto_kat=match",
            "active_slots_max=64",
            "watchdog_lease_ns_max=1000000000",
            "outbox_capacity=16",
        ] {
            assert!(line.contains(field), "missing {field}: {line}");
        }
    }
}
