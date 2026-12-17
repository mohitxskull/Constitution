# Critical-Systems Rust Codebase Constitution

> **Status:** NORMATIVE · **Version:** 4.1 · **Governance:** repository owners (multi-party)
>
> The high-assurance architecture, safety, compile-speed, extensibility, and code-quality law for
> mission-critical Rust codebases. Priority order is absolute:
> **Safety > Correctness > Determinism > Performance > Developer & Operator Experience**.
> Code and its reviewed in-source comments are the **sole source of truth** — external
> documentation trees are forbidden. Every rule carries a stable ID (`[TAG-NN]`) and enforcement
> mechanism (`[rustc]`, `[clippy]`, `[rustdoc]`, `[arch-gate]`, `[deny]`, `[test]`, `[review]`).

## Table of Contents

- [§0. Charter, Scope, Conformance Stages & Protocols](#0-charter-scope-conformance-stages-and-protocols)
- [§1. Workspace, Crate DAG & Closed-World Anatomy](#1-workspace-crate-dag-and-closed-world-anatomy)
- [§2. Modules, Files & Formal Naming Grammar](#2-modules-files-and-formal-naming-grammar)
- [§3. Executable-SLOC Budgets & Structural Limits](#3-executable-sloc-budgets-and-structural-limits)
- [§4. Control Flow, Assertions, Types & De-Monomorphization](#4-control-flow-assertions-types-and-de-monomorphization)
- [§5. Authority, Safety Interlocks & Capability Types](#5-authority-safety-interlocks-and-capability-types)
- [§6. Errors](#6-errors)
- [§7. Numerics, Money, Physical Units & Time](#7-numerics-money-physical-units-and-time)
- [§8. Sans-IO State Machines, Watchdogs & Flight-Recorder Replay](#8-sans-io-state-machines-watchdogs-and-flight-recorder-replay)
- [§9. Persistence & Storage Durability](#9-persistence-and-storage-durability)
- [§10. Wire Protocols, Framing & Cryptographic Integrity](#10-wire-protocols-framing-and-cryptographic-integrity)
- [§11. Data-Oriented Memory, Generational Arenas & Edge Concurrency](#11-data-oriented-memory-generational-arenas-and-edge-concurrency)
- [§12. Compile-Speed Architecture & Feedback Loops](#12-compile-speed-architecture-and-feedback-loops)
- [§13. Verification, Deterministic Simulation & Formal Proofs](#13-verification-deterministic-simulation-and-formal-proofs)
- [§14. Lints, Formatting, `xtask` & Executable Architecture Gates](#14-lints-formatting-xtask-and-executable-architecture-gates)
- [§15. Long-Term Extensibility & Evolution Architecture](#15-long-term-extensibility-and-evolution-architecture)
- [§16. In-Code Single Source of Truth (Zero External Docs)](#16-in-code-single-source-of-truth-zero-external-docs)
- [§17. Dependencies & Supply Chain](#17-dependencies-and-supply-chain)
- [§18. Runtime Performance & Mechanical Sympathy](#18-runtime-performance-and-mechanical-sympathy)
- [§19. Observability, Threat Modeling, Secrets & Key Custody](#19-observability-threat-modeling-secrets-and-key-custody)
- [§20. Developer Experience (DX) & Operator CLI Experience](#20-developer-experience-dx-and-operator-cli-experience)
- [§21. Governance & Independent Assurance](#21-governance-and-independent-assurance)
- [§22. Independent Review & Certification Checklist](#22-independent-review-and-certification-checklist)

---

## 0. Charter, Scope, Conformance Stages and Protocols

### 0.1 Target critical systems and regulatory positioning

- **[CHAR-01] `[review]` High-consequence software domains:** This constitution governs new
  high-consequence Rust systems: trees whose architecture, code and evidence are authored under
  this document from inception. Conformance is certified only for such trees; a tree that
  predates this document is never the certification target, and in-place retrofit is not a
  conforming use. Software defects in scope cause capital loss, hardware destruction, mission
  failure, safety hazards, or security compromise:
  - *Financial, custody and market infrastructure:* trading and execution engines, ledgers,
    payment and clearing rails, settlement kernels, treasury and custody vaults.
  - *Defense, aerospace and autonomous systems:* flight and mission control, tactical C2,
    guidance and navigation, UAV/UGV/marine autonomy, sensor-fusion pipelines.
  - *Robotics and high-value hardware actuation:* industrial robotics, precision manufacturing
    and semiconductor tooling, satellite ground/payload control, optical and telecom hardware.
  - *Safety-critical infrastructure and control:* energy, grid and SCADA controllers, medical and
    laboratory instrumentation, rail and transit interlocking.
  - *Cryptographic and high-assurance security infrastructure:* HSM/KMS control planes, signing
    authorities, zero-trust policy engines, tamper-evident audit authorities.
- **[CHAR-02] `[review]` Software assurance vs regulatory certification:** This document is a
  **software architecture, implementation, and verification standard**, not a substitute for an
  external regulatory certification package. Systems subject to DO-178C, ISO 26262, IEC 62304, or
  FIPS 140-3 layer external regulatory artifacts (qualified compiler such as Ferrocene,
  hardware-in-the-loop object-code MC/DC coverage, tool-qualification packages, and accredited
  independent QA sign-off) atop this foundation.

### 0.2 Normative force and override taxonomy

#### Enforcement tag legend

Every rule's backticked tag group names its enforcement owners. The tags mean exactly:

| Tag | Executor | Evidence | Failure |
| :--- | :--- | :--- | :--- |
| `[rustc]` | Pinned stable compiler with `[workspace.lints.rust]` ([LINT-01]) | Compiler error or deny-level diagnostic on governed source, reproduced by a workspace build | Construct compiles, or the diagnostic is only warn/allow |
| `[clippy]` | Clippy with the [LINT-01] `Cargo.toml` and `clippy.toml` configuration under `-D warnings` | Clippy diagnostic for the configured lint, with a passing control where the rule requires one | Lint not enabled or suppressed without constitutional authority, or the violation passes |
| `[rustdoc]` | rustdoc via `cargo doc --workspace --no-deps --document-private-items` and `cargo test --doc` under `[workspace.lints.rustdoc]` | Rendered specification with resolving intra-doc links, or an executed doctest | Broken or private intra-doc link, undocumented item, or failing doctest |
| `[deny]` | `cargo deny` over the locked graph under `deny.toml` ([DEP-02], [DEP-03]) | Clean `bans`, `advisories`, `licenses` and `sources` run over the committed policy | Banned crate, license, source or advisory admitted, or the policy is missing |
| `[arch-gate]` | Self-tested `xtask arch-gate` ([LINT-03]) | Executable detector with a live-needle test that rejects a synthetic violation and accepts legitimate neighbours, reporting `[RULE-ID] path:line` | No detector or live needle, or a real violation the gate does not report |
| `[test]` | Executed suites and registered lanes (`nextest`, DST, `proptest`, `kani`, fuzzing, `trybuild`, crash matrix) | Named deterministic test that fails when the guarded behaviour is removed and passes when it is present | Missing, tautological, mock-count, sleeping, flaky or always-passing test |
| `[review]` | Independent reviewer ([CHAR-07]), never the author | Recorded §22 certification citing `[RULE-ID] path:line`, the failure mode considered and the decision | No recorded sign-off, author self-approval, or a claim contradicted by code or gate output |

Tags on one rule are a union: every listed owner must be satisfied, and one owner's evidence
never substitutes for another's. `[review]` is the residual owner for the semantic remainder a
machine cannot decide. A `[review]`-only rule is certified by §22 sign-off and is **never**
reported as demonstrated. `declared` in the [GOV-07] ledger is not proof: it records an open
promise and never counts as its discharge.

- **[CHAR-03] `[arch-gate]` Pinned constitution version:** Every adopting repository copies
  `CONSTITUTION.md` to repo root and records its pinned version in `xtask` so audits know the
  exact law version enforced.
- **[CHAR-04] `[arch-gate]` Code + comments are the sole source of truth:** 100% of architectural
  specs, domain glossaries, threat models, invariants, transition matrices, wire layouts,
  resource budgets, design rationales, and operator recovery procedures live inside `.rs` source
  files (`//!`, `///`, `//`), manifest `# Why:` comments, and compiled CLI `--help` / `Error`
  outputs (§16). Reviewers verify meaning against behavior. External `docs/` folders, standalone ADRs,
  Markdown runbooks, wikis, and subcrate `README.md` files are forbidden. This rule governs
  prose specifications; executable artifacts in other languages follow [MOD-08].
- **[CHAR-05] `[arch-gate]` Zero-override invariants vs scoped tool annotations:**
  - *Zero-override safety invariants* admit **no** waivers, suppressions, or allowlists:
    `unsafe_code = "forbid"`, diamond sibling DAG isolation, persist-before-effect, value-consumed
    capability permits, checked domain math, zero silent `Result` discards, zero `#[deprecated]`,
    zero `mod.rs` files, zero unmanifested native artifacts or unbound statements ([MOD-08],
    [STOR-07]), zero hot-path allocation ([MEM-01]), and non-wrapping arena generations
    ([MEM-02]).
  - *Scoped tool annotations* are permitted **only** where explicitly enumerated by this document:
    `#[expect(lint, reason = "...")]` (§14), `#[mutants::skip]` with an inline equivalence proof
    (§13), `#[ignore = "contract-lane"]` on live external probes (§13), and time-boxed 24h
    emergency containment (§21). Any other deviation requires amending `CONSTITUTION.md` first via
    multi-owner approval (§21).

### 0.3 Interpretation protocol and build-up conformance stages

- **[CHAR-06] `[review]` Interpretation & conflict resolution:** When two requirements appear to
  conflict or an external constraint blocks compliance: (1) apply the strictest safety-preserving
  reading per `Safety > Correctness > Determinism > Performance > DX`, (2) record the choice and
  rejected alternative in `//! # Design Decisions`, (3) **never** shrink test coverage, DST seeds,
  or safety assertions to satisfy a timing target, and (4) halt and escalate to repository owners
  before any irreversible architectural deviation.
- **[CHAR-07] `[review]` Operational protocols:**
  1. *Planning (`.rs` specification-before-bodies):* before writing function bodies for a new
     system or subsystem, commit a compiling `.rs` specification skeleton passing
     `cargo doc --workspace --no-deps --document-private-items`: `//! # Glossary` in `L0`,
     `//! # Threat Model` & `//! # Invariants` (`[INV-*]` IDs), `//! # Resource Budget`, state
     single-writer & transition tables, `const { assert!(...) }`, and documented signatures
     (`/// # Errors`, `# Panics`).
  2. *Decisions:* resolve every trade-off by the priority hierarchy and enforcement ladder
     (`Compile-Time Types > Compiler/Clippy/Rustdoc Lints > Executable Arch-Gate > Review`).
  3. *Adversarial review:* rubber-stamp approvals are forbidden. An **independent reviewer**
     (never the author) actively attempts to falsify invariants, cites `[RULE-ID] path:line`,
     states the failure mode, verifies tests fail when guarded logic is removed, and certifies
     the applicable §22 decision for the declared stage.
- **[CHAR-08] `[review]` Four conformance stages:** New builds progress through four verifiable
  milestones (Stage 0 is pre-code; zero legacy shims at any stage; **only Stage 3 is deployable
  to production**):
  - *Stage 0 — Envelope & Contract:* record planned deployment configurations, trust boundaries,
    external effects, load limits and recovery dependencies, seed `[HAZ-*]`/`[INV-*]` IDs, and
    write the `L0` glossary plus the config schema. Exit: a signed operating-envelope record
    ([CHAR-09]).
  - *Stage 1 — Kernel & Gate:* `xtask` + self-tested `arch-gate`, `L0 core`, `L1 ports`, `L2b`
    concrete engines, unit + `proptest` + DST green.
  - *Stage 2 — Runtime, Persistence & Replay:* `L2a` adapters, `L3` binaries, durability tests,
    keyed audit chain, flight-recorder bit-exact replay, and CLI contracts green.
  - *Stage 3 — Production Release Conformance:* Stage 2 + Miri, `kani` proofs, `trybuild`,
    `cargo-mutants`, fuzzing, `kill -9` crash matrix, `[INV-*]` traceability audit, and
    a complete `release` run (§14.2), and independent §22 sign-off.

### 0.4 New-system adoption and evidence of risk control

- **[CHAR-09] `[review][test]` Establish the operating envelope first.** Identify planned
  deployment configurations, trust boundaries, external effects, load limits and recovery
  dependencies. Derive expected outcomes independently from domain requirements and validate on
  isolated copies with external effects disabled.
- **[CHAR-10] `[review][test]` Trace hazards through recovery.** In the owning module's
  `//! # Invariants`, give each credible loss scenario a stable `[HAZ-<DOMAIN>-NN]` ID.
  Consider missing, duplicated, late and reordered effects and shared dependency failures.
  Record the trigger, unacceptable outcome, assumptions, `[INV-*]` control, enforcing Rust
  item, observable failure signal, safe response and conditions for resuming. For timed
  responses specify the clock, start event, deadline and rationale. Link positive and fault
  tests by name. Exercise the boundary and the first violation. Reviewers trace each scenario
  to its tests and back, challenge assumptions and record residual risk and its owner.
  An unverified assumption needed for safety blocks release. Owners cannot waive a rule.

  Example for a ledger — `[HAZ-LEDGER-01]` covers a lost acknowledgement after settlement.
  `[INV-LEDGER-01]` permits at most one debit per transfer ID. At the acknowledgement
  deadline enter `Ambiguous`. Restart from durable intent, inject a late acknowledgement
  and verify one debit, no second dispatch and reconciliation against the settlement record.
  If that record is unavailable, keep the transfer blocked and expose its status to the operator.
- **[CHAR-12] `[review][test]` Mechanical build sequence:** Build a new system from an empty
  repository in this order, never skipping a stage: (0) envelope and contract ([CHAR-09]);
  (1) `L0` glossary, invariants, domain types, math and FSM; (2) `xtask` + `arch-gate` on the
  empty skeleton; (3) `L1` ports and `L2b` Sans-IO engines behind `step()`; (4) `L2a` adapters
  and `L3` binaries; (5) durability, replay and CLI contracts; (6) close §14.2 lanes and §22
  evidence. Each stage lands as its own reviewed change with exit evidence; a later stage never
  weakens an earlier gate.

### 0.5 Versioning and amendment policy

- **[CHAR-11] `[review]` Certification-invalidating versions:** The header version is the law
  edition, mirrored in `xtask` and `CHANGELOG.md`. A **major** version removes or relaxes a rule,
  changes a rule's meaning, or invalidates a completed §22 certification because conforming
  repositories must change architecture or artifacts. A **minor** version adds or clarifies
  requirements that a conforming repository already satisfies, including reference repairs.
  Amendments follow §21 owner review and record their version rationale in `CHANGELOG.md`.
  Rule IDs are permanent: an ID is never reused or renumbered, a retired rule remains
  documented as retired with its ID, and a new rule takes the next free number in its
  namespace.

---

## 1. Workspace, Crate DAG and Closed-World Anatomy

### 1.1 Diamond dependency graph, `L0` compiler lock, and value-boundary Sans-IO

```text
                  ┌───────────────────────────────────────┐
                  │ L3  bins/<role>                       │  composition roots: CLI/config, arenas,
                  │     (package: <project>-<role>)       │  pumping events <-> Outbox <-> adapters
                  └───────────────────┬───────────────────┘
                           depends    │    depends
                     ┌────────────────┴────────────────┐
                     ▼                                 ▼
  ┌─────────────────────────────────────┐   ┌─────────────────────────────────────┐
  │ L2a crates/adapter-*                │   │ L2b crates/engine-*                 │
  │     (package: <project>-adapter-*)  │   │     (package: <project>-engine-*)   │
  │     wire/DB DTOs, codecs, drivers   │   │     step(now, event, &mut outbox)   │
  └──────────────────┬──────────────────┘   └──────────────────┬──────────────────┘
                     │      STRICT SIBLINGS: neither may       │
                     │      depend on the other                │
                     └────────────────┬────────────────┬───────┘
                                      ▼                ▼
                  ┌───────────────────────────────────────┐
                  │ L1  crates/ports                      │  synchronous envelopes, adapter driver
                  └───────────────────┬───────────────────┘  contracts, Crypto & Entropy traits
                                      ▼
                  ┌───────────────────────────────────────┐
                  │ L0  crates/core                       │  #![cfg_attr(not(test), no_std)] (+alloc)
                  └───────────────────────────────────────┘  EMPTY [dependencies]: types, math, FSM
```

- **[ARCH-01] `[rustc][arch-gate]` `L0 core` compiler lock:** `crates/core/src/lib.rs`
  starts with `#![cfg_attr(not(test), no_std)]` (`extern crate alloc;` permitted for ordered
  cold-path containers like `BTreeMap` ([SAFE-04]) and pre-allocated `Vec`), and its
  **`[dependencies]` table is empty**. `rustc` natively makes `std::fs`, `std::net`, `std::env`, `std::thread`,
  `std::process`, `std::time::Instant::now`, `println!`, and `RandomState` `HashMap`
  uncompilable in production `L0` builds. (`[dev-dependencies]` may include `proptest` and `trybuild`;
  `#[cfg(kani)]` harnesses are compiled by `cargo kani`.)
- **[ARCH-02] `[arch-gate]` Proc-macro-free synchronous `L1` & `L2b`:** Neither `L1 ports` nor
  `L2b engines` depends on `serde`, `clap`, `sqlx`, `tokio`, `thiserror`, or any proc-macro or
  I/O crate in `[dependencies]`. `L1` depends only on `L0`; `L2b` depends only on `L0` and `L1`.
- **[ARCH-03] `[rustc][review]` Concrete value-boundary Sans-IO engines:** `L2b` engines are
  **concrete non-generic structs** (`pub struct Engine`), never hyper-generic
  `Engine<S: Store, B: Bus, C: Clock, W: Watchdog>`. Time (`MonotonicNanos`) and inbound events
  enter `step()` as values and outbound intents push into a pre-allocated `&mut Outbox`:

```rust
/// Concrete non-generic L2b kernel: compiled once by LLVM, zero I/O mocks required.
impl Engine {
    /// Advance deterministic engine state by one inbound event without dynamic allocation.
    pub fn step(
        &mut self,
        now_mono_ns: MonotonicNanos,
        input: InboundEvent,
        outbox: &mut Outbox,
    ) -> Result<(), Error> {
        // Pure deterministic validation, interlock checks, arena updates, and outbox pushes.
        ...
    }
}
```

  `L1 ports` traits are reserved strictly for **(a) uniform adapter driver contracts wired only
  at `L3 bins/*`** and **(b) synchronous horizontal capability providers** (`SignatureVerifier`,
  `Entropy`, or `&dyn SnapshotReader` when working sets exceed RAM).
- **[ARCH-04] `[arch-gate]` Strict sibling isolation & zero leaked types:** `L2a adapters` and
  `L2b engines` **never depend on each other**. `L0`, `L1`, and `L2b` never expose external
  dependency types in public signatures; `serde` wire/DB DTOs live solely in `L2a
  adapter-*/src/codec.rs` and convert to `L0` types via validated `TryFrom`.
- **[ARCH-05] `[arch-gate]` Thin `L3` composition roots & single authority:** `bins/*` wire
  adapters and engines, parse CLI/config, init telemetry, and own process lifecycle — zero
  business logic. Every production library has at least one direct production consumer
  in the workspace, and no library depends on a binary. Exactly one component owns each authority
  (command admission, interlock/halt state, lease, status projection, policy approval, audit
  append).

### 1.2 Closed-world repository and internal crate anatomy

```text
<repo-root>/                         # CLOSED ROOT SET — no stray files, scripts, or folders
├── .cargo/
│   └── config.toml                  # static fast linker (mold/wild/lld); prevents cache thrash
├── .gitignore                       # build outputs and OS artifacts only
├── Cargo.toml                       # virtual workspace: edition = "2024", rust-version, deps, lints
├── Cargo.lock                       # committed and enforced via --locked
├── rust-toolchain.toml              # pinned stable compiler channel + rustfmt, clippy
├── rustfmt.toml                     # max_width = 100, edition = "2024"
├── clippy.toml                      # function line (80), arg (5), complexity (15), test thresholds
├── deny.toml                        # cargo-deny: licenses, advisories, prod multiple-versions=deny
├── CONSTITUTION.md                  # sole normative architectural and code-quality law
├── CHANGELOG.md                     # per-edition deltas and version rationale ([CHAR-11])
├── AGENTS.md                        # 3-line auto-binding pointer to CONSTITUTION.md
├── README.md                        # <= 50 lines: system identity + cargo xtask commands ONLY
├── bins/                            # L3 deployment binaries (prefix-free dirs; pkg: <project>-<role>)
│   ├── controller/                  # live hardware / ledger / execution daemon
│   │   ├── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   │   └── tests/{it.rs, it/<noun>.rs}
│   ├── ctl/                         # operator CLI (compiled recovery help; zero daemon stack)
│   │   ├── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   │   └── tests/{it.rs, it/<noun>.rs}
│   ├── replay/                      # bit-exact offline flight-recorder replay binary
│   └── migrate/                     # offline schema/state migration & backup verifier
├── crates/                          # flat prefix-free library dirs (ZERO .md files)
│   ├── core/                        # L0 #![cfg_attr(not(test), no_std)] zero-dep (pkg: <project>-core)
│   │   └── src/{lib.rs, error.rs, id.rs, unit.rs, time.rs, arena.rs, policy.rs, <entity>.rs}
│   ├── ports/                       # L1 synchronous envelopes, driver, Crypto & Entropy traits
│   │   └── src/{lib.rs, error.rs, event.rs, outbox.rs, store.rs, bus.rs, crypto.rs, entropy.rs}
│   ├── engine-<domain>/             # L2b concrete synchronous Sans-IO kernel
│   │   └── src/{lib.rs, error.rs, config.rs, state.rs, step.rs, interlock.rs, reconcile.rs}
│   ├── adapter-<target>/            # L2a external wire/DB/bus adapter (codec.rs owns wire spec)
│   │   ├── migrations/              # numbered DDL migrations; zero .md
│   │   ├── sql/                     # named runtime statements with bound parameters; zero .md
│   │   ├── resources/               # embedded JSON/TOML documents with pinned parsers; zero .md
│   │   └── src/{lib.rs, error.rs, config.rs, codec.rs, driver.rs, schema.rs}
│   └── test-support/                # dev-only fakes, contract suites, DST, zero-alloc gate
├── xtask/                           # isolated workspace gate & automation binary
├── assurance/                       # isolated compiler-lint workspace (outside the product workspace)
├── fuzz/                            # cargo-fuzz targets + fuzz/corpus/<target>/
├── benches/                         # deterministic instruction-count & latency benchmarks
└── fixtures/                        # golden wire/hash/replay vectors + MANIFEST.sha256
```

- **[ARCH-06] `[arch-gate]` Closed root, isolated `xtask`, & `build.rs` ban:** Unlisted root
  files, stray dotfiles, Makefiles, shell scripts, `docs/` folders, and `.md` files inside any
  subdirectory fail `arch-gate`. Optional `deploy/` holds provisioning manifests only; optional
  `vendor/` holds vendored crates for air-gapped builds; optional `supply-chain/` holds `cargo-vet`
  audit data; optional `assurance/` holds an isolated compiler-lint workspace. Keep `xtask`
  isolated from product crates.
  Limit direct runtime dependencies to the default registry's `toml`, `cargo_metadata`,
  `syn`, `proc-macro2` and `serde_json` for manifests, Cargo resolution, Rust syntax,
  source locations and machine-readable tool reports, subject to §17. Verify `fixtures/MANIFEST.sha256` via OS `sha256sum -c`
  / `shasum -a 256 -c`, never hand-rolling crypto. `build.rs` is banned in `crates/*`; `bins/*`
  may use a minimal `build.rs` strictly for Git SHA / toolchain metadata with
  `cargo::rerun-if-changed=.git/HEAD`. Native-language artifacts are permitted only in
  directories declared by §1.2, carry their canonical extension, and are covered by a checked
  inventory. `.md` files remain forbidden everywhere outside the root.
- **[ARCH-07] `[arch-gate]` Mandatory layer skeletons & prefix-free folders:** Folder names
  under `crates/` and `bins/` are prefix-free (`crates/core`, `crates/ports`,
  `crates/engine-<noun>`, `crates/adapter-<target>`, `crates/test-support`, `bins/<role>`) while
  `Cargo.toml` `package.name` uses `<project>-<folder>` (preventing `::core` shadowing and
  binary name collisions). Every fallible crate puts its single error taxonomy in `src/error.rs`;
  `L2a` separates `config.rs`, `codec.rs`, `driver.rs` (or `client.rs`), `error.rs`, and
  `schema.rs` plus `migrations/`, `sql/` and `resources/` when the target persists state or owns
  native artifacts; `L2b`
  separates `config.rs`, `state.rs`, `step.rs`, `interlock.rs`, `reconcile.rs`, `error.rs`; `L3`
  separates `main.rs` (<= 50 SLOC), `cli.rs`, `config.rs`, `run.rs`, `output.rs`.
- **[ARCH-08] `[arch-gate]` Workspace inheritance, crate metadata & automatic discovery:** Root
  `Cargo.toml` owns `edition = "2024"`, `rust-version`, `version`, `license`, `repository`,
  `publish = false`, `[workspace.dependencies]`, and `[workspace.lints]`; members inherit via
  `.workspace = true`, and every member crate defines a concise one-line `description = "..."`
  and `readme = false` in `[package]`. `AGENTS.md` holds only a 3-line binding pointer to
  `CONSTITUTION.md`. Root `README.md` is capped at **<= 50 lines** (system identity +
  `cargo xtask` commands only).

### 1.3 Binaries and feature isolation

- **[ARCH-09] `[arch-gate][review]` Role-isolated binaries & disjoint features:** One binary per
  deployment role (`ctl` never links live daemon/hardware stacks; `controller` never compiles
  simulation harnesses). Disjoint features (`live-io`, `sim`) are built and linted in **separate
  Cargo invocations**. Set `default-features = false` everywhere supported. Features are strictly
  additive and confined to `bins/*` and adapter selection (`#[cfg(feature)]` forbidden in `core`,
  `ports`, `engines`). `cargo hack --feature-powerset` runs nightly; `workspace-hack` is banned.

### 1.4 Wide-and-shallow DAG topology and crate split/merge triggers

- **[ARCH-10] `[arch-gate][review]` DAG depth `<= 4` & split/merge criteria:** Internal crate
  production dependency chains contain at most four crates (three edges), counting both
  endpoints. Measure the longest path from each binary, including optional and target-specific
  normal edges. Shorter paths do not excuse deeper ones. The four layers
  (`core -> ports -> adapter/engine -> bin`) allow multi-core
  Cargo `.rmeta` pipelining. Split a crate when external dependency sets diverge,
  blast radii/authorities diverge, or executable SLOC exceeds **12,000** and bottlenecks
  `cargo build --timings`. Merge same-layer sibling crates that change in lockstep, require
  orphan-rule wrappers, or sit under ~300 SLOC with one consumer and no isolated dependency.

---

## 2. Modules, Files and Formal Naming Grammar

### 2.1 Zero-exception module convention

- **[MOD-01] `[arch-gate]` Zero `mod.rs` anywhere in the repository:** `find . -name mod.rs`
  must return **zero** files. Production modules use `src/x.rs` + `src/x/<child>.rs`; multi-file
  unit-test subtrees use `src/x/tests.rs` + `src/x/tests/<case>.rs`; crate integration tests use
  a single root `tests/it.rs` (`mod it { mod <topic>; }`) + `tests/it/<topic>.rs`. Standalone
  `src/tests.rs` at crate root is forbidden.

### 2.2 Thin module roots, depth and directory ceilings

- **[MOD-02] `[arch-gate]` Thin module roots:** `lib.rs` and any parent `x.rs` owning an `x/`
  directory contain only `//!` docs, `mod` declarations, and deliberate facade `pub use` exports
  — **<= 100 executable SLOC** (`main.rs` **<= 50 SLOC**).
- **[MOD-03] `[arch-gate]` Bounded nesting:** Directory depth below `<crate>/src/` is `<= 3`.
- **[MOD-04] `[arch-gate]` 12-entry cap inside source & test directories:** Every directory
  beneath `src/` and `tests/` holds **<= 12 entries** (`<repo-root>/` is governed by the closed
  root whitelist, `crates/` is flat, and `fixtures/`/`fuzz/corpus/` hold data vectors). Repeated
  directory names are valid only when parent paths disambiguate them immediately.

### 2.3 Formal naming grammar and lexical symmetry

- **[NAM-01] `[arch-gate]` Banned weasel & vague OOP words:** The tokens `util`, `utils`,
  `helper`, `helpers`, `common`, `shared`, `misc`, `base`, `manager`, `handler`, `processor`,
  `service`, `data`, `info`, `obj`, `val`, `tmp`, `temp`, `new2`, and `v2` are forbidden in
  crate, directory, file, module, trait, type, and variable names. Name every item for its exact
  domain invariant or physical role (`AdmissionGate`, `WatchdogLease`, `CanFrameCodec`).
- **[NAM-02] `[review]` Ubiquitous glossary & zero ad-hoc abbreviations:** Every domain noun in
  `crates/core/src/lib.rs` (`//! # Glossary`) uses **one exact word** across Rust types, SQL
  columns, wire JSON keys, CLI flags, and metrics. Ad-hoc abbreviations (`cfg`/`conf`, `ctx`,
  `msg`, `tx`/`txn`, `src`/`dst`, `idx`, `cnt`, `sz`) are forbidden (`config`, `context`,
  `message`, `transaction`, `source`/`target`, `index`, `count`, `size_bytes`; loop indices
  `i`/`j` in tight slice math are the sole exception).
- **[NAM-03] `[arch-gate][review]` Singular/plural, symmetry, unit suffixes & top-down order:**
  Files, structs, enums, traits, and type aliases are **singular** (`error.rs`, `command.rs`);
  sibling-group directories and collection variables are **plural** (`policies/`,
  `active_leases`); action-only leaves use a singular verb (`reconcile.rs`). Pair opposites
  symmetrically (`source`/`target`, `encode`/`decode`, `admit`/`abort`, `arm`/`disarm`,
  `acquire`/`release`, `persist`/`recover`, `min`/`max`). Append units and bounds big-endian
  (`latency_us_p99`, `latency_us_max`, `frame_bytes_len`). Use UpperCamelCase for acronyms
  (`CanFrame`, `HsmKeyId`, `UtcTimestamp`). Order every `.rs` file top-down: (1) `//!` docs,
  (2) `use` imports, (3) constants & `const { assert! }`, (4) public types, (5) inherent then
  trait `impl`s, (6) private helpers, (7) `#[cfg(test)] mod tests`.

### 2.4 Placement, imports, visibility and hygiene

- **[MOD-05] `[review]` Single owner for helpers:** Cross-cutting helpers have one owner module;
  duplication is allowed across at most two symmetric sites marked `// Keep in sync with <path>`.
- **[MOD-06] `[arch-gate]` Import grouping & single public path:** Group imports in order
  `core`/`alloc`/`std`, external crates, workspace crates, `crate::`, `super::`, `self::`. Ban
  production glob imports (`use super::*` allowed in `#[cfg(test)]`). Every `pub` item in a
  crate has **exactly one** public path (`prelude` modules, `pub use foo::*`, re-exporting
  third-party types, and compatibility aliases are forbidden; mark deliberate facade exports from
  `pub(crate)` submodules with `#[doc(inline)]`). Ban cyclic sibling modules.
- **[MOD-07] `[rustc][arch-gate][review]` Minimal visibility & clean tree:** Private by default; escalate
  `pub(super)` -> `pub(crate)` -> `pub`. Domain structs keep private fields behind `new`/`try_new`
  and getters without `get_` (public fields allowed only on crate-private adapter `codec.rs`
  DTOs). Generated code builds into `OUT_DIR` (never committed). Require a real, flat
  `fixtures/` directory containing only regular files, including `MANIFEST.sha256` and at
  least one vector. Reject symbolic links. Each manifest line contains 64 hexadecimal
  SHA-256 digits, two ASCII spaces and one filename (ASCII letters, digits, dots, underscores
  and hyphens, excluding `.`, `..` and `-`). Require exactly one entry per vector and no
  others. Reject malformed or duplicate entries before checking every digest. Exclude the
  manifest itself. Config parses once at startup in `bins/*/src/config.rs`;
  `std::env::var` outside `bins/*` is forbidden.
- **[MOD-08] `[arch-gate][test][review]` Foreign-language program text stays in native artifacts:**
  Rust source contains no foreign-language program text outside comments, except
  operator-facing `--help`/`after_help`/`Error` `Display` text and documented CLI examples
  ([CLI-02], [CLI-03]), which are inert prose. SQL, JSON or TOML text that a runtime
  interpreter parses or executes lives in a file with that language's canonical extension in a
  §1.2-declared directory under its owning crate, is loaded with
  `include_str!`/`include_bytes!` into one named `const`, and never appears as a string
  literal or macro-embedded payload. The interpreter entry points are owned by this table and
  extend only by amending it: `rusqlite::{execute, execute_batch, query_row, prepare}` for
  `sql`; `serde_json::{from_str, from_slice}` for `json`; `toml::from_str` for `toml`.
  Test-only fault-injection statements that deliberately corrupt a schema to prove rejection
  are exempt while local to the test that observes their effect. Other languages require a pinned native parser declared
  in §14.2 before they may be embedded. Inert golden bytes stay in `fixtures/` under [MOD-07].
  Production artifacts are immutable at runtime, size-bounded, and versioned with the binary.
  Rust tests in the owning crate parse every JSON/TOML document and prepare every SQL
  statement against the migrated schema before first use. `verify` runs each artifact through
  its native parser or formatter. `arch-gate` checks the artifact inventory, extension
  mapping and loading path ([LINT-03]). Each artifact is size-capped per file and per
  directory in the owning crate's `//! # Resource Budget`, and every `sql/`/`resources/`
  directory carries a `MANIFEST.sha256` verified like `fixtures/` ([MOD-07]); a changed
  artifact updates its digest in the same diff.
  Detecting literal arguments at interpreter entry points requires resolved types. Until a
  compiler late pass with positive and negative controls enforces it, an independent reviewer
  inspects every declared interpreter entry point and certifies the result in §22. Record the
  uncovered cases and owner under [LINT-05]. Executable shell artifacts are excluded:
  [SEC-04] governs process invocation.

---

## 3. Executable-SLOC Budgets and Structural Limits

- **[BUD-01] `[clippy][arch-gate]` Immutable SLOC & structural ceilings:** Rust line budgets
  count **executable non-comment, non-blank lines (SLOC)** so thorough `//!`/`///` specifications
  are never penalized or truncated to pass a line counter. Use pinned Tokei Rust code counts
  per file and sum them by owning crate, including tests and build scripts. Check the complete
  file inventory against the report. Reject missing, duplicate or inaccurate metrics.
  Apply the 100-line parent budget to `lib.rs` and source files with a sibling module
  directory. Dedicated test files use the test budget. For each inline `#[cfg(test)] mod`,
  count distinct token-bearing lines from the opening through closing brace, excluding
  comments. Measure functions with Clippy's `too_many_lines` lint. Control-flow nesting depth
  counts nested AST control-flow nodes (`if`, `match`, `loop`, `for`, `while`), never
  whitespace indentation, which `rustfmt` owns.

| Unit | Hard Ceiling | Target | Enforcer |
| :--- | :---: | :---: | :--- |
| Executable SLOC per function | **80** | <= 50 | `clippy.toml` |
| Executable SLOC in binary `main.rs` | **50** | <= 35 | `arch-gate` |
| Executable SLOC in thin module root (`lib.rs`, parent `x.rs`) | **100** | <= 60 | `arch-gate` |
| Executable SLOC per production leaf file | **500** | <= 350 | `arch-gate` |
| Executable SLOC per crate (split threshold, §1.4) | **12,000** | <= 8,000 | `arch-gate` |
| Executable SLOC in inline `#[cfg(test)]` block | **150** | <= 100 | `arch-gate` |
| Executable SLOC per dedicated test file (`tests.rs`, `tests/it/*.rs`) | **800** | <= 600 | `arch-gate` |
| Root `README.md` total lines | **50** | <= 35 | `arch-gate` |
| Integration test binaries per crate (`tests/it.rs`) | **1** | 1 | `arch-gate` |
| Internal crate DAG depth (`L0` -> `L3`) | **4** | <= 4 | `arch-gate` |
| Source column width (`rustfmt.toml`) | **100** | <= 100 | `rustfmt` |
| Entries per directory under `src/` and `tests/` | **12** | <= 9 | `arch-gate` |
| Directory depth below `<crate>/src/` | **3** | <= 2 | `arch-gate` |
| Parameters per function | **5** | <= 3 | `clippy.toml` |
| Cognitive complexity per function | **15** | <= 10 | `clippy.toml` |
| Control-flow AST nesting depth | **3** | <= 2 | `arch-gate` |

---

## 4. Control Flow, Assertions, Types and De-Monomorphization

### 4.1 NASA Power-of-10 control flow and deterministic collections

- **[SAFE-01] `[arch-gate][review]` Zero recursion:** Direct and mutual recursion are forbidden
  in production code; use iterative loops with fixed-capacity explicit stacks.
- **[SAFE-02] `[review]` Bound everything:** Every loop, retry budget, queue, channel, cache,
  batch drain, and decoded collection carries an explicit constant or startup-validated cap.
  Long-running event loops assert progress/watchdog invariants every tick.
- **[SAFE-03] `[review]` Push `if`s up and `for`s down:** Centralize branching in parent
  orchestrators; keep leaf functions pure, branch-free, and operating over pre-validated slices.
  State invariants positively (`index < count`, never `!(index >= count)`), making both positive
  (valid) and negative (rejected) spaces explicit.
- **[SAFE-04] `[rustc][arch-gate]` Deterministic collections & HashDoS boundary:** Unordered
  `std::collections::{HashMap, HashSet}` (`RandomState`) are forbidden in `L0 core` (enforced by
  `#![cfg_attr(not(test), no_std)]`) and `L2b engines` (enforced by `arch-gate`). `BTreeMap` and
  `BTreeSet` are permitted only on cold/control-plane paths (startup, `L2a` adapters, `L3`
  binaries, reconciliation, tests) and in pure `L0` functions outside `step()`/`transition()`.
  Zero-alloc hot paths use pre-allocated fixed-capacity storage only: `FixedArena` handles
  (§11.1), an open-addressed index table sized at startup, a fixed-capacity sorted `Vec` for
  small bounded N, or intrusive arena indices. A `BTreeMap` node allocates on insertion and is
  therefore forbidden inside hot-path `step()`/`transition()` ([MEM-01]). Untrusted external
  ingress maps in `L2a` use `BTreeMap` or a DoS-resistant keyed SipHash map annotated with a
  reasoned `#[expect(clippy::disallowed_types)]`.

### 4.2 Assertions versus operational errors

- **[SAFE-05] `[clippy][review]` Strict fault dichotomy:**
  - *Operational errors* (I/O failure, timeout, disk full, corrupt wire frame, hardware NACK,
    rate limit, policy denial) return typed `Result<T, E>` and never panic.
  - *Programmer bugs / corrupt internal invariants* fail-stop immediately via release-active
    `assert!` (never `debug_assert!` alone for safety invariants) so corrupt state aborts via
    `SIGABRT` (`134`) rather than corrupting capital or hardware (§8, §11.3).
- **[SAFE-06] `[review]` Pair & compile-time assertions:** Assert critical invariants at two
  independent boundaries (before write and after read; producer and consumer). Split compound
  checks (`assert!(a); assert!(b);`), enforce constant/layout invariants via
  `const { assert!(...) }`, and bind variables at the narrowest block scope.

### 4.3 Strong types and typestates

- **[SAFE-07] `[rustc][review]` Parse, don't validate:** Valid state is a type invariant (`new`
  only when all inputs are valid by type; `try_new` returning `Result` otherwise). Wrap every ID,
  account, sequence number, SI unit, monetary amount, and key handle in a newtype; ban raw
  `String` IDs in domain types.
- **[SAFE-08] `[rustc]` Typestate lifecycles:** Encode hardware/session legality in type
  parameters (`Actuator<Disarmed> -> Actuator<Armed>`) so illegal sequences fail to compile.
- **[SAFE-09] `[rustc][review]` Closed internal enums & algebraic modeling:** Ban boolean
  parameters (`fn actuate(cmd, true)`) and string tags in favor of enums; replace co-dependent
  `Option` fields with sum types. **Internal workspace enums (`L0`/`L1`/`L2b`) omit
  `#[non_exhaustive]`** so cross-crate matches remain 100% exhaustive without `_ =>` wildcards
  (§15); apply `#[non_exhaustive]` *only* on externally published SDK crates. Map external wire
  status codes one-by-one without wildcards collapsing unknown values (`Unknown`/`Ambiguous` with
  1 test per documented status).
- **[SAFE-10] `[clippy][review]` Derive & conversion grammar:** Derive order: `Debug, Clone,
  Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default`. Public types implement `Debug` (manual
  redacted `Debug` on secrets, §19); operator-facing types implement `Display`. `as_` = borrow,
  `to_` = allocating/computed, `into_` = owning; fallible conversions use `TryFrom`.

### 4.4 Functions, traits, de-monomorphization and macros

- **[SAFE-11] `[clippy][review]` Function shape & `&mut` sink distinction:** <= 5 parameters,
  guard clauses first, <= 3 nesting levels, `&self` unless mutation is required, and `#[must_use]`
  on pure values, builders, tokens, and guards. Return computed values rather than using `&mut`
  out-parameters — **except** pre-allocated caller-owned buffer/sink parameters (`&mut Outbox`,
  `&mut Vec<u8>`, `&mut fmt::Formatter`) required for zero-allocation hot paths and standard
  formatting traits.
- **[SAFE-12] `[review]` De-monomorphization & `#[inline]` discipline:** Any generic function
  over **15 SLOC** whose body does not depend continuously on `T` converts at entry and delegates
  to a non-generic inner function:

```rust
pub fn load_manifest<P: AsRef<Path>>(path: P) -> Result<Manifest, Error> {
    load_manifest_inner(path.as_ref()) // thin monomorphized wrapper; heavy body compiles once
}

fn load_manifest_inner(path: &Path) -> Result<Manifest, Error> {
    ...
}
```

  Cross-crate `#[inline]` / `#[inline(always)]` is forbidden without a committed benchmark proof.
- **[SAFE-13] `[arch-gate][review]` Traits & macros:** Seal public traits (`private::Sealed`)
  where external impls could break invariants; ban silent no-op default methods; pair `L1` driver
  traits with contract-tested fakes in `crates/test-support`. `L0`/`L1`/`L2b` contain zero
  `async fn` and zero proc-macros; `L2a` async traits prefer `fn f(&self, ...) -> impl
  Future<Output = T> + Send` (`+ 'static` only when spawned). Use `macro_rules!` only as a last
  resort without hidden control-flow exits.

---

## 5. Authority, Safety Interlocks and Capability Types

```rust
/// Single-use admission for an exact intent. Dispatch also requires a live lease.
#[derive(Debug)]
#[must_use = "unused capability permit drops authority without executing"]
pub struct ActuationPermit {
    intent: Intent, // private binding of identity, parameters and digest
}
// Forbidden on capability tokens: Clone, Copy, Default, Deserialize.
// Move this approval into a lease-bound handoff. The sink consumes the handoff by value.
```

- **[AUTH-01] `[rustc][test]` Unforgeable linear capability permits:** Private fields, module-
  private constructor inside the sole authority module, `#[must_use]`, zero `Clone`/`Copy`/
  `Default`/`Deserialize`, consumed **by value** (`permit: Permit`). Pair a successful
  admission and consumption test with separate `trybuild` controls for direct construction,
  unauthorized minting, cloning, default construction and reuse after a move. Include a
  sibling-module probe against the actual authority source. External callers alone cannot
  distinguish private from `pub(crate)` visibility. Pin diagnostics to the intended compiler
  errors. Never update snapshots in a verification lane. Test runtime enforcement separately
  at the effect boundary. Ownership alone does not prove an effect required the permit.
- **[AUTH-02] `[review][test]` Fail-safe boot & triple-proof actuation:** Systems boot into
  `Disarmed`/`Safe`. Moving capital or energizing hardware requires (1) an active monotonic
  watchdog lease, (2) a clear interlock, and (3) a value-consumed permit. Bind admission
  to the exact identity, digest and approved parameters. Compare the durable receipt against
  that binding. Queued notifications carry no authority. Recheck the interlock and lease at
  handoff and enforce expiry at the sink using the same monotonic clock. A renewal request
  cannot extend a lease. Test revocation while queued, clock regression, deadline overflow,
  exact expiry, mismatched receipts and duplicate claims.
- **[AUTH-03] `[review][test]` Fault-containment zones & graded degradation:** Isolate blast
  radii across `Nominal -> Degraded -> SafeHold -> EmergencyHalt`. Faults in non-essential
  subsystems shed non-critical load, block new risk, and stabilize active actuators/positions —
  never crashing or halting the primary control loop or healthy peers.
- **[AUTH-04] `[test]` OS authority, bound confirmations & pure deny-by-default policy:** File
  locks, Unix sockets, and device handles live in `0700` owner-only directories. High-risk manual
  actions bind to a single-use nonce (sourced from `L1` `Entropy`), monotonic expiry, and
  domain-separated SHA-256 digest of exact parameters (bounded pending table; persisted consumed
  nonces). Policy functions are pure, deny by default, log the matched rule ID, allow zero remote
  overrides, and enforce idempotency on every mutating command.
- **[AUTH-05] `[test][review]` Startup self-test before arming:** `SafeHold -> Nominal` requires a
  POST that verifies storage durability pragmas, schema checksums, the latest audit-checkpoint
  signature, clock sanity and domain, disk headroom, crypto known-answer tests, and cross-field
  configuration invariants. It emits a redacted effective-configuration record (secret references
  only) and refuses to arm on any failure. Every check has a fault-injection test.

---

## 6. Errors

- **[ERR-01] `[rustc][arch-gate]` Single `src/error.rs` taxonomy (zero-macro in `L0`/`L1`/`L2b`):**
  Every fallible crate defines an opaque `pub struct Error` with `.kind() -> ErrorKind` and
  3-part diagnostics (**what failed**, **which invariant failed**, **how to remediate**) in
  `src/error.rs`. `L0`, `L1`, and `L2b` implement `Display` and `core::error::Error` directly
  without proc-macros (`thiserror` allowed only in `L2a`; `anyhow` allowed only in `bins/*/src/
  main.rs` exit glue):

```rust
//! Canonical zero-macro opaque error taxonomy for L0, L1, and L2b crates (`src/error.rs`).

use core::fmt;

/// Public failure category for exhaustive caller matching across workspace crates.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorKind {
    /// Pre-allocated arena capacity reached.
    CapacityExceeded,
    /// Stale or out-of-range generational handle.
    StaleHandle,
    /// Checked domain arithmetic overflowed bounds.
    NumericOverflow,
}

/// Opaque domain error preserving structured context and encapsulation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    limit: u32,
}

impl Error {
    /// Construct a typed domain error with structured bound metadata.
    #[must_use]
    pub const fn new(kind: ErrorKind, limit: u32) -> Self {
        Self { kind, limit }
    }

    /// Inspect the failure category.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            ErrorKind::CapacityExceeded => write!(
                f,
                "arena capacity exceeded (limit={}); increase startup capacity budget",
                self.limit
            ),
            ErrorKind::StaleHandle => write!(
                f,
                "stale generational handle (generation={}); re-query active slot",
                self.limit
            ),
            ErrorKind::NumericOverflow => write!(
                f,
                "checked domain arithmetic overflowed bound (limit={})",
                self.limit
            ),
        }
    }
}

impl core::error::Error for Error {}
```

- **[ERR-02] `[clippy][review]` Structured chains & external classification:** Ban
  `Result<_, String>` and `.to_string()` re-parsing; propagate via `From` preserving `source()`;
  document `# Errors` and `# Panics` on every applicable `pub` item. Every `L2a` adapter maps
  external codes into `Auth | RateLimit | Transient | Permanent | Ambiguous` (unknown codes and
  undecodable `2xx`/ACKs classify as `Ambiguous`, never `Rejected`). Mutating commands never
  blindly retry on timeout or `Ambiguous`.
- **[ERR-03] `[clippy][arch-gate]` Unconditional ban on silent `Result` discards:** `let _ =`,
  `.ok()`, `.err()`, `.unwrap_or_default()`, and an empty `if <expr>.is_err() {}` block are
  forbidden everywhere. Check wildcard bindings
  structurally and enforce both methods by resolved identity in Clippy. A matching method
  name on an unrelated type is insufficient evidence of a discard. Intentionally lossy paths call
  an explicit named handler (`telemetry::emit_counting_drops(...)`) that matches every variant
  and increments a drop counter.

---

## 7. Numerics, Money, Physical Units and Time

- **[NUM-01] `[clippy][arch-gate][test]` Fixed-width integers & no arithmetic operator overloading:**
  Domain, storage, and wire models use explicit widths (`u8`..`u128`, `i8`..`i128`); `usize`/
  `isize` appears solely at in-memory slice indexing boundaries. Never implement
  `core::ops::{Add, Sub, Mul, Div, Rem, Neg, Shl, Shr, AddAssign, SubAssign, MulAssign,
  DivAssign, RemAssign, ShlAssign, ShrAssign}` on domain quantities — expose named checked
  methods (`try_add`, `checked_mul_ratio`, `saturating_elapsed_since`). In CI use a compiler late lint
  on domain crates to resolve the actual traits, including aliases and macro expansions.
  Test a rejected aliased implementation and an accepted local namesake. Use lossless `From` or checked
  `TryFrom` (no silent `as` casts).
- **[NUM-02] `[clippy][review]` Iterator combinators & `Index`/`Count`/`SizeBytes`:** Prefer
  slice iterators (`.iter().enumerate()`, `.chunks_exact()`, `.windows(2)`, `.take()`, `.zip()`)
  over manual cursor math; use `.get(index)` on computed indices. Keep 0-based `Index`, 1-based
  `Count`, and `SizeBytes` distinct with checked conversion helpers.
- **[NUM-03] `[review][test]` Exact money, rounding & dimensional SI units:** Financial amounts
  pair fixed-scale integer minor units or checked decimals with currency (`Money { amount,
  currency }`); `f32`/`f64` is forbidden in accounting, pricing, risk, or interlock predicates.
  Declare explicit rounding per rule (half-away-from-zero for statutory fees, ceiling for risk/
  safety clearance, floor for sizing) and explicit `div_ceil`/exact/floor division. Wrap physical
  quantities in SI unit newtypes (`Micrometers`, `Microseconds`, `Millivolts`, `Milliamps`,
  `NewtonMillimeters`, `MillidegreesCelsius`), validating `is_finite()` and hardware bounds at
  adapter ingress.
- **[NUM-04] `[test]` Ingress freshness & slew-rate plausibility:** External sensor, telemetry,
  and pricing feeds enforce monotonic freshness (`now_mono - sample_mono <= staleness_ms_max`)
  and physical/domain slew-rate plausibility (`|delta| / dt <= slew_rate_max`) before entering
  state machines.
- **[NUM-05] `[arch-gate][test]` Deterministic time & entropy:** One datetime crate (confined to
  adapters/bins); UTC-only storage/wire; zero calendar-month arithmetic on money/risk/safety
  windows without an explicit day-count convention; OS wall clock read in one adapter module;
  `MonotonicNanos` passed as a value into `L0`/`L2b` steps. All nonces and random IDs draw from
  an injected `L1` `Entropy` port (OS CSPRNG / HSM TRNG in production; seeded PRNG in DST) —
  never ambient `thread_rng()`.
- **[NUM-06] `[review][arch-gate]` One named constant per semantic value:** Every numeric or
  string literal denoting a domain bound, protocol constant, expected pragma value or schema
  version is declared exactly once as a `const` in its owner module, with a unit suffix where
  the value is dimensional. Producers, validators and tests reference it and never repeat the
  literal. Where a driver exposes a typed value, use it at the boundary. `arch-gate` reports
  crate-local literals appearing in both a write and a comparison position as a best-effort
  detector with live-needle tests; unresolved cases are documented per [LINT-05].
- **[NUM-07] `[rustc][arch-gate][test]` Clock-domain separation & suspend-aware monotonicity:**
  Every time origin is a distinct newtype (`MonotonicNanos` local, `WallNanos`, `RemoteNanos`) so
  a remote timestamp cannot be compared with a local lease deadline. Where host suspend or VM
  pause is in the threat model, watchdog and lease expiry use `CLOCK_BOOTTIME` (or a tested
  suspend-fault detector), never bare `CLOCK_MONOTONIC`. Ordering of same-tick events uses
  `(MonotonicNanos, SequenceId)`; a bare timestamp is never a unique key.
- **[NUM-08] `[test][review]` Deterministic floating-point profile:** In permitted float domains
  (guidance, robotics, DSP, sensor fusion), no implicit fused multiply-add contraction: write
  separate operations, or an explicit `mul_add` only where every target implements identical
  semantics. Canonicalize NaNs before comparison or serialization, reject non-finite and
  out-of-bounds values at ingress, pin target features that change FP codegen, and keep bit-exact
  cross-architecture replay vectors for every FP-bearing transition. `f32`/`f64` remain
  forbidden in money, risk, and interlock predicates ([NUM-03]).

---

## 8. Sans-IO State Machines, Watchdogs and Flight-Recorder Replay

```rust
/// Canonical L0 pure transition: #![cfg_attr(not(test), no_std)], zero deps, bounded effects.
pub fn transition(
    state: &LifecycleState,
    event: LifecycleEvent,
    now_mono_ns: MonotonicNanos,
) -> Result<(LifecycleState, BoundedEffects<Effect, MAX_EFFECTS>), Error>;
```

- **[FSM-01] `[rustdoc][test]` Single-writer & transition matrices:** Every lifecycle entity is
  an explicit state machine. Document its single-writer table and `From | Event | Guard | Emitted
  Effect | To` matrix in the owning state module's `//!` header using intra-doc links, backed by
  >= 1 positive test per legal row and negative tests rejecting every illegal edge.
  Before external handoff, a rejected step must preserve command state, unconsumed permits
  and the existing outbox prefix. Reserve capacity before mutation or roll back the entire
  unpublished batch. Never roll back observed time or safety revocation. Test full queues
  and successful retries at every emitting transition. After handoff, reconcile uncertainty
  before attempting another effect.
- **[FSM-02] `[test]` Sealed terminals, first-class `Ambiguous`, & generation gating:** Terminal
  states emit zero effects (business retries mint a fresh record linked via `supersedes_id`).
  `Ambiguous` resolves solely via durable record + authoritative external query. Stale internal
  events from older generations drop with an audit event; external facts apply exactly once via
  storage unique constraints on external ID.
- **[FSM-03] `[test]` Persist-before-effect & cold-start reconciliation:** Identity, target,
  direction, scope, and requested magnitude never mutate after persistence. Commit and `fsync`
  every durable intent before dispatching external effects. On cold start, reconcile every
  `Ambiguous` and persisted-but-undispatched record before admitting new work.
- **[FSM-04] `[review][test]` Monotonic watchdog & fail-stop boundary:** Active engines emit a
  watchdog renewal into `Outbox` only after per-tick invariant checks pass. Operational faults
  transition in-process into `SafeHold` / `EmergencyHalt` (CLI exit `5`). Programmer-bug `assert!`
  failures fail-stop via `SIGABRT` (`134`) in release builds, causing the **out-of-process
  supervisor and hardware dead-man watchdog** (whose lease expires without renewal) to drop
  physical hardware into fail-safe state.
- **[FSM-05] `[test]` Flight-recorder bit-exact replay:** Journal every state-mutating engine
  input in order, including sequenced `InboundEvent`s, `MonotonicNanos` timestamps and permit
  claims, so `bins/replay` (`<project>-replay`) reproduces any production session, near-miss, or
  incident offline **bit-for-bit**. Seal the canonical final state at session end. Replay rejects
  unsealed, gapped or malformed journals and compares the recomputed state exactly, never
  regenerating the seal. Also compare `Outbox` effects where the journal records them.

---

## 9. Persistence and Storage Durability

- **[STOR-01] `[test]` Durable intent & short non-suspending write transactions:** Commit and
  `fsync` the justifying record before external effects. Enforce single-writer or strict
  immediate/serializable write isolation (`BEGIN IMMEDIATE` in SQLite, serializable/advisory-
  locked tx in Postgres, exclusive append lock in journals); never hold a transaction across
  network or IPC waits.
- **[STOR-02] `[review][test]` Exclusive schema ownership & constraint idempotency:** Each engine
  owns its tables/keyspaces; unique constraints enforce single application on `command_id`,
  `external_fact_id`, `idempotency_key`, and `consumed_nonce`.
- **[STOR-03] `[test]` Storage-enforced append-only history & bit-rot vs tamper separation:**
  Protect ledgers, external facts, audit chains, and flight-recorder journals at the storage
  layer (`BEFORE UPDATE` / `BEFORE DELETE` abort triggers in SQL, or sealed append segments).
  **CRC32C detects storage bit-rot only**; cryptographic tamper evidence requires the keyed
  signed audit chain in §10.3.
- **[STOR-04] `[test]` Canonical pair-asserted storage & verified durability:** Store UUIDs as
  lowercase canonical strings or 16-byte BE arrays, enums as `snake_case`, money as decimal
  string + currency, physical quantities as fixed-width SI integers, and blobs with a SHA-256
  digest verified on write and read. Test-verify durability settings on every connection (`WAL` +
  `synchronous=FULL` + `foreign_keys=ON` + `busy_timeout` in SQLite; `synchronous_commit=on` in
  Postgres; file + parent-dir `fsync` in journals).
- **[STOR-05] `[test]` Forward-only migrations, native snapshots & `kill -9` proof:** Migrations
  are numbered, transactional, checksummed, and tested against `N - 1` snapshots via
  `bins/migrate` (`<project>-migrate`). Backups use native consistent snapshot APIs, pass restore
  drills, and prove crash safety under `kill -9` injection (§13).
- **[STOR-06] `[test][review]` Recovery evidence at commit boundaries:** Define the
  authoritative evidence for each effect. Only when the effect itself commits in the same
  transaction as its receipt may receipt absence establish that the effect did not occur.
  For external effects, missing acknowledgement means `Ambiguous`. Reconcile with the
  authoritative system before replay. Reject key reuse with changed parameters.
  Synchronize a disposable child with the test harness immediately before and after each
  commit. Confirm the requested boundary and actual termination signal, reopen independently,
  and assert the exact committed state and effect count after recovery and repeated retries.
  Bound the wait and reject missing checkpoints. Treat process termination, power loss,
  media corruption and malicious modification as distinct failure models.
- **[STOR-07] `[arch-gate][test]` Owned schema artifacts & bound statements:** DDL exists only
  in numbered, checksummed `migrations/<version>_<noun>.sql` artifacts owned by the adapter and
  applied transactionally ([STOR-05]). Each migration's SHA-256 checksum is recorded in an
  owner table, and upgrades are tested against an `N - 1` snapshot. Compatibility is verified
  by an object inventory (type, name, owning table), per-object normalized SQL, and behavioral
  constraint tests; never by comparing concatenated `sqlite_schema` text to one Rust literal.
  Runtime statements are fixed artifacts with bound parameters: `format!`-composed SQL,
  concatenated predicates and caller-supplied identifiers are forbidden. Prepare every
  statement against the migrated schema so the database validates identifiers. Connection
  pragmas use the driver API where it supports them; `journal_mode` must be queried.

---

## 10. Wire Protocols, Framing and Cryptographic Integrity

### 10.1 Serialization

- **[WIRE-01] `[arch-gate][test]` Strict adapter DTOs:** `serde` models live solely in `L2a
  adapter-*/src/codec.rs` with explicit `rename_all`, `deny_unknown_fields` on config and control
  planes, explicit `schema_version`, zero `f32`/`f64` for money or setpoints, and SHA-256-
  manifested round-trip & rejection golden vectors in `fixtures/`.

### 10.2 Framed protocols, endianness and peer authority

- **[WIRE-02] `[test]` Bounded framing & explicit endianness:** Frames follow `version ||
  u32_be_len || payload` (+ MAC/CRC32C), enforce `frame_bytes_max` before allocation, verify
  integrity *before* parsing fields, enforce byte-length and nesting-depth caps on decoders, and
  reject truncated frames or trailing bytes. Every multi-byte integer uses explicit endianness
  (`from_be_bytes`/`to_be_bytes` or `from_le_bytes`/`to_le_bytes`).
- **[WIRE-03] `[test]` Monotonic deadlines & authenticated peer authority:** Requests carry
  relative `ttl_ms` deadlines. Authority derives strictly from authenticated transport identity
  (mTLS cert, Unix `SO_PEERCRED`, HSM signature), never payload `actor` fields, verified by an
  exhaustive `Role x MessageType -> Allow/Deny` table test. Version mismatches fail closed.

### 10.3 Canonicalization and keyed tamper-evident audit chains

- **[WIRE-04] `[test]` Collision-free canonicalization:** JSON digests use RFC 8785 (JCS) with
  decimals encoded as strings; binary digests use big-endian fixed-width integers and `u32` BE
  length prefixes on variable fields, prefixed with domain separation
  `SHA256("<project>/<purpose>/v1\0" || canonical_bytes)`.
- **[WIRE-05] `[test][review]` Keyed audit chain & signed external checkpoints:** Unkeyed local
  hash chains alone do not prevent root rewrite attacks. Audit chains link contiguous in-
  transaction sequence numbers and `prev_hash` from a documented genesis, **and** periodically
  emit **keyed HMAC-SHA256 or Ed25519 signed checkpoints** (signed by an HSM/isolated key and
  anchored to an external append-only witness). Startup verifies chain continuity and the latest
  signed checkpoint, halting and paging on any mismatch.

---

## 11. Data-Oriented Memory, Generational Arenas and Edge Concurrency

### 11.1 Two-plane memory and generational slot arenas

- **[MEM-01] `[test]` Zero-alloc Data Plane (`L0` & `L2b`):** Pre-allocate arenas, ring buffers,
  and `Outbox` capacities at startup. Hot-path `step()` and `transition()` calls perform **zero
  dynamic heap allocations**, proven by `assert_zero_alloc` using a vetted external counting-
  allocator dev-dependency crate in test/bench targets (never writing `unsafe impl GlobalAlloc`
  inside workspace crates). Forbidden inside those calls: `BTreeMap`/`BTreeSet` insertion,
  `Vec`/`String` growth, `Box`, and any collection without a startup-reserved capacity. Prove the
  insert, remove and capacity-overflow boundaries, not only the steady state.
- **[MEM-02] `[review][test]` Generational slot arenas over pointer graphs:** Store active
  entities in contiguous pre-allocated arrays indexed by 64-bit ABA-safe `SlotId { index: u32,
  generation: NonZeroU32 }` handles rather than pointer-chasing `BTreeMap<Id, Box<Entity>>`
  trees. Generations never wrap: `remove()` uses `checked_add(1)`; when the next generation would
  overflow, the slot is permanently retired (never returned to the free list) and a retirement
  counter records it. `wrapping_add` on a generation is forbidden. A `u64` generation is
  permitted when the handle-width budget allows; the default 64-bit handle uses `NonZeroU32`.

```rust
/// 64-bit ABA-safe handle into a pre-allocated contiguous `FixedArena<T>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId {
    index: u32,
    generation: NonZeroU32, // never zero, never wraps
}

pub struct FixedArena<T> {
    slots: Vec<Slot<T>>,      // allocated once via with_capacity(cap) at startup
    free_indices: Vec<u32>,   // capacity == slots.len(); push never reallocates
    retired_count: u32,      // slots permanently removed after generation exhaustion
}
```

- **[MEM-03] `[review]` Bounded Control/Adapter Plane & zero buffer bleed:** `L2a` allocations
  use `with_capacity(bound)` under hard ingress caps, reuse zeroed/cleared scratch buffers, store
  immutable heap sequences as `Box<[T]>`/`Box<str>`, and borrow read views (`&str`, `&[T]`).

### 11.2 Single-owner state and paced batching

- **[MEM-04] `[arch-gate]` No `Arc<Mutex<T>>` state soup:** Shared mutable state behind
  `Arc<Mutex<_>>` / `Arc<RwLock<_>>` is forbidden in `core` and `engines`. Every mutable state
  graph has one owning thread/engine loop fed via bounded channels (`unbounded_channel` banned).
- **[MEM-05] `[review][test]` Paced batching & priority halt lanes:** Drain inbound rings in
  bounded batches (`batch_count_max`), polling emergency halt, watchdog, and health channels
  first (`biased;` / priority poll) so traffic spikes never starve safety interlocks.
- **[MEM-09] `[clippy][arch-gate][test]` Worst-case stack, type-size and layout budgets:**
  Every hot-path type (`Error`, `InboundEvent`, `OutboundCommand`, engine state, boxed futures)
  declares a byte budget in `//! # Resource Budget` and proves it with
  `const { assert!(size_of::<T>() <= BUDGET) }`. `clippy::result_large_err`,
  `clippy::large_enum_variant` and `clippy::large_futures` are denied. Every named worker thread
  sets an explicit `stack_size`; `nightly` records `-Z emit-stack-sizes` and enforces the
  documented worst-case call-stack ceiling. Types crossing the wire or arena boundary also
  assert alignment and field order.
- **[MEM-10] `[review][test]` Explicit backpressure taxonomy:** Every bounded queue or channel
  declares and tests its overflow policy in `//! # Resource Budget`: reject-at-ingress for
  commands and orders, coalesce-latest for sensor/market ticks, fail-safe halt for safety
  interlock events. Boundary tests cover a full queue, a one-slot queue, and concurrent
  producers.

### 11.3 Edge async, ARM64 atomics and process lifecycle

- **[MEM-06] `[arch-gate][test]` Edge async & release blocking guard:** Async runtimes exist
  solely in `L2a` and `L3`. Blocking calls on async workers are caught in release builds via a
  thread-local flag set in `on_thread_start` (never `Handle::try_current()`).
- **[MEM-07] `[clippy][arch-gate]` Locks, ARM64 atomics & cancel safety:** No sync locks across
  `.await` (`await_holding_lock = "deny"`). `Ordering::Relaxed` is forbidden except on passive
  monotonic telemetry counters that never gate control flow or memory visibility; synchronization
  atomics require `Ordering::SeqCst` or documented `Acquire`/`Release` pairs naming the guarded
  invariant. Every `select!` arm is cancel-safe; every I/O and shutdown step carries a timeout.
- **[MEM-08] `[rustc][review]` Structured concurrency & release `SIGABRT` fail-stop:** Every
  spawned task/thread is named, owned, and joined through `Running -> DrainingCriticalOnly ->
  SafeDisarmAndFlush -> HardStop`. `[profile.release]` sets `panic = "abort"` and
  `overflow-checks = true`, paired with supervisor restart rate-limits and out-of-process
  hardware watchdogs.
- **[MEM-11] `[review][test]` Drop safety and consuming close:** `Drop` never panics, never
  blocks on I/O, and never silently discards a flush failure. A resource whose close can fail
  exposes `close(self) -> Result<(), Error>`; `Drop` is the documented fail-safe fallback that
  increments a counter or enters a safe state. Tests drop after every partial operation and
  during unwinding.
- **[MEM-12] `[review][test]` Lock hierarchy, poisoning and cancel-safety proofs:** With more
  than one lock in `L2a`/`L3`, `//! # Invariants` states a total acquisition order and a test
  exercises it. Poisoning policy is explicit: recover only after re-validating the invariant, or
  fail-stop. Every `select!` arm documents why cancellation at each await point leaves state
  consistent; `await_holding_lock` covers only the mechanical lock case. Locks are released
  before any bounded flush or join.

---

## 12. Compile-Speed Architecture and Feedback Loops

- **[BLD-01] `[arch-gate]` Structural compile-speed laws:** (1) Zero proc-macros in product
  crates `L0`, `L1`, and `L2b` (isolated `xtask` tooling follows the [ARCH-06] allowlist);
  (2) concrete non-generic `L2b` engines + de-monomorphized inner functions
  (§4.4) for multi-core Cargo `.rmeta` pipelining; (3) single `tests/it.rs` integration binary
  per crate; (4) zero `build.rs` in `crates/*`.
- **[BLD-02] `[arch-gate]` Tuned dev/test profiles & static parallel linker:** Configure static
  `.cargo/config.toml` (forbidding ad-hoc shell `RUSTFLAGS` that thrash `target/` between CLI
  and `rust-analyzer`) and workspace profiles:

```toml
# Cargo.toml
[profile.dev]
debug = "line-tables-only"                # Preserves file:line backtraces; cuts DWARF link I/O
split-debuginfo = "unpacked"              # Keeps debug sections out of linker bottleneck

[profile.dev.package."*"]
opt-level = 2                             # Fast cached external deps (proptest, crypto, codecs)
debug = false                             # Zero debug-symbol bloat for third-party crates

[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
overflow-checks = true
```

```toml
# .cargo/config.toml — static linker configuration; identical flags for CLI and rust-analyzer
[target.x86_64-unknown-linux-gnu]
linker = "cc"
rustflags = ["-C", "link-arg=-fuse-ld=mold"] # Or wild / lld; NEVER pass ad-hoc shell RUSTFLAGS

[target.aarch64-unknown-linux-gnu]
linker = "cc"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

- **[BLD-03] `[review]` Bootstrap vs offline execution:** One-time environment provisioning
  installs the pinned toolchain, linker, and Cargo tools and fetches dependencies
  (`cargo fetch --locked` or committed `vendor/`). Once provisioned, `quick`, `verify`, and `ci`
  execute **100% offline** with `--locked --offline`.
- **[BLD-04] `[review]` Engineering latency targets (never gamed):** Track build and feedback
  speed via `cargo build --timings` and `cargo llvm-lines` (`nightly`). Target incremental times
  on a reference 8-core developer workstation are **<= 5s (`quick`)** and **<= 45s (`verify`)**;
  these are optimization targets, **never** met by dropping tests, assertions, or DST seeds.
- **[BLD-05] `[arch-gate]` Reproducible release builds:** A reproducible `--locked` build sets
  `CARGO_INCREMENTAL=0`, remaps workspace and registry paths with `--remap-path-prefix`, fixes
  `SOURCE_DATE_EPOCH` from the signed commit, and runs twice into different target directories
  producing identical binary digests. The release manifest records the digest and attaches a
  `cargo-auditable`/CycloneDX SBOM. A mismatch blocks release.
- **[BLD-06] `[arch-gate][review]` Pinned native verification tools:** Every executable that
  verifies artifacts is version-asserted before use (`sqlite3 --version` against one declared
  minimum constant; `taplo` only when a TOML formatter check is required). Library parsers
  (`serde_json`, `toml`) are pinned by `Cargo.lock`. Observed versions are recorded in release
  evidence; a missing or older tool blocks the lane.

---

## 13. Verification, Deterministic Simulation and Formal Proofs

- **[VER-01] `[arch-gate]` Test placement & single integration binary:**
  - Private-invariant unit tests: inline `#[cfg(test)] mod tests` (<= 150 SLOC) or
    `src/<module>/tests.rs` + `src/<module>/tests/<case>.rs`.
  - Public crate integration & CLI tests: **one** `<crate>/tests/it.rs` + `tests/it/<topic>.rs`.
  - DST, fakes & port contracts: `crates/test-support`; fuzz targets: `fuzz/`.
  - Filesystem-touching `L2a`/`L3` tests own an isolated RAII `TempDir` by value (never `.keep()`).
- **[VER-02] `[review][test]` Naming, traceability & zero-flake law:** Name tests
  `subject_condition_expected` covering positive and negative space; assert on typed variants,
  fields, state digests, and `Outbox` effects. Link every safety/conservation test to its
  `[INV-<DOMAIN>-NN]` identifier (§16). Delete tautological, mock-count, sleeping, or wall-time
  tests. Flaky tests are never quarantined or retried — fix the determinism seam immediately.
- **[VER-03] `[test]` Deterministic Simulation Testing (DST):** `crates/test-support` drives
  concrete `L2b` engines over a virtual monotonic clock, seeded `Entropy`, and fault-injecting
  transport/storage (>= 256 seeds in `verify`/`ci`, >= 10,000 in `nightly`), asserting
  conservation, interlocks, idempotency, and flight-recorder replay bit-identity every step.
  Failing seeds print `cargo xtask replay --seed <hex>` and become named regression tests.
- **[VER-04] `[test]` Property testing & `kani` proofs:** `proptest` (`failure_persistence` off,
  boundary-biased generators, stateful model oracle, >= 256 `ci` / >= 1,024 `nightly` cases) plus
  `#[kani::proof]` harnesses on `L0 core` checked math, rounding, and interlock predicates in
  `nightly`.
- **[VER-05] `[test]` Fuzzing, `kill -9`, contract fakes & mutation:** `cargo-fuzz` runs real
  production parsers (non-zero smoke iterations in `ci`, sustained in `nightly`). Real child-
  process `kill -9` tests verify cold-start reconciliation across every persistence boundary and
  injected fault (`5xx`, `429`, timeouts, truncated frames, duplicates, clock jumps, `ENOSPC`).
  Hand-written fakes pass the same port contract suite as real adapters (zero mocking libraries).
  `#[ignore = "contract-lane"]` probes run on schedule. Coverage floors ratchet upward without
  `--ignore-run-fail`; `cargo-mutants` runs on PR diffs (`ci`) and full crates (`nightly`), with
  only equivalence-proven `#[mutants::skip]` annotations allowed.

---

## 14. Lints, Formatting, `xtask` and Executable Architecture Gates

- **[LINT-01] `[rustc][clippy][rustdoc]` Pinned Stable toolchain & workspace lints:**
  `rust-toolchain.toml` pins an exact Stable Rust release (`nightly` is invoked explicitly by
  `xtask` only for `miri`, `kani`, `fuzz`, `llvm-lines`, `udeps` and isolated Dylint checks). `rustfmt.toml` enforces
  4-space indentation, `max_width = 100`, and `edition = "2024"`. `cargo xtask` is the sole
  automation runner; clippy runs per binary with `-D warnings`:

```toml
# Cargo.toml
[workspace.lints.rust]
unsafe_code = "forbid"                    # Zero unsafe anywhere in workspace; no exceptions
missing_docs = "deny"                     # Every pub item documented directly in source (§16)
unused_must_use = "deny"
missing_debug_implementations = "deny"
unexpected_cfgs = { level = "warn", check-cfg = ["cfg(kani)", "cfg(miri)"] } # proof/Miri harnesses only

[workspace.lints.rustdoc]
all = { level = "deny", priority = -1 }   # Broken [intra::doc::links] & invalid rustdoc fail build
private_intra_doc_links = "allow"         # Verified via cargo doc --document-private-items

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "deny", priority = -1 }
allow_attributes = "deny"                 # Forbids #[allow]; use #[expect(lint, reason = "...")]
cognitive_complexity = "deny"
disallowed_methods = "deny"
disallowed_types = "deny"
let_underscore_must_use = "deny"
too_many_lines = "deny"
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"                            # Explicit assert! only for invariant corruption (§4.2)
todo = "deny"
unimplemented = "deny"
dbg_macro = "deny"
print_stdout = "deny"
print_stderr = "deny"
await_holding_lock = "deny"
indexing_slicing = "deny"
arithmetic_side_effects = "deny"
cast_possible_truncation = "deny"
cast_possible_wrap = "deny"
cast_sign_loss = "deny"
float_cmp = "deny"
large_stack_arrays = "deny"
result_large_err = "deny"
large_enum_variant = "deny"
large_futures = "deny"
mem_forget = "deny"
rc_buffer = "deny"
rc_mutex = "deny"
```

```toml
# clippy.toml
allow-unwrap-in-tests = false
allow-expect-in-tests = true
allow-dbg-in-tests = false
cognitive-complexity-threshold = 15
too-many-lines-threshold = 80
too-many-arguments-threshold = 5

disallowed-types = [
    { path = "std::collections::HashMap", reason = "Use FixedArena or BTreeMap for deterministic iteration ([SAFE-04]); keyed SipHash in L2a requires a reasoned #[expect]" },
    { path = "std::collections::HashSet", reason = "Use FixedArena or BTreeSet for deterministic iteration ([SAFE-04])" },
    { path = "hashbrown::HashMap", reason = "Bypassing the std HashMap ban is forbidden ([SAFE-04])" },
    { path = "hashbrown::HashSet", reason = "Bypassing the std HashSet ban is forbidden ([SAFE-04])" },
]

disallowed-methods = [
    { path = "core::result::Result::ok", reason = "[ERR-03] Handle the error or propagate it with ?" },
    { path = "core::result::Result::err", reason = "[ERR-03] Handle the error or propagate it with ?" },
    { path = "core::result::Result::unwrap_or_default", reason = "[ERR-03] Match the error explicitly" },
    { path = "std::time::SystemTime::now", reason = "Inject wall clock from one L2a adapter ([NUM-05])" },
    { path = "std::time::Instant::now", reason = "Pass MonotonicNanos by value into L0/L2b ([NUM-05])" },
    { path = "std::thread::sleep", reason = "Sleeping tests and unbounded blocking sleeps are forbidden ([VER-02])" },
    { path = "std::process::exit", reason = "Return ExitCode from main so Drop and flush run ([CLI-05])" },
    { path = "std::env::var", reason = "Parse config once in bins/*/src/config.rs ([MOD-07])" },
    { path = "std::env::var_os", reason = "Parse config once in bins/*/src/config.rs ([MOD-07])" },
    { path = "std::env::vars", reason = "Parse config once in bins/*/src/config.rs ([MOD-07])" },
    { path = "std::env::vars_os", reason = "Parse config once in bins/*/src/config.rs ([MOD-07])" },
]
```

- **[LINT-02] `[clippy][arch-gate]` Suppression discipline:** `#[expect(lint, reason = "...")]`
  is the sole permitted lint override. `#[allow]` (outside untouched generated code in `OUT_DIR`),
  `#[expect(dead_code)]`, and `#[deprecated]` are forbidden everywhere.

### 14.1 Executable `arch-gate` specification

- **[LINT-03] `[arch-gate]` Self-tested static architecture gate:** `xtask` runs `arch-gate`
  (emitting 3-part diagnostics: `[RULE-ID] path:line`, violated rule, exact remediation).
  Following [LINT-05], every check has exactly one owner: `arch-gate` owns structural and
  syntactic facts, `rustc`/Clippy own lints they already implement, a Dylint late pass owns only
  rules needing type or call-graph resolution, and [review] owns semantic judgment. `arch-gate`
  checks:
  1. *Manifests and inventory (Cargo metadata):* closed-world root whitelist
     (`.cargo/config.toml`, `README.md <= 50` lines), zero `docs/` and zero subcrate `.md` files,
     zero `mod.rs` anywhere, max 1 `tests/it.rs` per crate, zero `build.rs` in `crates/*`, zero
     runtime dependencies in `L0`, §1.2 tooling isolation, non-empty `description` and
     `readme = false` in every crate `Cargo.toml`, crate naming grammar, layer skeletons,
     orphan-library absence, and `fixtures/MANIFEST.sha256` (`sha256sum -c`).
     Parse manifests structurally. Include optional and target-specific runtime declarations,
     resolve workspace inheritance and aliases, and identify local edges by canonical path.
     Require explicit paths for internal dependencies. Comments, dev dependencies, build
     dependencies and `test-support` cannot establish production use. Reject production
     edges to `test-support` or `xtask`. Compare membership and internal normal edges against
     `cargo metadata --format-version 1 --all-features --locked --offline` across targets.
     Resolve package IDs to member directories. Require every production library to be
     reachable from a binary. This union check does not replace separate feature builds.
  2. *Graph and layer policy:* diamond DAG (`depth <= 4`), `#![cfg_attr(not(test), no_std)]` on
     `L0`, zero proc-macro/async/I/O deps in `L0`/`L1`/`L2b`, zero edges between `adapter-*`
     and `engine-*`, and zero `#[non_exhaustive]` on internal workspace enums.
  3. *Rust syntax without type resolution:* zero `HashMap`/`HashSet` imports or paths in
     `L0`/`L2b`; zero wall-clock calls in `L0`/`L2b`; zero `prelude` modules or glob re-exports;
     zero §2.3 weasel words; all §3 executable-SLOC and directory ceilings;
     zero `if <expr>.is_err() {}` silent discards; and native artifacts inventoried by declared
     directory, canonical extension, and `include_str!`/`include_bytes!` loading path resolved
     crate-relative through the AST.
  4. *Forbidden constructs:* zero `#[deprecated]`, `unbounded_channel`, `Arc<Mutex<_>>` in
     `core`/`engines`, control-flow `Ordering::Relaxed`, `sh -c`, `std::env::var*` outside
     `bins/*`, `.proptest-regressions`, and `println!`/`eprintln!` outside
     `bins/*/src/output.rs` and Cargo protocol directives in `build.rs` (the path-specific
     complement to Clippy's global `print_stdout`/`print_stderr`).
  5. *Delegated owners (no duplicate detector):* `unsafe_code`, `#[allow]`, `println!`/
     `eprintln!` and the `.ok()`/`.unwrap_or_default()` discards fail under the [LINT-01]
     `rustc`/Clippy configuration; `std::env::var*` and wall-clock methods also fail under
     `disallowed_methods`; recursion, leaked third-party types and the [NUM-01] operator set are
     proven by the Dylint late pass, `cargo-public-api` and §22 review; hazard/invariant
     traceability is checked by [DOC-03]; cross-crate `#[inline]` benchmark justification is
     certified under [SAFE-12] review.
  6. **Live-needle self-tests:** every `arch-gate` detector is verified by a unit test feeding a
     synthetic violation fixture to prove it still fires after refactors.
  7. **Rust syntax checks:** Parse every governed Rust file, including the gate and its tests.
     Fail on parse errors. Inspect syntax nodes across line breaks and nested scopes. Test
     rejection of actual violations alongside acceptance of comments, example strings and
     unrelated identifiers. Report the offending source line. Source inspection precedes
     macro expansion and type resolution. For rules that depend on generated code, resolved
     names or receiver types, supply compiler, Clippy or independent review evidence covering
     those cases before claiming compliance.

- **[LINT-05] `[review][test]` Select enforcement by capability.** Prefer Rust types and
  compiler lints, then configured Clippy and maintained tools. Before adding a custom
  detector, document the uncovered case, maintenance rationale and responsible owner in
  the gate source. Require passing and failing controls. Use Cargo metadata for package
  identities, Tokei for file metrics and Rust syntax for structural rules. Use a Dylint
  late pass only for remaining rules requiring compiler resolution. Pin its driver,
  nightly and library lockfile outside the product workspace. Exercise the controls with
  the same driver and lint library as the candidate. A missing library, unexpected
  diagnostic or failed control blocks CI. Keep product builds on the pinned stable toolchain.

### 14.2 Non-bypassable hermetic lanes

- **[LINT-04] `[arch-gate]` Hermetic offline gates (`--ignore-run-fail` & retries banned):**

| Lane | Trigger | Mandatory Checks |
| :--- | :--- | :--- |
| `quick` | Inner loop | `fmt --check`, affected `clippy -D warnings`, `arch-gate`, affected unit tests |
| `verify` | Pre-commit | Per-binary `clippy -D warnings`, `cargo doc --workspace --no-deps --document-private-items`, `cargo test --doc`, `nextest`, `arch-gate` + live-needle self-tests, native artifact lint (`sqlite3` prepare, `serde_json`, `toml`), DST (>= 256 seeds), flight-recorder replay, `assert_zero_alloc`, `fixtures/MANIFEST.sha256`, `cargo deny --offline --exclude-dev check bans` + `licenses sources`, `cargo-machete` |
| `ci` | Every PR / merge (build-up scope per §22) | `verify` + Dylint domain checks and controls (§14.1), Miri (`L0`/`L2b`), `trybuild` capability/typestate proofs, `kill -9` crash matrix, CLI `--output json` & `--dry-run` contracts, golden wire/hash vectors, `cargo-public-api`, diff `cargo-mutants`, coverage floors, fuzz smoke |
| `nightly` | Scheduled | Full `cargo-mutants`, `kani` proofs on `L0`, DST (>= 10,000 seeds), sustained `cargo-fuzz`, Loom, `cargo hack --feature-powerset`, `cargo llvm-lines`, instruction-count & latency benchmarks, `cargo-udeps`, `cargo-audit`, `cargo-geiger` |
| `contract` | Scheduled / operator | Read-only external system/hardware contract probes |
| `release` | Signed tag | Full `ci` + `nightly`, reproducible `--locked` build, restore drill, signed release manifest & SBOM |

---

## 15. Long-Term Extensibility and Evolution Architecture

- **[EXT-01] `[rustc][review]` Closed core algebra vs open adapter seams:** Model domain states,
  events, interlocks, and `Outbox` effects as **closed exhaustive `enum`s** (no `#[non_exhaustive]`
  internally, no `_ =>` wildcards) so adding a state forces compiler verification everywhere.
  Plug in external transports, DBs, and hardware buses as sibling `L2a` adapters wired in `L3` —
  touching zero lines in `L0`/`L2b`. Express per-product limits and permissions as validated
  data tables over pure `L0` evaluators.
- **[EXT-02] `[arch-gate][review]` Clean-cut evolution (zero shims):** `#[deprecated]`, legacy
  aliases, and dual V1/V2 runtime branches are forbidden at all versions. Cut over atomically
  across the workspace in one commit; track public surfaces via `cargo-public-api`.
- **[EXT-03] `[test]` Offline journal & state migration:** Persisted snapshots and flight-
  recorder segments carry `schema_version: u32` + SHA-256 digest. Upgrades run offline via
  `bins/migrate` (`<project>-migrate`) against verified snapshots so live kernels stay
  single-version.

---

## 16. In-Code Single Source of Truth (Zero External Docs)

- **[DOC-01] `[rustdoc][arch-gate]` Compiler-checked in-source specification map:**

| Knowledge Artifact | Mandatory In-Source Home | Compiler / Gate Drift Lock |
| :--- | :--- | :--- |
| **Ubiquitous Glossary** | `crates/core/src/lib.rs` `//! # Glossary` | Intra-doc links (`[`WatchdogLease`]`) fail `rustdoc` on rename |
| **Threat Model & Trust Boundaries** | Crate-root `//! # Threat Model` (`core`, `engine-*`, `adapter-*`) | Co-located with trust boundary; reviewed with code diffs |
| **Invariants & `[INV-*]` Traceability** | `//! # Invariants` on `state.rs` / `interlock.rs` / `<entity>.rs` | Intra-doc links + `const { assert! }` + `[INV-*]` cited in tests |
| **Layer Authority & Resource Budgets** | Crate-root `//! # Resource Budget` headers | `missing_docs = "deny"` + co-located with crate manifest |
| **Wire Framing & Role Matrix** | `//!` header of `crates/adapter-*/src/codec.rs` | Directly above `FRAME_BYTES_MAX` and endian codecs |
| **Active Design Decisions** | `//! # Design Decisions` on owning module; `# Why:` in `Cargo.toml` | Updated in the exact same diff as code |
| **Operator Recovery Procedures** | `bins/ctl/src/cli.rs` `--help`/`after_help` + `Error` `Display` | Compiled into the production binary; CLI-tested |
| **Storage Schema, Migration History & Statement Inventory** | `adapter-*/migrations/*.sql`, `src/schema.rs`, `sql/` | Checksum table + object inventory + prepared statements ([STOR-07]) |

- **[DOC-02] `[rustdoc][review]` Comment craft:** Every `pub` item begins with a ~15-word summary,
  `# Errors`/`# Panics`/`# Invariants`, intra-doc bracket links, and `#[doc(inline)]` on facade
  re-exports. Inline `//` comments explain *why*, math, or atomic ordering — never restating
  syntax, never commented-out code, and never historical refactoring notes or rule citations.
  Bare `TODO`s (`TODO(#123): ...` required) are forbidden.
- **[DOC-03] `[arch-gate][test]` Machine-checked hazard & invariant traceability:** `arch-gate`
  parses `[HAZ-*]` and `[INV-*]` declarations in `//!` headers and citations in doc comments of
  tests and `#[kani::proof]` functions. A `[HAZ-*]` declaration line cites its controlling
  `[INV-*]` IDs; every declared `[INV-*]` and `[HAZ-*]` is cited by at least one test or proof;
  every cited ID is declared. Orphan declarations and dangling citations fail. Positive/fault
  test pairing and residual risk remain §22 review.

---

## 17. Dependencies and Supply Chain

- **[DEP-01] `[review]` Dependency ladder:** `core`/`alloc`/`std` -> workspace crate -> vetted
  minimal crate -> small, exhaustively tested domain code (`L0` remains dependency-free,
  `xtask` follows [ARCH-06]). Never hand-roll crypto, TLS, untrusted parsers, storage engines,
  compression, allocators, or lock-free primitives; always hand-roll domain types, state
  machines, generational arenas, interlocks, formulas, and policies.
- **[DEP-02] `[deny][review]` Zero-compromise admission bar:** Every `[workspace.dependencies]`
  entry carries `# Why: <purpose & rejected alternatives>`, active maintenance, permissive OSI
  license, `default-features = false`, zero advisories, MSRV compatibility, and zero unjustified
  `-sys` build scripts. `multiple-versions = "deny"` is enforced on the **production dependency
  graph** (`cargo deny --exclude-dev check bans` with `allow-wildcard-paths = true` and
  `publish = false` on internal workspace crates), while advisory, license, and source checks
  cover all dependencies.
- **[DEP-03] `[rustc][deny]` Zero workspace `unsafe` & reproducible supply chain:**
  `#![forbid(unsafe_code)]` holds workspace-wide. Required FFI or counting-allocator crates live
  in external vetted repositories audited via `cargo-geiger` and Miri/ASan. Commit `Cargo.lock`,
  enforce `--locked`, pin CI actions by full commit SHA, and ban `openssl`, `native-tls`,
  `serde_yaml`, `lazy_static`, unpinned git deps, and external path deps.
- **[DEP-04] `[deny][review]` Compile-time code execution allowlist:** `build.rs` and proc-macros
  execute with the developer's authority even when the crate contains no `unsafe`. Every
  third-party crate in the production graph that runs compile-time code is listed in a reviewed
  allowlist with owner and purpose, and `cargo metadata`/`cargo-geiger` evidence fails on any
  unlisted build script or proc-macro. `build.rs` remains banned in `crates/*` ([ARCH-06]).

---

## 18. Runtime Performance and Mechanical Sympathy

- **[PERF-01] `[review][test]` Resource budgets, batching & deterministic benchmarks:** Document
  **network -> disk -> memory -> CPU** budgets in each crate's `//! # Resource Budget` header.
  Process bounded batches over contiguous slices/`FixedArena` arrays, extract hot inner loops
  into standalone pure functions, and guard hot paths with `assert_zero_alloc`, deterministic
  instruction-count benchmarks, and executable p50/p99/max latency assertions.

---

## 19. Observability, Threat Modeling, Secrets and Key Custody

- **[SEC-01] `[review][test]` Structured `stderr`, pure `stdout` & single metrics registry:**
  Structured JSON logs go to `stderr`; `stdout` is strictly primary CLI/IPC data. Log each
  operational error once at the boundary. Wrap work units in `tracing` spans with stable IDs and
  maintain one typed metrics registry per process. Logs are never authority over durable state.
- **[SEC-02] `[review]` Mandatory in-code threat model & 4-tier classification:** Every engine
  and adapter crate documents `//! # Threat Model` (assets, attacker capabilities, trust
  boundaries, mitigations). Classify every log field, span attribute, and metric label as
  `secret | sensitive | internal | public`.
- **[SEC-03] `[rustc][test]` Zeroizing secrets, redacted `Debug` & canary tests:** `L0 core`
  holds only opaque key handles (`HsmKeyId`), never raw secret bytes. Raw keys, tokens, nonces,
  and credentials live in `L2a`/`L3` inside vetted `zeroize::ZeroizeOnDrop` wrappers (never
  hand-rolled `Drop` zeroing loops, which LLVM dead-store elimination deletes in release builds)
  with **no `#[derive(Debug)]`, no `Display`, and no `Clone`**, implementing a manual
  constant-string `fmt::Debug` (`write!(f, "<Type>([REDACTED])")`) to satisfy
  `missing_debug_implementations = "deny"`. Never read secrets from env vars or CLI `argv` (load
  from `0600`-verified files, OS keyrings, FDs, or HSMs). Prove redaction across JSON outputs,
  error chains, `tracing` visitors, and panic hooks via secret-canary tests.
- **[SEC-04] `[test][arch-gate]` Constant-time crypto & OS boundary hardening:** Compare MACs,
  digests, signatures, and tokens strictly via `ConstantTimeEq` (never `==`). Canonicalize and
  jail filesystem paths within an approved root; spawn subprocesses strictly via
  `Command::new(bin).args([...])` (banning `sh -c`).
- **[SEC-05] `[review][test]` Key custody lifecycle & release anti-rollback:** Signing and
  custody keys are generated inside HSM/KMS boundaries (never exported raw in plaintext), rotated
  under dual-control verification, and zeroized on retirement. Production binaries verify signed
  release provenance and monotonic release version numbers to block downgrade/rollback attacks.
- **[SEC-06] `[review][test]` Non-blocking bounded telemetry:** Hot control threads never format
  or write JSON logs directly; they push pre-sized records into a bounded telemetry ring drained
  by a cold thread. A full ring increments a drop counter via an explicit handler ([ERR-03]) and
  never blocks the control loop. Formatting, I/O, and deallocation of retired buffers happen off
  the hot path. Tests prove the producer remains non-blocking with a stalled drain.
- **[SEC-07] `[test][review]` Bounded metric cardinality:** Metric labels are bounded
  enumerations. Unbounded identifiers (command, account, peer, path, message) are forbidden as
  labels and belong in redacted logs or spans. Each registry declares its maximum series count
  and a test asserts the bound.
- **[SEC-08] `[test][review]` Process hardening & banned crypto primitives:** Production binaries
  set `PR_SET_DUMPABLE = 0` and `RLIMIT_CORE = 0` before touching secrets (via a vetted crate; no
  hand-written `unsafe`), and zeroize ingress scratch buffers after parsing. Ban SHA-1, MD5,
  non-AEAD encryption, and ECB mode; use SHA-256/SHA-512, an AEAD (AES-GCM or
  ChaCha20-Poly1305), and Ed25519. HSM/KMS legacy primitives are permitted only behind a
  documented boundary.

---

## 20. Developer Experience (DX) and Operator CLI Experience

### 20.1 Zero-friction developer experience

- **[DX-01] `[test]` Post-bootstrap offline loop, 3-part diagnostics & 1-command reproducers:**
  After provisioning locked crates, pinned tools, compiler components and offline driver caches, `cargo xtask quick` and
  `verify` run 100% offline with zero env vars or background containers. Every `arch-gate`,
  config, and CLI failure prints 3-part diagnostics (`[RULE-ID]`/location + offending value,
  violated invariant, exact remediation). Every DST/fuzz/replay failure prints a single
  copy-pasteable command (`cargo xtask replay --seed <hex>`).

### 20.2 Operator-grade CLI contract (`bins/ctl` & binary CLIs)

- **[CLI-01] `[test]` Strict `<bin> <noun> <verb> [flags]` grammar on a vetted CLI parser:**
  Every `L3` binary uses a resource-first hierarchy (`ctl actuator arm`, `ctl ledger verify`,
  `ctl journal replay`, `ctl completions generate <shell>`) built on a vetted CLI parser
  (**`clap` builder API** with `default-features = false`, zero proc-macros, for aligned `--help`,
  typo suggestions, `--flag=value` parsing, and `clap_complete` readiness without
  `syn`/`clap_derive` compile bloat — never hand-rolled `std::env::args()` loops in operator
  CLIs).
- **[CLI-02] `[test]` Universal `--output text|json` & stream purity:** Every subcommand supports
  `--output text|json`. `stdout` emits only the primary result or versioned JSON envelope
  (`{ "schema_version": 1, "ok": true, "result": ... }` / `{ "schema_version": 1, "ok": false,
  "error": { "code", "kind", "message", "remediation" } }`). Human `text` mode aligns columns
  with unit headers (`LATENCY_US`, `PRESSURE_KPA`), honors `NO_COLOR`, and disables ANSI/spinners
  when `stdout` is not a TTY.
- **[CLI-03] `[test]` Unit-qualified long flags & compiled operator recovery:** Numeric/time/size
  flags carry units (`--timeout-ms`, `--limit-bytes`, `--max-batch-count`). Scripts, `--help`
  examples, and tests use long-form flags exclusively. Degraded-mode, halt, and restore
  procedures ship compiled inside `<project>-ctl` `--help`/`after_help` and `Error` `Display`.
- **[CLI-04] `[test]` Mandatory `--dry-run` & argv-safe confirmations:** Every mutating/actuating
  command supports `--dry-run` showing the planned diff and blast radius. High-consequence
  commands require typing the exact target ID interactively or supplying a single-use signed
  confirmation via **`--confirm-token-file <0600-path>` or `stdin`/FD** (never raw tokens on
  `argv`). Interlock-bypassing `--force` flags are forbidden.
- **[CLI-05] `[test]` Total exit codes & fast zero-I/O introspection:** Exit codes map cleanly
  (`0` success, `2` invalid input/config, `3` auth/policy denial, `4` transport/hardware
  connectivity, `5` operational interlock/domain halt, `1` unexpected operational fault; release
  `assert!` bugs fail-stop via OS `SIGABRT` `134`). `--help`, `--version` (SemVer, Git SHA,
  target triple, `rustc`), and shell completions run with zero disk, config, or network I/O.

---

## 21. Governance and Independent Assurance

- **[GOV-01] `[review]` Multi-owner governance & in-code decision ledger:** Critical architecture,
  security, dependency, and `CONSTITUTION.md` amendments require **multi-party owner review**
  (eliminating bus-factor 1). Active design rationales and rejected alternatives live in
  `//! # Design Decisions` and `Cargo.toml` `# Why:` comments; history lives in self-contained
  Git commit bodies (`git blame`).
- **[GOV-02] `[review]` Change classes:**

| Class | Scope | Mandatory Gate |
| :--- | :--- | :--- |
| Comment / Spec | `//!` or `///` clarity, intra-doc links, glossary | `cargo doc --document-private-items`, `cargo test --doc` + review |
| Code | Feature, clean-cut refactor, bug fix | Full `cargo xtask ci`; class-immunity closure for bugs |
| Configuration | Limits, endpoints, hardware calibration | Typed schema check, `--dry-run` diff, audit record, controlled restart |
| Architecture | Layer, crate split/merge, store, authority, dep | `//! # Design Decisions` / `# Why:` + `arch-gate` + multi-owner sign-off |
| Emergency | Active incident containment | Fail-safe halt/mitigation first; full tests + class immunity within 24h or revert |

- **[GOV-03] `[review]` Commits, problem tracking & post-incident class immunity:** Conventional
  Commits with self-contained bodies; never mix structural refactoring with behavior changes;
  linear history. Every safety anomaly is tracked by issue ID (`#123`) until closed by: (1) a
  red-before-green regression test, (2) a workspace-wide sibling sweep, and (3) escalating
  prevention up the §14 enforcement ladder (type/typestate, lint, or self-tested `arch-gate`
  rule). Run monthly dependency batches, monthly toolchain bumps through `nightly`, quarterly
  `cargo-llvm-lines`/`cargo-geiger`/threat reviews, and periodic restore & emergency-halt drills.

- **[GOV-04] `[review][test]` Bind evidence to the release.** The signed §14.2 manifest
  identifies the commit, constitution and lockfile digests, toolchain, target, profile,
  features, configuration digest (secret references only), schema versions and artifact
  digests. For each required check retain its command, inputs, result and immutable evidence
  reference. Include proof bounds, seeds and tested hardware where relevant. Compare expected
  checks with completed results. Missing, skipped, stale or failed checks block release.
  Test rejection by removing a required result and by substituting a different artifact
  digest. Verify the signature and deployed inputs before activation. Any candidate change
  invalidates sign-off. Store generated evidence with the release.
- **[GOV-06] `[arch-gate][review]` Self-verifying constitution amendments:** Every amendment
  passes a mechanical integrity check before merge: rule IDs are unique and defined once, every
  rule ID and section cross-reference resolves, headings and table-of-contents anchors match, and the
  checker has live-needle controls proving it rejects an undefined rule, a dangling section and a
  duplicate ID. The pinned gate version and checker output are recorded with the amendment.
- **[GOV-07] `[arch-gate][review]` Conformance ledger:** Every rule declares its enforcement owner
  in its tag list. `xtask conformance` prints a ledger mapping each rule to its owners and
  reference-evidence status: `demonstrated` (a named proof path exists on disk or a registered
  lane command runs), `declared` (an owner is named but the reference has no verified proof), or
  `review-only`. The ledger is a burn-down list: `declared` is never reported as proof.
  `arch-gate` fails on a rule without a recognised owner tag, a duplicate rule ID, a stale
  evidence entry, or a demonstrated entry whose proof path does not exist. Unknown rules are
  never silently ignored. Every rule tagged `[arch-gate]` or `[test]` must name an existing
  detector or registered lane in the conformance ledger. A promised mechanism that does not
  exist is drift: implement it, or retag the rule `[review]`, in the same amendment - never
  leave the promise silently standing.

---

## 22. Independent Review and Certification Checklist

An independent reviewer records the revision, decision and evidence for each check in scope.
Authors cannot approve their own changes. Failed or unverified requirements block approval.

- **Build-up PRs** declare the milestone and scope implemented so far. Apply §21 change
  gates and §22 checks to that scope. Record each outstanding check, owner and target
  milestone. Keep deployment disabled. A milestone requires all §0.3 deliverables through
  that stage. Stage 0 lands the signed operating envelope, `[HAZ-*]`/`[INV-*]` seeds, `L0`
  glossary and config schema before structural work begins ([CHAR-08], [CHAR-12]). Reviewers
  reject any conformance claim based on in-place retrofit or on a tree that predates this
  document. Existing controls cannot be downgraded.
- **Production PRs** require all checks in scope and the union of applicable §21 change gates.
  Review release controls in checks 1 and 25 against the proposed change.
- **Stage 3 and deployment** require all checks in scope against the exact release candidate,
  including actual release results and recovery evidence. PR approval alone cannot authorize
  deployment. Emergency containment follows §21 without conferring release approval.

1. **Gate evidence & pinned version (`[CHAR-03]`, `[LINT-04]`, `[BLD-05]`):** did `cargo xtask ci`
   exit `0` offline with zero warnings, zero `#[allow]`/`#[deprecated]` attributes, and pinned
   version? Does the release gate reject incomplete or mismatched evidence per `[GOV-04]`, and do
   two clean builds produce identical binary digests per `[BLD-05]`, and does the conformance
   ledger cover every rule per `[GOV-07]`?
2. **In-code specification & traceability (`[CHAR-07]`, `[DOC-01]`, `[DOC-03]`, `[VER-02]`):** do
   `core/src/lib.rs` (`//! # Glossary`), `//! # Threat Model`, `//! # Resource Budget`,
   `//! # Design Decisions`, `[INV-*]` IDs, and transition matrices pass `cargo doc --no-deps
   --document-private-items` and `cargo test --doc`? Are deviations from the signed operating
   envelope explained and hazards linked to verified controls and recovery tests per `[CHAR-09]`
   and `[CHAR-10]`, with bidirectional `[HAZ-*]`/`[INV-*]` traceability machine-checked per
   `[DOC-03]`?
3. **Closed-world anatomy, zero external docs & zero `mod.rs` (`[ARCH-06]`, `[MOD-01]`):** do
   root entries match §1.2 (`README.md <= 50` lines, zero `docs/`, zero subcrate `.md`), with
   layer skeletons, native artifacts confined to declared directories with zero
   foreign-language program literals in Rust source (or documented compiler-lint evidence),
   zero `mod.rs` anywhere, and zero `build.rs` in `crates/*`?
4. **`L0` compiler lock & isolated `xtask` (`[ARCH-01]`, `[ARCH-06]`):** does `L0 core` enforce
   `#![cfg_attr(not(test), no_std)]` with empty `[dependencies]`, and does `xtask` satisfy its dependency
   allowlist (verifying `MANIFEST.sha256` via OS `sha256sum`/`shasum`)?
5. **Concrete Sans-IO & sibling DAG (`[ARCH-02]`–`[ARCH-05]`, `[ARCH-10]`):** are `L2b` engines
   concrete non-generic structs (`step(now, event, &mut outbox)`) with zero proc-macros, async,
   I/O, wall clock, leaked external types, or unordered `HashMap`/`HashSet`, isolated from `L2a`
   with DAG depth `<= 4`?
6. **Compile-speed & de-monomorphization (`[BLD-01]`–`[BLD-04]`, `[SAFE-12]`):** are dev/test
   profiles tuned (`line-tables-only`, `opt-level = 2` on `"*"`), is `.cargo/config.toml` static,
   is each crate capped at **one** `tests/it.rs`, are generics > 15 SLOC de-monomorphized, and is
   `#[inline]` absent without benchmark proof?
7. **Single path (`[MOD-06]`):** is every `pub` item reachable through one canonical path (no
   preludes, glob re-exports, or compatibility aliases)?
8. **Naming grammar & SLOC ceilings (`[NAM-01]`–`[NAM-03]`, `[BUD-01]`):** are all 20 weasel
   words and ad-hoc abbreviations absent, do singular/plural, symmetry, and unit suffixes hold,
   and does every unit meet §3 SLOC and `src/`/`tests/` 12-entry ceilings?
9. **Bounded execution (`[SAFE-01]`–`[SAFE-03]`):** is recursion absent, and does every loop,
   queue, channel, cache, batch, and decoded collection enforce an explicit upper bound?
10. **Assertions & zero silent discards (`[SAFE-05]`, `[SAFE-06]`, `[ERR-03]`):** do operational
    errors return typed `Result`s (zero `let _ =`/`.ok()` discards, zero `unwrap`/`expect` in
    production), while internal invariants use release-active pair `assert!` and `const { assert! }`?
11. **Authority & graded interlocks (`[AUTH-01]`–`[AUTH-05]`):** are dangerous actions guarded
    by typestates, active monotonic watchdogs, and value-consumed permits (`trybuild`-proven),
    with `Nominal -> Degraded -> SafeHold -> EmergencyHalt` blast-radius isolation, and does a
    POST gate every `SafeHold -> Nominal` arming with a redacted effective-config dump?
12. **Checked domain math, SI units, clocks & plausibility (`[NUM-01]`–`[NUM-08]`):** are
    `f32`/`f64`, `usize`, and the full `[NUM-01]` operator set excluded from domain quantities;
    are iterators used over cursor math; are money, SI units, `Index`/`Count`/`SizeBytes`
    strongly typed; are `Clock` and `Entropy` injected with distinct clock-domain newtypes and
    suspend-aware leases; is the FP profile deterministic; are semantic literals single-owned
    constants; and do feeds enforce freshness and slew-rate plausibility?
13. **State machines, fail-stop & replay (`[FSM-01]`–`[FSM-05]`):** does every state have one
    writer, tested transition matrix, sealed terminals (`supersedes_id`), first-class `Ambiguous`,
    persist-before-effect, cold-start reconciliation, clear `SIGABRT` vs `SafeHold` separation,
    and bit-exact `<project>-replay`?
14. **Storage & keyed tamper integrity (`[STOR-01]`–`[STOR-07]`, `[WIRE-02]`–`[WIRE-05]`):** are
    write tx short, append-only tables engine-protected, CRC32C bit-rot separated from keyed
    HMAC/Ed25519 signed checkpoints, durability settings test-verified, explicit-endianness
    frames verified before parsing, and migrations numbered, checksummed and applied with bound
    artifact-owned statements?
15. **Generational arenas & two-plane memory (`[MEM-01]`–`[MEM-05]`, `[MEM-09]`–`[MEM-11]`):**
    are hot `core`/`engine` paths zero-alloc (proven via external counting allocator) over
    `FixedArena`/`SlotId` with non-wrapping generations, free of `Arc<Mutex<T>>` soup, paced by
    bounded batch drains with priority halt lanes, within stack/type-size budgets, with explicit
    queue overflow policies, and with panic-free non-blocking `Drop` plus consuming `close`?
16. **Edge async & ARM64 atomics (`[MEM-06]`–`[MEM-08]`, `[MEM-12]`):** are async workers
    blocking-guarded, lock-free across `.await`, timeout-bounded, cancel-safe with documented
    proofs, free of control-flow `Ordering::Relaxed`, governed by a total lock order and explicit
    poisoning policy, and wired into phased shutdown?
17. **Zero `unsafe` & supply chain (`[DEP-01]`–`[DEP-04]`):** is
    `#![forbid(unsafe_code)]` active workspace-wide, `--locked` enforced, prod
    `multiple-versions = "deny"` clean, banned crates absent, and every compile-time-executing
    dependency on the reviewed allowlist?
18. **Closed core enums & clean-cut evolution (`[SAFE-09]`, `[EXT-01]`–`[EXT-03]`):** are internal
    workspace enums closed (no `#[non_exhaustive]`, no `_ =>`), adapters open at `L2a`, and shims
    or V1/V2 runtime branches absent?
19. **Zero-flake verification, DST & `kani` (`[VER-01]`–`[VER-05]`):** does every test fail when
    guarded behavior is removed, run deterministically, trace to `[INV-*]`, and pass DST, `kani`,
    `cargo-mutants`, and `kill -9` crash recovery?
20. **Class-immunity closure (`[GOV-03]`):** for bug fixes, was the test red first, was the
    workspace swept, and was prevention escalated into a type, lint, or self-tested `arch-gate`?
21. **Secrets, observability & OS hardening (`[SEC-02]`–`[SEC-08]`):** are secrets zeroizing with
    manual redacted `Debug`, absent from env/`argv`, MACs checked via `ConstantTimeEq`, paths
    jailed, `sh -c` absent, HashDoS prevented, key custody & anti-rollback enforced, redaction
    canary-tested, telemetry non-blocking and bounded, metric cardinality bounded, dumps disabled,
    and banned crypto primitives absent?
22. **DX & 3-part diagnostics (`[DX-01]`):** do `quick`/`verify` run offline post-bootstrap, do
    failures emit 3-part diagnostics, and do DST/fuzz failures print 1-command reproducers?
23. **Operator CLI contract (`[CLI-01]`–`[CLI-05]`):** do CLIs follow `<bin> <noun> <verb>`,
    support `--output text|json` on pure `stdout`, use unit-suffixed long flags, embed recovery
    in `--help`/`Error`, provide `--dry-run`, use `--confirm-token-file`/FD (never `argv`), ban
    interlock-bypassing `--force`, and run `--help`/`--version` with zero I/O?
24. **Compiler-checked in-code truth (`[DOC-01]`, `[DOC-02]`):** do `//!` and `///` docs explain
    *why* with valid `[`intra::doc`]` links and zero meta-comments, matching `core` `//! # Glossary`?
25. **Independent sign-off (`[GOV-01]`, `[CHAR-07]`):** has an independent reviewer verified
    every item above with fresh gate evidence and confirmed predictable placement for a new
    engineer?
