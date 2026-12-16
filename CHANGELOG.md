# Changelog

All notable revisions to `CONSTITUTION.md` and the `reference/` workspace.

## v1.7
- Codified vetted CLI parsing in `[CLI-01]` (`clap` builder API with `default-features = false`, zero proc-macros, in `L3 bins/*` over hand-rolled `std::env::args()` loops).
- Migrated `reference/bins/ctl` to `clap` builder API, proving `reference/Cargo.lock`, `deny.toml` (`multiple-versions = "deny"`, licenses, sources), and `cargo-machete` against real external crates.io dependencies.

## v1.6
- Mandated per-crate `description = "..."` and workspace-inherited `readme = false`, `publish = false`, and `repository` in `[ARCH-08]` and `[LINT-03]`.
- Hardened `reference/` to full self-compliance: fixed duplicate public paths (`[MOD-06]`), added typed `bins/ctl/src/error.rs` eliminating `Result<_, String>` (`[ERR-02]`), added JSON string escaping in `bins/ctl/src/output.rs`, added executable doctests in `crates/core`, added `cargo xtask ci` with `--locked` on all Cargo invocations, and expanded `xtask/src/gate.rs` to dynamically scan all `engine-*`/`adapter-*` crates and enforce all `[LINT-03]` detectors with live-needle self-tests.

## v1.5
- **Contradictions resolved:** switched `L0` to `#![cfg_attr(not(test), no_std)]` with `[dev-dependencies]` support; banned `#[non_exhaustive]` on internal workspace enums for exhaustive matching; mandated manual redacted `impl fmt::Debug` on secrets; moved CLI confirmations to `--confirm-token-file`/FD; distinguished pre-allocated `&mut` buffer sinks from `&mut` out-parameters; specified external counting-allocator dev crate for `assert_zero_alloc`; separated operational `SafeHold` (exit `5`) from release `SIGABRT` (`134`) + external watchdog; scoped 12-entry cap to `src/` and `tests/`; scoped `multiple-versions = "deny"` to production (`cargo deny --exclude-dev check bans`, `allow-wildcard-paths = true`, `publish = false`); verified `fixtures/MANIFEST.sha256` via OS `sha256sum -c` in zero-dep `xtask`; separated one-time bootstrap from offline execution; reframed wall-clock timings as engineering targets.
- **Operability & assurance:** added Table of Contents, stable Rule IDs (`[CHAR-01]`..`[GOV-03]`) with enforcement tags, Interpretation Protocol, 3 Build-Up Conformance Stages, honest regulatory positioning (§0.1), `L1` `Entropy` port, keyed HMAC/Ed25519 signed audit checkpoints, in-code `//! # Threat Model`, `[INV-*]` traceability, HSM key custody lifecycle, release anti-rollback, multi-owner governance, and independent §22 certification.
- **Reference court & layout:** added compiling `reference/` workspace (`crates/core`, `crates/ports`, `crates/engine-control`, `crates/adapter-memory`, `crates/test-support`, `bins/ctl`, zero-dep `xtask` + self-tested `arch-gate`) passing `cargo xtask verify` and `quick` with exit `0`; standardized prefix-free crate/bin directories and `AGENTS.md`-only discovery.

## v1.4
- Established `.rs` code and compiler-checked comments (`//!`/`///`/`//`) as the sole source of truth; banned `docs/` trees, standalone ADRs, Markdown runbooks, and subcrate `README.md` files; added `missing_docs = "deny"`, `[workspace.lints.rustdoc]`, `cargo doc --document-private-items`, `.rs` specification-before-bodies planning, and executable-SLOC ceilings.

## v1.3
- Added concrete non-generic value-boundary Sans-IO engines (`Engine::step`), zero-`mod.rs` convention, single `tests/it.rs` integration binary per crate, compile-speed architecture (§12), de-monomorphization, generational `FixedArena`/`SlotId` blueprint, zero-macro `Error` blueprint, and long-term extensibility (§15).

## v1.2
- Purged legacy migration ratchets, `#[deprecated]` shims, silent `Result` discards, and flaky-test quarantines; added closed-world crate anatomy, formal naming grammar, zero-friction DX, and operator CLI contract.

## v1.1
- Generalized from trading-only vocabulary to mission-critical Rust domains, fixed the linear layer stack into a diamond sibling DAG, banned `unsafe` workspace-wide, and added NASA Power-of-10 / TigerStyle safety, DST, and `kani` verification.

## v1.0
- Initial baseline Rust Codebase Constitution.
