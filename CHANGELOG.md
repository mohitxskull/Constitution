# Changelog

All notable revisions to `CONSTITUTION.md` and the `reference/` workspace.

## Unreleased
- Squashed the flight-journal SQL migration history into a single `flight_0001_initial.sql` containing the audit and checkpoint schema, triggers and indexes, and removed the retired `flight_0002_audit.sql`/`flight_0003_checkpoint.sql`. Existing flight databases are intentionally incompatible and must be regenerated, not upgraded: in-place retrofit is not a conforming use, and `demo-migrate` fails closed on their recorded checksums or newer `user_version`.
- Product toolchain moved to Rust 1.100.1 (MSRV 1.100): two new Clippy lints fixed at the root, one changed trybuild snapshot regenerated, and the floating Miri nightly updated past the new MSRV.
- Added `cargo-vet` with Mozilla/Google/Bytecode Alliance audit imports (23 crates fully audited, 86 explicit exemptions) and wired `cargo vet --locked` into `verify`.
- Updated `cargo-deny` for 0.22.3 (the old `@=` package spec is rejected) and added `[SEC-08]` bans for SHA-1, MD5, MD4, DES, ECB and RC4.
- Added OpenSSH-based `release-sign`/`release-verify` for the release manifest; the private key and §22 approval remain external.
- Added `cargo careful` and AddressSanitizer steps to the nightly lane, scoped to `L0`/`L2b` and skipping the stable-pinned trybuild diagnostics.

## v4.1
- **Minor amendment:** §0.2 gains a normative enforcement-tag legend that defines, for `[rustc]`, `[clippy]`, `[rustdoc]`, `[deny]`, `[arch-gate]`, `[test]` and `[review]`, the executor, the evidence that counts and what failure looks like; tags on one rule are a union, `[review]` owns the semantic remainder a machine cannot decide, a `[review]`-only rule is certified by §22 sign-off and never reported as demonstrated, and `declared` in the `[GOV-07]` ledger is not proof.
- `[GOV-07]` now rejects empty promises: every rule tagged `[arch-gate]` or `[test]` must name an existing detector or registered lane, and a promised mechanism that does not exist is drift to implement or retag `[review]` in the same amendment.
- Clarifies existing requirements: no rule is removed or relaxed, and no architecture or artifact changes for conforming repositories.

## v4.0
- **Major scope amendment:** conformance is certified only for new systems - trees whose architecture, code and evidence are authored under this document from inception. In-place retrofit of a pre-existing tree is non-conforming and can never be certified, however much of it is later rewritten.
- Removed the existing-system path entirely: Stage 0 is now **Envelope & Contract** with no in-service baseline; `[CHAR-09]` keeps independent derivation from domain requirements and isolated validation; `[CHAR-12]` is a clean-build sequence from an empty repository; and `[CHAR-07]` no longer carries a migration-convergence protocol. `[GOV-05]` cutover/recovery rehearsal is removed and §22 no longer references it. Predecessor parity, cutover, rollback and recovery are operator concerns outside this document.
- §22 now requires the signed operating envelope, rejects conformance claims based on retrofit or on a tree predating the document, and check 2 asks for envelope deviations rather than baseline differences.
- Adopting repositories start from an empty tree and re-pin `CONSTITUTION_VERSION`. `bins/migrate` remains for the new system's own forward schema evolution (`[STOR-05]`, `[EXT-03]`).

## v3.0
- **Major amendment:** resolves seven internal contradictions. `[BLD-01]` now scopes the zero-proc-macro rule to product crates so isolated `xtask` tooling follows `[ARCH-06]`; `[SAFE-04]`/`[MEM-01]` restrict `BTreeMap`/`BTreeSet` to cold paths and require fixed-capacity hot-path indexes; `[MEM-02]` forbids wrapping generations and retires exhausted slots; `[NUM-01]` bans the complete operator set (`Add`..`Rem`, `Neg`, shifts and all assign variants) with `[LINT-03]`/§22 referencing it instead of duplicating it; `[LINT-01]` adds `unexpected_cfgs`, stack/type-size Clippy lints, environment-method bans, `Result::err`, and `hashbrown` collection bans while reconciling the `L2a` keyed-SipHash exception; §1.2 fixes the `adapter-<target>` artifact tree; and `[CLI-02]` renames the JSON envelope field `data` to `result`. `[LINT-03]` is reassigned by capability per `[LINT-05]`, and `[BUD-01]` now counts AST control-flow nesting rather than whitespace indentation.
- **New critical-systems rules:** `[MEM-09]` stack/type-size/layout budgets, `[MEM-10]` backpressure taxonomy, `[MEM-11]` drop safety, `[MEM-12]` lock hierarchy and cancel-safety proofs, `[NUM-07]` clock domains and suspend-aware monotonicity, `[NUM-08]` deterministic floating point, `[AUTH-05]` startup self-test before arming, `[SEC-06]` non-blocking telemetry, `[SEC-07]` bounded metric cardinality, `[SEC-08]` process hardening and banned crypto primitives, `[DOC-03]` machine-checked hazard/invariant traceability, `[BLD-05]` reproducible release builds, `[BLD-06]` pinned native verification tools, and `[DEP-04]` compile-time code execution allowlist.
- **Adoption:** `[CHAR-08]` adds Stage 0 (envelope and baseline) and `[CHAR-12]` defines the mechanical Stage 0 -> Stage 3 conversion sequence.
- **Self-consistency:** `CHANGELOG.md` joined the closed root set, `[ARCH-07]` names `sql/`/`resources/`, §14.2 drops `taplo`, `[MOD-08]` exempts operator-facing help/error prose and test-local fault-injection statements while owning its interpreter registry, `[DOC-01]` owns storage schema, `[CHAR-05]` covers the new zero-override invariants, `[CHAR-11]` makes rule IDs permanent, `[GOV-06]` requires self-verifying amendments, `[GOV-07]` adds an owner/evidence ledger per rule, and §22 no longer hard-codes the check count.
- **Reference convergence:** `reference/` now uses non-wrapping arena generations, a fixed-capacity zero-alloc command index, externalized runtime SQL artifacts with size budgets and digest manifests, AST-resolved artifact loading, a native `verify` lane with pinned `sqlite3`, machine-checked `[HAZ-*]`/`[INV-*]` traceability, a registry-remapped dual-binary reproducible release check, the full arithmetic Dylint operator set, the hardened Clippy configuration, and AST control-flow nesting depth enforcement; `bins/ctl` emits the `result` envelope field. The flight journal carries a keyed `[WIRE-05]` audit chain with a verified checkpoint, audit keys load only from `0600` files, and `[SEC-07]` metrics are bounded by closed label types and a hard series cap.

## v2.1
- Completed `[MOD-08]`: declared `sql/` and `resources/` artifact homes, limited embedding to languages with pinned native parsers, and made the literal ban an explicit §22 review item until a compiler late pass exists. Added the artifact inventory to the `[LINT-03]` specification.

## v2.0
- **Breaking amendment:** added `[MOD-08]` (foreign-language program text lives in native artifacts), `[NUM-06]` (single-owned semantic constants), `[STOR-07]` (checksummed migrations and bound statements), and `[CHAR-11]` (versioning policy). Relocated the magic-number ban from `[DOC-02]` to `[NUM-06]`, legalized declared native artifact directories in §1.2, added native artifact linting to the `verify` lane, and updated the §22 checklist. Adopting repositories must move embedded SQL/config into owned artifacts and introduce checksummed migrations.

## v1.9
- Added an executable `CONSTITUTION.md` integrity check for rule and section cross-references, after repairing two dangling references, and raised the reference test count to 77.
- Raised DST to 10,000 seeds with bit-exact replay of recorded actions after every step, and added an `xtask nightly` lane (sustained fuzzing, feature powerset, audit, mutation testing) that completed with zero surviving mutants and 42M fuzz executions.
- Added canonical engine state encoding, a sealed SQLite flight journal, and a `demo-replay` verifier wired into the reference workspace; replay rejects unsealed or divergent sessions.
- Added Kani proofs for bounded arithmetic, generational handle reuse, lease-bounded single-use claims and sealed terminal states; wired Miri for `L0`/`L2b` into the reference CI lane and mutation testing into an `xtask mutants` lane. All 60 core mutants are caught.
- Added a seeded `cargo-fuzz` target for the wire decoder, asserting accepted frames are canonical, with a smoke run in reference CI.
- Added manifested `cargo-public-api` snapshots for every library crate and an `xtask public-api` drift gate in CI; a live injected-line control confirmed it fails closed.
- Added `cargo deny check advisories` to the reference gate and an `xtask coverage` floor of 85% lines on production crates (measured 88.36%).
- Added [STOR-06], an opt-in SQLite simulation journal, canonical SHA-256 intents and four synchronized Unix process-crash tests. Repeated requests with matching IDs and parameters report zero new effects.
- Bound dispatch to a persisted intent and a single-use lease-backed handoff. Added failure-atomic outbox publication, a Ready lifecycle state and tests for all 20 state/event pairs. The reference event, bus, store and arming APIs changed.
- Restricted permit creation to the policy module and added compiler controls for sibling minting, construction, cloning, defaulting and reuse.
- Added [LINT-05] and moved Result method checks to Clippy. Added an isolated Dylint arithmetic pass and positive and negative compiler controls to reference CI.
- Replaced text line counting with Tokei file reports, crate totals and span-bounded inline test counts. Split the gate coordinator to meet the parent module limit.
- Added tooling-only `syn` and `proc-macro2` for Rust syntax checks and source locations. Removed detector and test file exemptions.
- Scoped Unicode-3.0 license admission to unicode-ident 1.0.27, pulled in by tooling.
- Added `cargo_metadata` to the tooling allowlist for locked workspace graph checks. Defined depth as four crates including endpoints and required production reachability.
- Allowed the `toml` parser in isolated `xtask` tooling. Replaced dependency name heuristics with structural manifest checks, including workspace aliases and target tables.
- Hardened fixture inventory checks against missing, duplicate, malformed and linked entries.
- Added operating baselines, hazard traceability, release evidence and recovery rehearsals.
- Distinguished build-up reviews, production merges and deployment approval in §22.
- Updated the reference pin and documented the limits of the demonstration gates.

## v1.8
- **Constitution hardening:** upgraded `[LINT-01]` `clippy.toml` with compiler-enforced `disallowed-types` (`HashMap`, `HashSet`) and `disallowed-methods` (`SystemTime::now`, `Instant::now`, `thread::sleep`, `process::exit`, `env::var`); clarified `[SEC-03]` so `L0` holds opaque key handles (`HsmKeyId`) while volatile-zeroizing secret wrappers (`zeroize`) live in `L2a`/`L3` (eliminating LLVM DSE hazards); standardized `completions generate <shell>` under `<bin> <noun> <verb>` in `[CLI-01]`; fixed remaining prefixed `bins/<project>-*` path leftovers.
- **Reference workspace fixes:** replaced dead-store-eliminated `SecretKey` in `L0` with `HsmKeyId` (`L0`) + `zeroize`-backed `SecretKey` (`L2a`); removed wildcard `_ =>` from `L0` `transition()`; enforced `0600` Unix permission checks on `--confirm-token-file`; added `"remediation"` and parse-error JSON formatting to `bins/ctl`; added `bins/ctl/build.rs` for full `--version` metadata (`[CLI-05]`) and `completions generate <shell>`; added `//! # Design Decisions` to library crates; purged remaining abbreviations (`cfg`, `msg`, `step_val`) and `.unwrap_or` on `TryFrom`.
- **Complete `xtask` & `arch-gate`:** replaced `Result<_, String>` with typed `xtask/src/error.rs`; split `arch-gate` into `gate/{manifest,source,tests}.rs`; enforced `--locked --offline` and full `--workspace --all-targets` clippy in `verify`/`ci`; added detectors + live-needle self-tests for `CONSTITUTION_VERSION` drift, `AGENTS.md`, untracked `fixtures/`, `L1`/`L2b` dependency isolation, orphan libraries, layer skeletons, `.ok()`/`.unwrap_or_default()`, `#[expect(dead_code)]`, `core::ops` arithmetic traits, `src/tests.rs`, and accurate prod/test/inline SLOC ceilings.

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
