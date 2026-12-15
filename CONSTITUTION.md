# Critical-Systems Rust Codebase Constitution

> **Status:** NORMATIVE · **Version:** 5.0 · **Owner:** repository owner
>
> The uncompromising architecture, safety, compile-speed, extensibility, and code-quality law for
> mission-critical Rust codebases. Priority order is absolute:
> **Safety > Correctness > Determinism > Performance > Developer & Operator Experience**.
> Code and its in-source comments are the **sole source of truth** — external documentation trees
> are forbidden. Every rule is mandatory: there are no `SHOULD` or `MAY` clauses, zero backward-
> compatibility shims, zero migration debt ratchets, and zero waivers. Architectural perfection is
> chosen over short-term convenience at every boundary — even when compliance requires a
> clean-slate rewrite.

---

## 0. Charter, Application and Operational Protocols

### 0.1 Target critical systems

This constitution governs high-consequence systems where software defects cause capital loss,
hardware destruction, mission failure, safety hazards, or security compromise:

- **Financial, custody and market infrastructure:** trading and execution engines, ledgers,
  payment and clearing rails, settlement kernels, treasury and custody vaults.
- **Defense, aerospace and autonomous systems:** flight and mission control, tactical C2,
  guidance and navigation, UAV/UGV/marine autonomy, sensor-fusion and fire-control pipelines.
- **Robotics and high-value hardware actuation:** industrial robotics, precision manufacturing
  and semiconductor tooling, satellite ground/payload control, optical and telecom hardware.
- **Safety-critical infrastructure and control:** energy, grid and SCADA controllers, medical and
  laboratory instrumentation, rail and transit interlocking.
- **Cryptographic and high-assurance security infrastructure:** HSM/KMS control planes, signing
  authorities, zero-trust policy engines, tamper-evident audit authorities.

### 0.2 Normative force

- **All-or-nothing adoption:** a repository adopting this document adopts every rule in full.
  Partial adoption is non-compliance.
- **Code + comments are the single source of truth:** 100% of architectural specifications,
  domain glossaries, invariants, state-transition matrices, wire layouts, resource budgets,
  design rationales, and operator recovery steps live inside `.rs` source files (`//!`, `///`,
  `//`), manifest comments, and compiled CLI `--help` / error outputs, compile-checked by
  `rustc` and `rustdoc` (§16). External `docs/` folders, standalone ADR files, runbooks, wikis,
  and per-crate `README.md` files are **forbidden**.
- **Zero debt, zero shims, zero ratchets:** allowlists, debt trackers, `#[allow]` overrides,
  `#[deprecated]` items, compatibility wrappers, and flaky-test quarantines never exist in the
  repository. Any deviation is a defect fixed immediately, or `CONSTITUTION.md` itself is amended
  first via an owner-approved commit recording the rationale and rejected alternatives (§21).

### 0.3 Operational protocols

This document governs four operational modes across engineers, reviewers, and automated
engineering systems:

1. **Planning & `.rs` specification-before-bodies:** no function bodies or runtime wiring are
   written for a new system or subsystem until a **compiling `.rs` specification skeleton** passes
   `cargo doc --workspace --no-deps --document-private-items`:
   (a) ubiquitous domain terms linked in `crates/<project>-core/src/lib.rs` (`//! # Glossary`,
   §16), (b) conservation laws, trust boundaries, and fault-containment zones in crate/module
   `//! # Invariants` headers + `const { assert!(...) }`, (c) state-machine single-writer and
   transition matrices in the owning state module's `//!` header (§8), (d) network/disk/memory/CPU
   budgets in the crate's `//! # Resource Budget` header (§18), and (e) exact domain types, enums,
   and documented signatures (`/// # Errors`, `# Panics`) placed in the closed-world anatomy
   (§1.2).
2. **Architectural & implementation decisions:** every design trade-off resolves strictly by
   `Safety > Correctness > Determinism > Performance > Developer & Operator Experience`, enforced
   in order by `Compile-Time Types > Compiler/Clippy/Rustdoc Lints > Executable Arch-Gate >
   Code Review`.
3. **Adversarial review & audit:** rubber-stamp approvals are forbidden. Reviews actively attempt
   to falsify invariants, cite `[§X.Y] path:line`, state the concrete financial, physical, or
   security failure mode, verify that tests fail when guarded logic is removed, and block merge
   on any `"no"` in §22.
4. **Clean-slate codebase convergence:** when bringing a non-compliant codebase under this
   constitution, never bend the target architecture, folder anatomy, or type model to minimize
   diff size or preserve legacy boundaries:
   - *Extract the specification into `L0` headers & fixtures first:* capture the domain glossary,
     conservation/safety invariants, and state-machine transition matrices directly in compiling
     `L0` `//!` module headers and black-box golden test fixtures under `fixtures/`.
   - *Establish the gate:* put zero-dependency `xtask` and `arch-gate` (§14.1) in place first so
     every rule is mechanically enforced from commit one.
   - *Rebuild cleanly bottom-up:* author pure crates in topological order (`L0 core` ->
     `L1 ports` -> isolated siblings `L2a adapters` and `L2b engines` -> `L3 bins/*`) in the
     exact canonical file anatomy (§1.2), replacing legacy code outright rather than wrapping or
     carrying debt. In-place edits are permitted only when a crate already conforms to the
     diamond DAG and concrete value-boundary Sans-IO architecture.

---

## 1. Workspace, Crate DAG and Closed-World Anatomy

### 1.1 Diamond dependency graph, `#![no_std]` `L0 core`, and value-boundary Sans-IO

The workspace is a wide, shallow directed acyclic graph with isolated sibling middle layers:

```text
                  ┌───────────────────────────────────────┐
                  │ L3  bins/<project>-<role>             │  composition roots: CLI/config, arenas,
                  │     (deployment binaries)             │  pumping events <-> Outbox <-> adapters
                  └───────────────────┬───────────────────┘
                           depends    │    depends
                     ┌────────────────┴────────────────┐
                     ▼                                 ▼
  ┌─────────────────────────────────────┐   ┌─────────────────────────────────────┐
  │ L2a crates/<project>-adapter-*      │   │ L2b crates/<project>-engine-*       │
  │     external & hardware I/O:        │   │     concrete non-generic Sans-IO:   │
  │     wire/DB DTOs, codecs, drivers   │   │     step(now, event, &mut outbox)   │
  └──────────────────┬──────────────────┘   └──────────────────┬──────────────────┘
                     │      STRICT SIBLINGS: neither may       │
                     │      depend on the other                │
                     └────────────────┬────────────────┬───────┘
                                      ▼                ▼
                  ┌───────────────────────────────────────┐
                  │ L1  crates/<project>-ports            │  synchronous envelopes, adapter driver
                  └───────────────────┬───────────────────┘  contracts, horizontal crypto traits
                                      ▼
                  ┌───────────────────────────────────────┐
                  │ L0  crates/<project>-core             │  #![no_std] (+ alloc), ZERO deps:
                  └───────────────────────────────────────┘  types, units, math, state transitions
```

A strict DAG makes an illegal dependency a **Cargo build failure, not a review comment**:

- **`L0 core` is `#![no_std]` with zero third-party dependencies:** `src/lib.rs` begins with
  `#![no_std]` (`extern crate alloc;` permitted for deterministic ordered containers such as
  `BTreeMap` and pre-allocated `Vec`), and `[dependencies]` in `Cargo.toml` is **empty**. Using
  `#![no_std]` as a language-level compiler lock makes `std::fs`, `std::net`, `std::env`,
  `std::thread`, `std::process`, `std::time::Instant::now`, `println!`, and randomized `HashMap`
  **physically uncompilable inside `L0 core`**.
- **`L1 ports` and `L2b engines` are 100% proc-macro-free and synchronous:** neither depends on
  `serde`, `clap`, `sqlx`, `tokio`, `thiserror`, or any procedural-macro or I/O crate. `L1 ports`
  depends only on `L0 core`; `L2b engines` depend only on `L0 core` and `L1 ports`.
- **Concrete value-boundary Sans-IO (`L2b engines` have zero generic port parameters):**
  `L2b` engines are **concrete non-generic structs** (`pub struct Engine`), never hyper-generic
  `Engine<S: Store, B: Bus, C: Clock, W: Watchdog>`. All vertical I/O (monotonic time, inbound
  packets/commands, storage completions) enters as concrete values and emits typed outbound
  effects into a pre-allocated `&mut Outbox`:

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
  at the `L3 bins/*` composition root** and **(b) rare synchronous horizontal capability
  providers** (e.g., `&dyn SignatureVerifier` or `&dyn SnapshotReader` when datasets provably
  exceed bounded RAM).
- **Zero leaked third-party types:** `L0 core`, `L1 ports`, and `L2b engines` never expose any
  external crate type in a public signature. Wire and database DTOs (`#[derive(Serialize,
  Deserialize)]`) live exclusively in `L2a adapter-*/src/codec.rs` and convert to `L0` domain
  types via validated `TryFrom`.
- **`L2a adapters` and `L2b engines` are strictly isolated siblings:** neither may depend on the
  other. `L2a adapters` translate protocols and transport I/O without business policy, risk
  rules, or state-machine orchestration.
- **`L3 binaries` (`bins/*`) are thin composition roots:** they wire concrete `adapters` and
  `engines` around an event-loop bridge and own process lifecycle (CLI parsing, signals,
  telemetry init, phased shutdown). Zero domain logic lives in `bins/*`. Every library crate has
  at least one workspace dependent (orphan libraries fail `arch-gate`), and no library ever
  depends on a binary.
- **Single authority per concern:** exactly one component owns command admission, interlock/halt
  state, the leader or hardware lease, status projection, policy approval, and audit append.

### 1.2 Closed-world repository and internal crate anatomy

Every file and folder in the repository has one exact place. Unlisted root files, stray dotfiles,
Makefiles, shell scripts, or ad-hoc root folders fail `arch-gate`:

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
├── deny.toml                        # cargo-deny: licenses, advisories, bans (multiple-versions=deny)
├── CONSTITUTION.md                  # sole normative architectural and code-quality law
├── AGENTS.md                        # 3-line auto-binding pointer to CONSTITUTION.md
├── CLAUDE.md -> AGENTS.md           # symlink for automatic Claude Code enforcement
├── README.md                        # <= 50 lines: system identity + cargo xtask commands ONLY
├── bins/                            # L3 deployment binaries (one crate per operational role)
│   ├── <project>-controller/        # live hardware / ledger / execution daemon
│   │   ├── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   │   └── tests/{it.rs, it/<noun>.rs}
│   ├── <project>-ctl/               # operator CLI (ships compiled recovery help; zero daemon stack)
│   │   ├── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   │   └── tests/{it.rs, it/<noun>.rs}
│   ├── <project>-replay/            # bit-exact offline flight-recorder replay binary
│   └── <project>-migrate/           # offline schema/state migration & backup verifier
├── crates/                          # flat directory of cohesive library crates (ZERO .md files)
│   ├── <project>-core/              # L0 #![no_std] zero-dep model (lib.rs owns //! # Glossary)
│   │   └── src/{lib.rs, error.rs, id.rs, unit.rs, time.rs, arena.rs, policy.rs, <entity>.rs}
│   ├── <project>-ports/             # L1 synchronous envelopes & driver/verifier contracts
│   │   └── src/{lib.rs, error.rs, event.rs, outbox.rs, store.rs, bus.rs, crypto.rs}
│   ├── <project>-engine-<domain>/   # L2b concrete synchronous Sans-IO kernel
│   │   └── src/{lib.rs, error.rs, config.rs, state.rs, step.rs, interlock.rs, reconcile.rs}
│   ├── <project>-adapter-<target>/  # L2a external wire/DB/bus adapter (codec.rs owns wire spec)
│   │   └── src/{lib.rs, error.rs, config.rs, codec.rs, driver.rs}
│   └── test-support/                # dev-only fakes, port contract suites, deterministic simulator
├── xtask/                           # ZERO-DEP (std-only) workspace gate, replay & automation binary
├── fuzz/                            # cargo-fuzz targets + fuzz/corpus/<target>/
├── benches/                         # deterministic instruction-count & latency benchmarks
└── fixtures/                        # golden wire/hash/replay vectors + MANIFEST.sha256
```

- **Zero external `docs/` or crate `README.md` files:** no `docs/` directory and no `.md` files
  inside `crates/`, `bins/`, `xtask/`, `fuzz/`, `benches/`, or `fixtures/` may exist. Root
  `README.md` is capped at **<= 50 lines** (1-paragraph system identity + `cargo xtask` commands
  only; architectural prose in `README.md` is forbidden).

- **Optional `deploy/` directory:** container specs, systemd units, and provisioning manifests
  live exclusively under `deploy/`, never at repository root.
- **Zero-dependency `xtask` & `build.rs` ban:** `xtask/Cargo.toml` has an **empty
  `[dependencies]` table** (`std` only), compiling from cold in < 0.5s. `build.rs` scripts are
  **forbidden in all `crates/*` libraries**; `bins/*` may use a minimal `build.rs` solely to
  embed Git commit SHA / toolchain strings with explicit `cargo::rerun-if-changed=.git/HEAD` so
  incremental builds never re-trigger needlessly.
- **Mandatory layer skeleton files:**
  - Every fallible crate defines its single error taxonomy in **`src/error.rs`** (always
    singular; never `errors.rs` or scattered across leaf files).
  - `L2a adapter-*`: `config.rs`, `codec.rs` (DTOs & wire/DB encoding), `driver.rs` (or
    `client.rs`), and `error.rs`, plus domain leaves within the 12-entry cap.
  - `L2b engine-*`: `config.rs`, `state.rs`, `step.rs`, `interlock.rs`, `reconcile.rs`, and
    `error.rs`, plus domain leaves within the 12-entry cap.
  - `L3 bins/*`: `main.rs` (<= 50 lines), `cli.rs`, `config.rs`, `run.rs`, and `output.rs`.
- **Crate naming grammar:** every crate matches `<project>-core`, `<project>-ports`,
  `<project>-engine-<noun>`, `<project>-adapter-<target>`, `test-support`, `xtask`, or
  `<project>-<role>` under `bins/`.
- **Single workspace manifest & automatic discovery:** root `Cargo.toml` owns `edition = "2024"`,
  `rust-version`, `version`, `license`, `[workspace.dependencies]`, and `[workspace.lints]`;
  members inherit via `.workspace = true`. `CONSTITUTION.md` is the sole normative law;
  `AGENTS.md` (with `CLAUDE.md` symlinked to it) holds only a 3-line pointer binding automated
  tools and reviews to `CONSTITUTION.md`.

### 1.3 Binaries and feature isolation

- **One binary per operational role:** `<project>-ctl` never links live hardware drivers or
  daemon network stacks; `<project>-controller` never compiles simulation harnesses.
- **Disjoint role features:** environment capabilities (`live-io`, `sim`) are mutually exclusive
  and built/linted in **separate Cargo invocations** to prevent feature unification leaks.
- **Minimal additive features:** set `default-features = false` everywhere supported. Features
  are strictly additive and never mutate existing item semantics. `#[cfg(feature = ...)]` is
  confined to `bins/*` and adapter selection — forbidden in `core`, `ports`, and `engines`.
- **Powerset verification:** `cargo hack --feature-powerset` runs nightly; `workspace-hack`
  crates are forbidden.

### 1.4 Wide-and-shallow DAG topology and crate split/merge triggers

- **Maximum DAG depth `<= 4`:** internal dependency chains never exceed 4 hops
  (`core -> ports -> adapter/engine -> bin`). Deep vertical crate chains serialize compilation;
  wide horizontal sibling `adapter-*` and `engine-*` crates maximize multi-core Cargo `.rmeta`
  pipelining (§12.1).
- **Split a crate when any one holds:**
  1. Two modules pull disjoint external dependencies or proc-macros.
  2. Two subsystems have independent failure blast radii, authorities, or deployment roles.
  3. A single crate exceeds **12,000 production lines** and becomes the critical-path bottleneck
     in `cargo build --timings`.
- **Merge sibling crates in the same layer when any one holds:**
  1. Two crates change together in lockstep across > 50% of commits and share identical
     dependencies.
  2. Newtype wrappers exist solely to work around Rust's orphan rule between prematurely split
     same-layer crates.
  3. A micro-crate under ~300 lines has a single consumer and isolates neither an external
     dependency nor an authority boundary.

---

## 2. Modules, Files and Formal Naming Grammar

### 2.1 The zero-exception module convention (`mod.rs` banned 100% everywhere)

- **Zero `mod.rs` files in the repository:** `find . -name mod.rs` must return **zero results**.
  - Production modules: `src/x.rs` with children in `src/x/<child>.rs`.
  - Multi-file unit-test subtrees inside `src/x.rs`: declare `#[cfg(test)] mod tests;` backed by
    `src/x/tests.rs` and children in `src/x/tests/<case>.rs`.
  - Crate integration tests: a **single** root `tests/it.rs` (`mod it { mod <topic>; }`) backed
    by `tests/it/<topic>.rs` (§13.1).
- **No root `src/tests.rs`:** crate-level tests live either inline in `src/lib.rs` (<= 150 lines)
  or in `tests/it.rs`.

### 2.2 Thin module roots and bounded depth

- **Thin roots:** `lib.rs` and any parent `x.rs` owning an `x/` folder contain only `//!` docs,
  `mod` declarations, and deliberate facade `pub use` exports — **<= 100 lines** (`main.rs`
  **<= 50 lines**). Implementation logic lives exclusively in leaf files.
- **Maximum depth:** directory nesting below `<crate>/src/` is at most **3 levels**.

### 2.3 Directory ceilings

- **12-entry cap:** every directory under `src/`, `tests/`, and `fixtures/` holds at most **12
  entries** (the flat `crates/` directory is exempt).
- **Path-qualified uniqueness:** repeated directory names are valid only when parent paths
  disambiguate them without opening files (`adapter-can/src/frame` vs `adapter-tcp/src/frame`).

### 2.4 Formal naming grammar and lexical symmetry

- **Banned weasel and vague OOP words (`arch-gate` enforced):** the tokens `util`, `utils`,
  `helper`, `helpers`, `common`, `shared`, `misc`, `base`, `manager`, `handler`, `processor`,
  `service`, `data`, `info`, `obj`, `val`, `tmp`, `temp`, `new2`, and `v2` are **forbidden** in
  crate, directory, file, module, trait, type, and variable names. Name every item for the exact
  domain invariant, physical role, or transformation it owns (`AdmissionGate`, `WatchdogLease`,
  `CanFrameCodec`, `reconcile.rs` — never `OrderManager` or `DataProcessor`).
- **Ubiquitous single-word glossary:** every domain concept defined in
  `crates/<project>-core/src/lib.rs` (`//! # Glossary`, §16) uses **one exact word** across Rust
  types, variables, SQL columns, wire JSON keys, CLI flags, and metrics.
  Ad-hoc abbreviations (`cfg`/`conf`, `ctx`, `msg`, `tx`/`txn`, `src`/`dst`, `idx`, `cnt`, `sz`)
  are forbidden (`config`, `context`, `message`, `transaction`, `source`/`target`, `index`,
  `count`, `size_bytes`; primitive loop indices `i`/`j` in tight slice math are the sole
  exception).
- **Singular versus plural grammar:**
  - Files, structs, enums, traits, and type aliases are **always singular** (`error.rs`,
    `command.rs`, `policy.rs`, `enum FaultKind`).
  - Directories grouping multiple distinct domain siblings and collection variables/fields are
    **always plural** (`policies/`, `pending_commands`, `active_leases`).
  - Action-only leaf modules use an imperative singular verb (`reconcile.rs`, `verify.rs`).
- **Lexical and character-length symmetry:** pair counterparts with symmetric nouns/verbs and
  aligned character counts where natural: `source` / `target` (6/6), `encode` / `decode` (6/6),
  `admit` / `abort` (5/5), `arm` / `disarm`, `acquire` / `release` (7/7), `persist` / `recover`
  (7/7), `min` / `max` (3/3).
- **Big-endian unit and qualifier suffixes:** place primary noun first, unit second, and bound
  or statistic last (`latency_us_p99`, `latency_us_max`, `timeout_ms_min`, `pressure_kpa_limit`,
  `batch_count_max`, `frame_bytes_len`). Related identifiers align vertically and expose unit
  mismatches immediately.
- **Acronym casing:** follow standard Rust UpperCamelCase (`CanFrame`, `HsmKeyId`, `UtcTimestamp`,
  `Crc32Digest` — never `CANFrame` or `HSMKeyID`).
- **Top-down file reading order:** every `.rs` file reads strictly top-down:
  (1) `//!` module purpose and invariants, (2) `use` imports (§2.6), (3) constants and
  `const { assert!(...) }` checks, (4) primary public types (fields before constructors/methods),
  (5) inherent `impl`s then trait `impl`s, (6) private helper types and pure leaf functions,
  (7) `#[cfg(test)] mod tests`.

### 2.5 Where code belongs

| Artifact | Mandatory Home |
| :--- | :--- |
| `#![no_std]` zero-dep types, units, money, arenas, state algebra | `crates/<project>-core` (`L0`) |
| Synchronous event/outbox contracts, adapter driver & crypto traits | `crates/<project>-ports` (`L1`) |
| Wire/DB DTOs (`codec.rs`), drivers, TLS, SQL, hardware-bus I/O | `crates/<project>-adapter-*` (`L2a`) |
| Concrete `Engine::step()` kernels, durability ordering, interlocks | `crates/<project>-engine-*` (`L2b`) |
| CLI AST, config load, telemetry init, runtime loop, exit codes | `bins/<project>-*` (`L3`) |
| Adapter fakes, port contract suites, deterministic simulator (DST) | `crates/test-support` (dev-only) |
| Zero-dep (`std`-only) gate, `arch-gate`, seed replay runner | `xtask` (dev-only) |

Cross-cutting helpers have **one** owner module. Duplication is permitted only across two
symmetric call sites marked `// Keep in sync with <path>`; the third site requires extraction.

### 2.6 Imports and single public path

- **Import grouping:** `core`/`alloc`/`std`, external crates, workspace crates, `crate::`,
  `super::`, `self::`, separated by blank lines.
- **No glob imports:** wildcard `use foo::*` is forbidden in production code (`use super::*` is
  allowed strictly inside `#[cfg(test)]`).
- **Single canonical path per public item:** every `pub` item in a crate is reachable through
  **exactly one** public path. `prelude` modules, `pub use foo::*` glob re-exports, re-exporting
  third-party types as crate API, and backward-compatibility aliases are forbidden. Deliberate
  facade exports from private/`pub(crate)` submodules carry `#[doc(inline)]`.
- **Acyclic modules:** sibling module cycles (`a <-> b`) are forbidden.

### 2.7 Visibility boundaries

- **Private by default:** escalate through `pub(super)` and `pub(crate)` before `pub`.
- **Encapsulated invariants:** domain types keep all fields private behind `new` / `try_new`
  constructors and getters without a `get_` prefix. Public fields exist only on crate-private
  adapter `codec.rs` DTOs.

### 2.8 Repository hygiene

- **Pristine tree:** zero build outputs, databases, logs, `.proptest-regressions`, crash dumps,
  or secrets in git.
- **Generated code:** built at compile time into `OUT_DIR`, never committed to git.
- **Hashed fixtures & typed config:** every file under `fixtures/` is listed in
  `fixtures/MANIFEST.sha256` and verified in CI. Configuration parses once at startup in
  `bins/*/src/config.rs` into typed validated structs; stringly lookups and `std::env::var`
  outside `bins/*` are forbidden.

---

## 3. Size Budgets and Structural Limits

| Unit (Rust line counts measure executable SLOC, excluding comments & blanks) | Hard Ceiling | Target |
| :--- | :---: | :---: |
| Executable SLOC per function (`clippy.toml`) | **80** | <= 50 |
| Executable SLOC in binary `main.rs` | **50** | <= 35 |
| Executable SLOC in thin module root (`lib.rs`, parent `x.rs`) | **100** | <= 60 |
| Executable SLOC per production leaf file | **500** | <= 350 |
| Executable SLOC per crate (split threshold, §1.4) | **12,000** | <= 8,000 |
| Executable SLOC in inline `#[cfg(test)]` block | **150** | <= 100 |
| Executable SLOC per dedicated test file (`tests.rs`, `tests/it/*.rs`) | **800** | <= 600 |
| Root `README.md` total lines | **50** | <= 35 |
| Integration test binaries per crate (`tests/it.rs`) | **1** | 1 |
| Internal crate DAG depth (`L0` -> `L3`) | **4** | <= 4 |
| Source column width (`rustfmt.toml`) | **100** | <= 100 |
| Entries per directory (excluding flat `crates/`) | **12** | <= 9 |
| Directory depth below `<crate>/src/` | **3** | <= 2 |
| Parameters per function (`clippy.toml`) | **5** | <= 3 |
| Cognitive complexity per function (`clippy.toml`) | **15** | <= 10 |
| Control-flow indentation depth | **3** | <= 2 |

- **Comments never count against code ceilings:** `arch-gate` measures `.rs` size budgets strictly
  in **non-comment, non-blank executable lines (SLOC)** so thorough `//!` specifications,
  transition matrices, and `///` rationale docs are never truncated to pass a line counter.
- **Immutable gate constants:** enforced simultaneously by `clippy.toml` and `arch-gate` (§14).
  Raising any ceiling to accommodate bloat is forbidden; decompose by domain responsibility.

---

## 4. Control Flow, Assertions, Types and De-Monomorphization

### 4.1 NASA Power-of-10 control flow and deterministic collections

- **Zero recursion:** direct and mutual recursion are forbidden in production code. Use explicit
  iterative loops backed by fixed-capacity stacks so call-stack memory is statically bounded.
- **Put a limit on everything:** every loop, retry budget, queue, channel, cache, batch drain,
  and decoded wire/storage collection has an explicit constant or startup-validated upper bound.
  Long-running event loops assert progress and watchdog invariants every tick.
- **Push `if`s up and `for`s down:** centralize branching decisions (`match` / `if`) in parent
  orchestrators; keep leaf functions pure, branch-free, and operating over pre-validated values
  or contiguous slices/batches.
- **Positive invariants and total space coverage:** write conditions positively (`index < count`,
  never `!(index >= count)`). Replace compound boolean tangles with explicit `match` tables or
  `if / else` trees exposing both positive (valid) and negative (rejected) spaces.
- **Deterministic collections & HashDoS boundary:** unordered `std::collections::HashMap` and
  `HashSet` (`RandomState`) are **forbidden in `L0 core` and `L2b engines`** — randomized
  iteration order breaks deterministic command emission, state hashing, and replay. Use
  `FixedArena` (§11.1), `BTreeMap`, `BTreeSet`, or sorted slices. At untrusted external ingress
  (`L2a adapters`), use `BTreeMap` or DoS-resistant keyed SipHash (never unseeded fast hashers
  exposed to attacker-controlled keys).

### 4.2 Assertions versus operational errors

- **Strict fault dichotomy:**
  - *Operational errors* (I/O failure, timeout, disk full, corrupt wire frame, hardware NACK,
    rate limit, policy denial) are expected environmental outcomes: return a typed `Result<T, E>`
    and handle every variant exhaustively. Never panic on external input.
  - *Programmer bugs / corrupt internal invariants* must **never** be guessed past: enforce with
    `assert!` (**active in release builds**, never `debug_assert!` alone for safety invariants)
    so corrupt state aborts immediately into deterministic supervisor/hardware fail-safe rather
    than corrupting capital or energizing actuators erroneously.
- **Pair assertions:** assert every critical invariant at **two independent boundaries** — right
  before writing to storage or the wire and right after reading back; in both producer and
  consumer.
- **Atomic & compile-time assertions:** split compound checks (`assert!(a); assert!(b);`). Assert
  constant, buffer-size, and framing relationships at compile time via `const { assert!(...) }`.
- **Narrowest variable scope:** bind variables immediately before first use at the smallest block
  scope to eliminate place-of-check to place-of-use (POCPOU) gaps.

### 4.3 Strong types and typestates

- **Parse, don't validate:** existence of a domain value proves validity (`new` only when every
  input is valid by type; `try_new` returning a typed error otherwise).
- **Zero primitive obsession:** wrap every ID, account, sequence number, physical SI quantity,
  monetary value, and key handle in a distinct newtype. Raw `String` identifiers in domain types
  are forbidden.
- **Typestate lifecycles:** encode hardware, session, and protocol state legality in type
  parameters (`Actuator<Disarmed> -> Actuator<Armed>`, `Channel<Unverified> -> Channel<Verified>`)
  so out-of-order operations fail compilation.
- **Algebraic data modeling:** ban boolean parameters (`fn actuate(cmd, true)`) and string mode
  tags in favor of descriptive enums; replace co-dependent `Option` fields with sum types; mark
  cross-crate enums and config structs `#[non_exhaustive]`.
- **Explicit call-site options:** pass explicit option structs rather than relying on hidden
  defaults.
- **Canonical derive & conversion rules:**
  - Derive order: `Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default`.
  - Public types implement `Debug` (redacted if sensitive, §19); human-facing types implement
    `Display`.
  - `as_` = borrowed view, `to_` = allocating/computed transform, `into_` = owning conversion.
    Fallible conversions implement `TryFrom`, never panicking `From`.
- **Total external status mapping:** map external wire/hardware codes explicitly one-by-one
  without catch-all wildcards collapsing unknown codes into valid states; unmapped codes become
  `Unknown`/`Ambiguous` with one test per documented status.

### 4.4 Functions, traits, de-monomorphization and macros

- **Inverse-hourglass functions:** <= 5 parameters (use a typed command struct or validated
  `.build() -> Result<T, E>` builder beyond 5), narrow return type, guard clauses first, <= 3
  nesting levels, zero `&mut` out-parameters, `&self` unless mutation is required, and
  `#[must_use]` on pure functions, builders, capability tokens, and guards.
- **De-monomorphization (polymorphic thin wrapper / non-generic inner function):** generic
  functions duplicate LLVM IR for every concrete instantiation, bloating compile times and
  instruction caches. Any generic function over **15 lines** whose body does not depend on `T`
  throughout must convert arguments at entry and delegate immediately to a concrete inner
  function:

```rust
pub fn load_manifest<P: AsRef<Path>>(path: P) -> Result<Manifest, Error> {
    load_manifest_inner(path.as_ref()) // monomorphized wrapper is 3 lines; heavy body compiles once
}

fn load_manifest_inner(path: &Path) -> Result<Manifest, Error> {
    ...
}
```

- **Benchmark-gated `#[inline]`:** cross-crate `#[inline]` forces MIR emission and repeated
  downstream LLVM optimization. `#[inline]` and `#[inline(always)]` are forbidden unless backed
  by a committed benchmark improvement (§18).
- **Trait discipline:** small single-purpose contracts; seal public traits (`private::Sealed`)
  whenever external impls could break invariants; ban silent no-op default methods; pair every
  `L1` adapter driver trait with a hand-written fake and shared contract suite in
  `crates/test-support`.
- **Async trait rule:** `L0 core`, `L1 ports`, and `L2b engines` contain zero `async fn` and zero
  `Future` types (§1.1). Inside `L2a adapters`, prefer concrete types over generics and static
  generics (`fn f(&self, ...) -> impl Future<Output = T> + Send`) over `dyn`; add `+ 'static`
  only when spawning the future itself.
- **Macros as last resort:** procedural macros are banned in `core`, `ports`, and `engines`. Use
  small hygienic `macro_rules!` only when generics and functions cannot eliminate mechanical
  duplication; macros never hide `return`/`?` control flow or emit undocumented `pub` items.

---

## 5. Authority, Safety Interlocks and Capability Types

Authority over capital, cryptography, or physical hardware is a **compile-time linear value**,
never a boolean flag or caller convention:

```rust
/// Single-use proof that safety interlocks and policy approved one actuation.
#[derive(Debug)]
#[must_use = "unused capability permit drops authority without executing"]
pub struct ActuationPermit {
    command_hash: Digest, // private field: external modules cannot forge
}
// Forbidden on capability tokens: Clone, Copy, Default, Deserialize.
// Consumed by value (`fn dispatch(permit: ActuationPermit, ...)`) so replay fails to compile.
```

- **Unforgeable single-use tokens:** private fields, module-private constructor inside the sole
  authority module, `#[must_use]`, and **no `Clone`, `Copy`, `Default`, or `Deserialize`**.
- **Consumed by value:** protected operations consume the permit **by value**, never `&Permit`.
  `trybuild` compile-fail tests prove unpermitted calls and double-spends fail compilation.
- **Fail-safe boot and triple-proof actuation:** systems boot into `Disarmed` / `Safe`. Moving
  capital or energizing hardware requires three simultaneous proofs: (1) an active monotonic
  watchdog lease, (2) a clear safety interlock, and (3) a value-consumed capability permit.
- **Fault-containment zones & graded degradation:** controllers isolate blast radii across four
  operating modes: `Nominal -> Degraded -> SafeHold -> EmergencyHalt`. Faults in non-essential
  subsystems (telemetry sinks, reporting, or an isolated entity/peer) shed non-critical load,
  block new risk, and stabilize active actuators or positions — **never** crashing or halting the
  primary control loop or healthy peers.
- **OS-enforced local authority:** file locks, domain sockets, and device handles reside in
  owner-only (`0700`) directories verified at startup.
- **Cryptographically bound confirmations:** high-consequence manual actions bind to a single-use
  nonce, a monotonic expiry, and a domain-separated SHA-256 digest of exact parameters (target,
  action, limits). Pending nonces live in a fixed-capacity memory table; consumed nonces persist
  durably before execution.
- **Pure deny-by-default policy & mandatory idempotency:** policy evaluators are pure functions,
  deny by default, record the matched rule ID, and allow **zero remote runtime overrides**. Every
  mutating command carries an explicit idempotency key; repeats return the stored outcome.

---

## 6. Errors

Every fallible crate defines its single error taxonomy in **`src/error.rs`**, exposing an opaque
`pub struct Error` with `.kind() -> ErrorKind`, structured context getters, and 3-part
remediation formatting. `L0 core`, `L1 ports`, and `L2b engines` use the zero-macro `#![no_std]`
pattern below (`thiserror` is permitted only in `L2a adapters`; `anyhow` is forbidden everywhere
except top-level `bins/*/src/main.rs` exit glue):

```rust
//! Canonical zero-macro opaque error taxonomy for L0, L1, and L2b crates (`src/error.rs`).

use core::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ErrorKind {
    CapacityExceeded,
    StaleHandle,
    NumericOverflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    limit: u32,
}

impl Error {
    #[must_use]
    pub const fn new(kind: ErrorKind, limit: u32) -> Self {
        Self { kind, limit }
    }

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
                "arena capacity exceeded (limit={}); raise startup capacity budget",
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

- **Structured context & `# Errors` / `# Panics` docs:** `Result<_, String>` and re-parsing
  `.to_string()` are forbidden. Propagate errors across layers via explicit `From` impls
  preserving `source()` chains. Every fallible `pub` function documents `# Errors`; every
  `assert!`-guarded `pub` function documents `# Panics`.
- **Closed external outcome table:** every adapter classifies external/hardware responses into
  `Auth | RateLimit | Transient | Permanent | Ambiguous` in `src/error.rs`, tested against every
  documented code. Unrecognized codes and `2xx`/ACK responses with undecodable or checksum-failed
  bodies classify as `Ambiguous` — **never** success or `Rejected`.
- **Zero blind mutation retries:** mutating commands never auto-retry on timeout or `Ambiguous`;
  reconcile authoritative external state first (§8). Only provably idempotent reads retry.
- **Unconditional ban on silent `Result` discards:** `let _ =`, `.ok()`, and
  `.unwrap_or_default()` on `Result` are **forbidden everywhere with zero comment loopholes**.
  Intentionally lossy paths call an explicit named handler (`telemetry::emit_counting_drops(...)`)
  that matches every variant and increments a dropped-event counter.

---

## 7. Numerics, Money, Physical Units and Time

- **Explicit fixed-width integers:** domain, storage, and wire models use explicit widths
  (`u8`..`u128`, `i8`..`i128`). Architecture-dependent `usize`/`isize` appears solely at
  in-memory slice indexing boundaries.
- **No operator-overloaded arithmetic on domain quantities:** under `arithmetic_side_effects =
  "deny"` (§14), **never implement `core::ops::{Add, Sub, Mul, Div, Rem}`** on money, physical
  units, counts, or timestamps (operators hide overflow semantics). Expose named checked domain
  methods (`try_add`, `checked_mul_ratio`, `saturating_elapsed_since`) returning typed `Result`s
  or explicit domain bounds.
- **Iterator combinators over manual index math:** traverse slices via `.iter().enumerate()`,
  `.chunks_exact(width)`, `.windows(2)`, `.take(bound)`, and `.zip()` rather than manual
  `i += 1` cursor loops — simultaneously eliminating index-overflow friction and enabling LLVM
  bounds-check elision. Use `.get(index)` on computed or external indices.
- **Distinct `Index`, `Count`, and `SizeBytes`:** never mix 0-based indices, 1-based counts, and
  byte lengths without explicit checked conversions (`index -> count` adds `1`; `count ->
  size_bytes` multiplies by stride).
- **Exact decimal money & explicit rounding:** pair fixed-scale integer minor units or checked
  decimals with currency (`Money { amount, currency }`). `f32`/`f64` is forbidden in accounting,
  pricing, risk, or interlock predicates. Declare rounding mode per rule (midpoint-away-from-zero
  for statutory tax/fees, conservative ceiling for risk/margin/safety clearance, floor for
  executable lot/actuation sizing) and use explicit `div_ceil`, exact division, or floor division.
- **Dimensional SI physical units:** wrap physical quantities in unit-bearing newtypes
  (`Micrometers`, `Millimeters`, `Microseconds`, `Millivolts`, `Milliamps`, `NewtonMillimeters`,
  `MillidegreesCelsius`). Validate `is_finite()` and physical hardware bounds on raw sensor
  floats at adapter ingress before converting into fixed-point domain newtypes.
- **Ingress freshness & slew-rate plausibility:** external sensor, telemetry, and pricing feeds
  enforce **monotonic freshness** (`now_mono - sample_mono <= staleness_ms_max`) **and**
  physical/domain slew-rate plausibility (`|delta| / dt <= slew_rate_max`) prior to state entry.
  Stale or physically implausible readings reject into degraded/quarantine handling.
- **No silent `as` casts:** use lossless `From` or checked `TryFrom`.
- **Deterministic injected time:** one datetime crate (confined to adapters/bins); UTC-only
  storage and wire timestamps; zero calendar-month/day arithmetic on money, risk, or safety
  windows without an explicit day-count convention; wall clock read in **one** adapter module;
  monotonic `MonotonicNanos` passed as a value into all `L0`/`L2b` steps.

---

## 8. Sans-IO State Machines, Watchdogs and Flight-Recorder Replay

Every lifecycle entity (command, actuation, transfer, mission task, lease, workflow) is an
explicit persisted state machine — never ad-hoc booleans or implicit async stack state:

```rust
/// Canonical L0 pure transition: #![no_std], zero deps, deterministic, bounded effects.
pub fn transition(
    state: &LifecycleState,
    event: LifecycleEvent,
    now_mono_ns: MonotonicNanos,
) -> Result<(LifecycleState, BoundedEffects<Effect, MAX_EFFECTS>), Error>;
```

- **Single-writer table:** every state names its sole writer component and truth source (local
  decision, external response, reconciliation). Two writers for one state is a defect.
- **Normative transition matrix:** `From | Event | Guard | Emitted Effect | To` is documented in
  the owning state module's `//!` rustdoc header using intra-doc links (`[`LifecycleState`]`),
  with >= 1 positive test per legal row and negative tests proving every illegal edge rejects.
- **Sealed terminal states:** terminal records emit zero further effects. Retrying business
  intent creates a new record linked via `supersedes_id` with a fresh identity.
- **First-class ambiguity:** `Ambiguous` / `Unknown` is an explicit persisted state resolved
  solely by reconciling the durable record against authoritative external queries — never guessed
  from volatile memory.
- **Generation gating vs external facts:** late internal events from older generations drop with
  an audit record. Authoritative external facts (executions, hardware confirmations, settlements)
  apply **exactly once** keyed by unique external ID enforced by storage constraints.
- **Post-persistence immutability & persist-before-effect:** identity, target, direction, scope,
  and requested magnitude never mutate after creation. Every durable intent transition commits
  and `fsync`s *before* the outer runtime dispatches the corresponding network or hardware effect.
- **Mandatory cold-start reconciliation:** on startup, engines reconcile every `Ambiguous` and
  persisted-but-undispatched record to closure before admitting new commands.
- **Dead-man monotonic watchdog:** active engines emit a watchdog lease renewal into `Outbox`
  only after passing per-tick invariant checks. Lease expiry, tamper mismatch, or invariant panic
  transitions hardware/execution immediately into deterministic `SafeHold` / `EmergencyHalt`.
- **Granular quarantine vs global halt:** per-entity quarantine blocks (cleared only by
  reconciliation) are isolated from global emergency halts.
- **Flight-recorder bit-exact replay:** engines journal every sequenced `InboundEvent` and
  `MonotonicNanos` timestamp so `bins/<project>-replay` replays any production session, near-miss,
  or incident offline **bit-for-bit**, asserting identical state digests and emitted `Outbox`
  effects.

---

## 9. Persistence and Storage Durability

- **Durable intent precedes external action:** commit and `fsync` the justifying record before
  energizing hardware or transmitting a mutating network request.
- **Short, non-suspending write transactions:** enforce single-writer or strict immediate/
  serializable write isolation per partition (`BEGIN IMMEDIATE` in SQLite, serializable/advisory-
  locked tx in Postgres, exclusive append lock in embedded journals). Never hold a transaction
  across network I/O, IPC waits, or suspension points.
- **Exclusive schema ownership & constraint idempotency:** each engine owns its tables/keyspaces;
  unique constraints enforce single application on `command_id`, `external_fact_id`,
  `idempotency_key`, and `consumed_nonce`.
- **Storage-enforced append-only history:** ledgers, external facts, audit chains, flight-
  recorder journals, and state transitions forbid mutation at the storage layer (`BEFORE UPDATE` /
  `BEFORE DELETE` abort triggers in SQL, or sealed CRC32C/SHA-256 segments in append journals).
- **Pair-asserted canonical encodings:** UUIDs as canonical lowercase strings or 16-byte big-
  endian arrays, enums as `snake_case`, money as exact decimal string + currency code, physical
  quantities as fixed-width integers in SI base units, and structured blobs paired with a
  SHA-256 digest column asserted on both write and read.
- **Test-verified durability settings:** every connection sets and **asserts in a test** its
  durability invariants (`WAL` + `synchronous=FULL` + `foreign_keys=ON` + `busy_timeout` in
  SQLite; `synchronous_commit=on` in Postgres; file + parent-directory `fsync` in journals).
- **Forward-only checksummed migrations & verified snapshots:** migrations are numbered,
  transactional, SHA-256 checksummed, and tested against `N - 1` fixtures via
  `bins/<project>-migrate`. Backups use native consistent snapshot APIs, pass automated restore
  verification, and prove crash safety under `kill -9` injection (§13.5).

---

## 10. Wire Protocols, Framing and Cryptographic Canonicalization

### 10.1 Serialization

- **Strict adapter DTOs:** `serde` models live strictly in `L2a adapter-*/src/codec.rs` with
  explicit `rename_all`, `deny_unknown_fields` on all config and control planes, explicit schema
  version tags, and zero `f32`/`f64` fields for money or control setpoints.
- **Golden round-trip & rejection vectors:** every DTO has SHA-256-manifested golden vectors in
  `fixtures/` verifying round-trip fidelity and unknown/malformed field rejection.

### 10.2 Framed protocols, endianness and peer authority

- **Bounded framing & explicit endianness:** frames follow `version || u32_be_len || payload`
  (plus MAC/CRC32C), enforce `frame_bytes_max` *before* slice access, verify integrity *before*
  field parsing, process one request/response per frame in deterministic order, and reject
  truncated frames or trailing bytes. Every multi-byte integer declares endianness explicitly
  (`from_be_bytes`/`to_be_bytes` or `from_le_bytes`/`to_le_bytes`); host-endian binary casts are
  forbidden.
- **Depth- and byte-bounded decoders & monotonic deadlines:** decoders cap total bytes and
  nesting depth; requests carry relative `ttl_ms` deadlines rather than wall-clock timestamps.
- **Authenticated peer identity & authority matrix:** authority derives from mTLS, Unix
  `SO_PEERCRED`, or HSM-signed transport identity (never payload `actor` fields), tested over an
  exhaustive `Role x MessageType -> Allow/Deny` table. Rejections return typed error kind,
  message, and remediation; version mismatches fail closed immediately.

### 10.3 Canonicalization and tamper-evident hash chains

- **Collision-free canonical bytes:** JSON digests use RFC 8785 (JCS) with decimals encoded as
  strings; binary digests use big-endian fixed-width integers and `u32` big-endian length
  prefixes on variable fields.
- **Domain-separated SHA-256 & contiguous audit chains:** prefix digests with
  `SHA256("<project>/<purpose>/v1\0" || canonical_bytes)`; chain audit records from a documented
  genesis hash with contiguous in-transaction sequence numbers and unique `prev_hash`, verified
  at startup (halting and paging immediately on any tamper mismatch).

---

## 11. Data-Oriented Memory, Generational Arenas and Edge Concurrency

### 11.1 Two-plane memory and generational slot arenas

- **Zero-alloc Data / Decision Plane (`L0 core` and `L2b engines`):** pre-allocate all working
  tables, ring buffers, and `Outbox` capacities during startup. **Hot-path `step()` and
  `transition()` calls perform zero dynamic heap allocations**, enforced by a counting-allocator
  test gate (`assert_zero_alloc`).
- **Data-oriented generational arenas over pointer graphs:** store active entities (open
  commands, sessions, actuator tracks, leases) in contiguous pre-allocated arrays indexed by
  64-bit **Generational Slot Handles** rather than pointer-chasing `BTreeMap<Id, Box<Entity>>`
  trees, eliminating cache misses, heap fragmentation, and stale-handle ABA bugs in 100% safe
  Rust:

```rust
/// 64-bit ABA-safe handle into a pre-allocated contiguous `FixedArena<T>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SlotId {
    index: u32,
    generation: u32,
}

pub struct FixedArena<T> {
    slots: Vec<Slot<T>>,      // allocated once via with_capacity(cap) at startup
    free_indices: Vec<u32>,   // O(1) free list; generation bumps on every remove()
}
```

- **Bounded Control / Adapter Plane (`L2a adapters`, startup, cold diagnostics):** heap
  allocations pre-size via `with_capacity(bound)` under hard ingress byte caps, reuse cleared
  scratch buffers across frames (preventing Heartbleed-class buffer bleeds), and store immutable
  sequences as `Box<[T]>` / `Box<str>`. Borrow read views (`&str`, `&[T]`) instead of lazy
  `.clone()` calls.

### 11.2 Single-owner state and paced batching

- **No `Arc<Mutex<T>>` state soup:** shared mutable state behind `Arc<Mutex<_>>` or
  `Arc<RwLock<_>>` is forbidden in `core` and `engines`. Every mutable state graph has **one
  owning thread or engine loop**, fed sequentially over bounded channels with documented
  capacities (`unbounded_channel` is forbidden).
- **Paced batching & priority halt lanes:** engines drain inbound rings in bounded batches
  (`batch_count_max`) at their own cadence, polling emergency halt, watchdog, and health channels
  **first** (`biased;` / priority ring drain) so data floods never starve safety interlocks.

### 11.3 Edge async, ARM64 atomics and process lifecycle

- **Async strictly at the edge:** async runtimes (Tokio) exist solely in `L2a adapters` and
  `L3 bins/*` to bridge sockets/devices into bounded channels feeding synchronous `L2b engines`.
- **Release-mode worker blocking guard:** blocking syscalls, disk I/O, and CPU loops on async
  workers are caught in release builds via a thread-local flag set in `on_thread_start` (never
  `Handle::try_current()`).
- **Lock, ARM64 atomic, and cancellation safety:** synchronous locks never cross `.await`
  (`clippy::await_holding_lock = "deny"`). `Ordering::Relaxed` is **forbidden** except on passive
  monotonic telemetry counters that never gate control flow or memory visibility; synchronization
  atomics use `Ordering::SeqCst` or documented `Acquire`/`Release` pairs naming the guarded
  invariant. Every `select!` arm is cancel-safe, and every I/O call and shutdown phase carries a
  monotonic timeout.
- **Structured concurrency & fail-fast release abort:** every spawned task/thread is named,
  owned, and joined through `Running -> DrainingCriticalOnly -> SafeDisarmAndFlush -> HardStop`.
  `[profile.release]` sets `panic = "abort"` and `overflow-checks = true` with supervisor restart
  rate-limits.

---

## 12. Compile-Speed Architecture and Sub-Second Feedback Loops

Fast compilation is an architectural invariant, not an afterthought — slow builds destroy
verification frequency, developer flow, and automated iteration speed:

### 12.1 Structural compile-speed laws

1. **Proc-macro quarantine:** keeping `L0 core` (`#![no_std]`, zero deps), `L1 ports`, `L2b
   engines`, and `xtask` (`std`-only, zero deps) 100% free of procedural macros (`syn`, `quote`,
   `serde_derive`, `clap_derive`) ensures the domain kernel and gate runner compile from cold in
   **< 1.5 seconds**.
2. **Concrete engines for Cargo `.rmeta` pipelining:** because `L2b` engines are concrete
   non-generic structs (§1.1) and large generic helpers de-monomorphize immediately into
   non-generic inner functions (§4.4), `rustc` emits `.rmeta` early and compiles LLVM machine
   code once per crate in parallel across all CPU cores rather than re-compiling generics in
   every downstream binary.
3. **Single integration-test binary (`tests/it.rs`):** consolidating integration tests into one
   binary per crate eliminates N-binary duplicate linking (§2.1, §13.1).
4. **Library `build.rs` ban:** forbidding `build.rs` in `crates/*` eliminates build-script
   serialization bottlenecks and false incremental cache invalidations.

### 12.2 Cargo profiles, fast parallel linkers and cache harmony

Static `.cargo/config.toml` and workspace profiles eliminate DWARF symbol bloat, slow unoptimized
third-party test execution, legacy single-threaded linking, and IDE/CLI cache thrashing:

```toml
# Cargo.toml — fast dev/test iteration without sacrificing backtraces or dependency speed
[profile.dev]
debug = "line-tables-only"                # Preserves file:line backtraces; cuts DWARF link I/O ~50%
split-debuginfo = "unpacked"              # Keeps debug sections out of linker bottleneck

[profile.dev.package."*"]
opt-level = 2                             # Compiles immutable 3rd-party deps fast once (20x faster DST/proptest)
debug = false                             # Zero debug-symbol bloat for external crates

[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
overflow-checks = true
```

```toml
# .cargo/config.toml — static parallel linker; identical flags for CLI and rust-analyzer
[target.x86_64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"] # Or wild / lld; NEVER pass ad-hoc shell RUSTFLAGS

[target.aarch64-unknown-linux-gnu]
linker = "clang"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
```

- **Zero `RUSTFLAGS` cache thrashing:** ad-hoc environment `RUSTFLAGS` in shells or scripts are
  **forbidden** because any mismatch between terminal `cargo xtask` and editor `rust-analyzer`
  invalidates `target/` fingerprints and triggers full workspace rebuilds. All flags live
  statically in `.cargo/config.toml`.
- **LLVM IR bloat budget:** `nightly` runs `cargo llvm-lines` on binaries and engines to detect
  and eliminate monomorphization regressions early.

### 12.3 Three-tier deterministic feedback loops

| Tier | Command | Wall-Clock Budget | Purpose |
| :--- | :--- | :---: | :--- |
| **Flow loop** | `cargo xtask quick` | **<= 3s** incremental | Instant save-to-feedback: `fmt --check`, affected `clippy`, `arch-gate` (< 100ms), affected unit tests |
| **Pre-commit** | `cargo xtask verify` | **<= 30s** incremental | Full local confidence: per-binary `clippy -D warnings`, `rustdoc` (`--document-private-items`) & doctests, full `nextest`, 256-seed DST, replay check, `assert_zero_alloc`, `fixtures/MANIFEST.sha256`, `cargo-deny`, `cargo-machete` |
| **Merge gate** | `cargo xtask ci` | Hermetic offline | Full proof: `verify` + Miri (`L0`/`L2b`), `trybuild`, `kill -9` crash matrix, CLI JSON/`--dry-run` contracts, diff `cargo-mutants`, fuzz smoke, coverage floors, `cargo-public-api` |

---

## 13. Verification, Deterministic Simulation and Formal Proofs

### 13.1 Test placement and single integration binary

| Verification Kind | Mandatory Location |
| :--- | :--- |
| Focused private-invariant unit tests | Inline `#[cfg(test)] mod tests` (<= 150 lines) |
| Exhaustive unit suites, transition matrices, proptests | `src/<module>/tests.rs` + `src/<module>/tests/<case>.rs` |
| Public crate-API integration tests (**1 binary max**) | `<crate>/tests/it.rs` + `<crate>/tests/it/<topic>.rs` |
| Deterministic Simulator (DST) & port contract suites | `crates/test-support` + engine test suites |
| Subprocess `kill -9` crash matrix & CLI UX contracts | `bins/<role>/tests/it.rs` + `bins/<role>/tests/it/<noun>.rs` |
| Parser and frame-codec fuzz harnesses & corpora | Workspace `fuzz/` crate |

- Multiple top-level `<crate>/tests/*.rs` files are forbidden (enforced by `arch-gate`). Every
  test creates its own RAII `TempDir` by value (never `.keep()`, never writing into repo paths).

### 13.2 Naming, assertions and zero-flake law

- **Sentence naming:** `subject_condition_expected`, testing both positive valid space and
  negative boundary/rejection space.
- **Contract assertions:** one behavior per test; assert on exact typed error variants, fields,
  state digests, and `Outbox` effects — never display strings, logs, or OS scheduling order.
- **Eliminate defective tests:** delete or rewrite any test that cannot fail (tautological),
  asserts mock call counts instead of state properties, sleeps or reads wall time, pins buggy
  behavior, repeats identical inputs, copies production logic instead of using an independent
  oracle, or carries `#[ignore]` outside `contract` probes.
- **Zero-flake intolerance:** flaky tests are never quarantined, ignored, or retried — any
  nondeterminism blocks merge until fixed at its root seam.

### 13.3 Deterministic Simulation Testing (DST)

- `crates/test-support` provides a single-threaded seeded **Deterministic Simulator** pumping
  `InboundEvent`s and `Outbox` effects across concrete `L2b` engines under injected packet drops,
  duplications, reorderings, storage I/O faults, corrupt frames, clock jumps, and crash-restarts.
- `verify`/`ci` runs >= 256 seeds and `nightly` runs >= 10,000 seeds, asserting conservation
  laws, interlock safety, idempotency, flight-recorder replay bit-identity, and recovery closure
  after every step. Any failing seed prints `cargo xtask replay --seed <hex>` and becomes a
  permanent regression test.

### 13.4 Property testing and bounded model checking (`kani`)

- **Property tests (`proptest`):** `failure_persistence` disabled; boundary-biased generators
  (`0`, `1`, `MAX - 1`, `MAX`, expired TTLs, slew spikes); stateful command sequences checked
  against a simple reference model (>= 256 `ci` cases, >= 1,024 `nightly` cases).
- **Formal proofs (`kani`):** `L0 core` checked arithmetic, monetary/unit rounding, stride
  conversions, and safety-interlock predicates carry `#[kani::proof]` harnesses run in `nightly`
  to mathematically prove zero panic, overflow, or invariant violation across all bounded inputs.

### 13.5 Fuzzing, OS fault injection, fakes and mutation

- **Production-entrypoint fuzzing:** every decoder/parser has a `cargo-fuzz` target invoking the
  exact production parser with non-zero iteration budgets in `ci` and sustained runs in
  `nightly`.
- **Subprocess `kill -9` crash matrix:** tests spawn real binaries, issue `SIGKILL` across every
  persistence and actuation boundary, cold-restart, verify startup reconciliation (§8), and
  assert zero corruption and exactly-once external effects under `5xx`, `429`, timeouts,
  truncated frames, duplicate/out-of-order events, clock jumps, and `ENOSPC`.
- **Contract-verified fakes & external probes:** hand-written adapter fakes pass the same port
  contract suite as real adapters (mocking frameworks and test-only branches in production code
  are forbidden). `#[ignore = "contract-lane"]` probes run read-only on schedule and page on
  failure.
- **Ratcheting coverage & zero surviving mutants:** per-crate coverage floors rise monotonically
  without `--ignore-run-fail`. `cargo-mutants` runs on PR diffs (`ci`) and full crates
  (`nightly`); surviving mutants are killed by stronger tests (or marked `#[mutants::skip]` with
  an equivalence proof).

---

## 14. Lints, Formatting, `xtask` and Executable Architecture Gates

- **Enforcement hierarchy:** compile-time types and `#![no_std]` locks first, compiler/Clippy
  lints second, executable `arch-gate` tests third, code review last.
- **Pinned Stable toolchain & formatting:** `rust-toolchain.toml` pins an exact Stable Rust
  release (`nightly` is invoked explicitly by `xtask` solely for `miri`, `kani`, `fuzz`,
  `llvm-lines`, and `udeps`). `rustfmt.toml` enforces 4-space indentation, `max_width = 100`, and
  `edition = "2024"`.
- **Sole zero-dep gate runner:** `cargo xtask` (`quick`, `verify`, `ci`, `nightly`, `contract`,
  `release`, `replay`). Makefiles and shell scripts are forbidden. Clippy runs per binary with
  `-D warnings`.
- **Compiler-verified workspace lint baseline:**

```toml
# Cargo.toml
[workspace.lints.rust]
unsafe_code = "forbid"                    # Zero unsafe anywhere in workspace; no exceptions
missing_docs = "deny"                     # Every pub item documented directly in source (§16)
unused_must_use = "deny"
missing_debug_implementations = "deny"

[workspace.lints.rustdoc]
all = { level = "deny", priority = -1 }   # Broken [intra::doc::links] & invalid rustdoc fail build
private_intra_doc_links = "allow"         # Verified via cargo doc --document-private-items

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "deny", priority = -1 }
allow_attributes = "deny"                 # Forbids #[allow]; use #[expect(lint, reason = "...")]
cognitive_complexity = "deny"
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
```

- **Zero dead-code or deprecation overrides:** `#[expect(lint, reason = "...")]` is the sole
  permitted lint override. `#[allow]` (outside untouched generated-code modules),
  `#[expect(dead_code)]`, and `#[deprecated]` are forbidden everywhere.

### 14.1 Executable `arch-gate` specification

`xtask` / `arch-gate` completes in **< 100ms**, scanning `Cargo.toml` metadata, filesystem trees,
and Rust source to emit 3-part diagnostics (location, violated `§X.Y` rule, remediation):

1. **Closed-world tree, zero external docs, zero `mod.rs` & single integration binary:** enforces
   the closed root whitelist (including `.cargo/config.toml` and `README.md <= 50` lines),
   **forbids any `docs/` directory or `.md` file inside `crates/`, `bins/`, `xtask/`, `fuzz/`,
   `benches/`, or `fixtures/`**, enforces zero `mod.rs` anywhere in the repo, at most one
   `<crate>/tests/it.rs` binary per crate, zero `build.rs` in `crates/*`, zero external deps in
   `xtask` and `L0 core`, crate naming grammar, mandatory layer skeleton files (`error.rs`,
   `codec.rs`, `step.rs`, `interlock.rs`, `main.rs`/`cli.rs`/`output.rs`), orphan-library
   absence, and `fixtures/MANIFEST.sha256` integrity (§1, §2, §13.1, §16).
2. **Diamond DAG, `#![no_std]` `L0` & proc-macro isolation:** verifies `#![no_std]` on `L0 core`,
   DAG depth `<= 4`, zero proc-macro/async/I/O dependencies in `L0`/`L1`/`L2b`, zero edges
   between `*-adapter-*` and `*-engine-*` crates, and zero third-party types in `L0`/`L1`/`L2b`
   public signatures (§1.1, §1.4).
3. **Determinism, naming grammar & structural budgets:** bans `HashMap`/`HashSet` and wall-clock
   calls in `L0`/`L2b`; bans `prelude` modules, `pub use *`, `core::ops::{Add,Sub,Mul,Div}` on
   domain quantities, unbenchmarked `#[inline]`, and all 20 §2.4 weasel/OOP words; enforces all
   §3 executable-SLOC, column, depth, and 12-entry directory ceilings.
4. **Forbidden constructs:** bans `unsafe`, `#[deprecated]`, direct/mutual recursion,
   `unbounded_channel`, `Arc<Mutex<...>>`/`Arc<RwLock<...>>` in `core`/`engines`, control-flow
   `Ordering::Relaxed`, `sh -c`, silent `Result` discards (`let _ =` / `.ok()`),
   `println!`/`eprintln!` outside `bins/*/src/output.rs`, `std::env::var` outside `bins/*`,
   `.proptest-regressions`, and historical meta-comments.
5. **Live-needle self-tests:** every `arch-gate` detector is proven live by a unit test feeding a
   synthetic violation fixture.

### 14.2 Non-bypassable hermetic lanes

`--ignore-run-fail` and automatic retries are forbidden. `quick`, `verify`, and `ci` run **100%
offline**:

| Lane | Trigger | Mandatory Checks |
| :--- | :--- | :--- |
| `quick` | Save / inner loop (<= 3s) | `fmt --check`, affected `clippy -D warnings`, `arch-gate`, affected unit tests |
| `verify` | Pre-commit (<= 30s) | Full per-binary `clippy -D warnings`, `cargo doc --workspace --no-deps --document-private-items`, `cargo test --doc`, full `nextest`, `arch-gate` + self-tests, DST (>= 256 seeds), flight-recorder replay check, `assert_zero_alloc`, `fixtures/MANIFEST.sha256`, `cargo-deny`, `cargo-machete` |
| `ci` | Every PR / merge | `verify` + Miri (`L0`/`L2b`), `trybuild` capability/typestate proofs, `kill -9` crash matrix, CLI `--output json` & `--dry-run` contracts, golden wire/hash vectors, `cargo-public-api`, diff `cargo-mutants`, coverage floors, fuzz smoke |
| `nightly` | Scheduled nightly | Full `cargo-mutants`, `kani` proofs on `L0`, DST (>= 10,000 seeds), sustained `cargo-fuzz`, Loom adapter concurrency models, `cargo hack --feature-powerset`, `cargo llvm-lines`, instruction-count & latency benchmarks, `cargo-udeps`, `cargo-audit`, `cargo-geiger` |
| `contract` | Scheduled / operator | Read-only external system/hardware contract probes |
| `release` | Signed tag | Full `ci` + `nightly`, reproducible `--locked` build, restore drill verification, signed artifacts & SBOM |

---

## 15. Long-Term Extensibility and Evolution Architecture

A mission-critical codebase must remain effortless to extend in year 10 without eroding safety,
compile speed, or conceptual clarity:

### 15.1 Closed core algebra versus open adapter seams (the Expression Problem)

- **Closed exhaustive `enum`s inside `L0 core` and `L2b engines`:** domain states, lifecycle
  events, safety interlock modes, and `Outbox` effects are modeled as **closed sum types
  (`enum`s)** matched without `_ =>` wildcards. Adding a new domain state or effect *intentionally*
  triggers compiler errors at every invariant, accounting, audit, and serialization site so no
  safety check can ever be forgotten.
- **Open composition seams at `L1 ports` / `L2a adapters`:** external transports, storage
  backends, wire codecs, and hardware buses plug in as sibling `crates/<project>-adapter-<target>`
  crates wired exclusively in `bins/*`. Adding a new hardware bus, exchange venue, or database
  driver touches **zero lines** in `L0 core` or `L2b engines`.
- **Data-driven policy tables over code branching:** domain limits, fee schedules, calibration
  curves, and role permissions are expressed as validated immutable data tables evaluated by a
  small pure `L0` engine rather than sprawling per-product `if/else` trees.

### 15.2 Clean-cut code evolution (zero legacy shims)

- **Zero compatibility shims at any version:** `#[deprecated]`, type aliases to old names,
  adapter wrappers preserving superseded APIs, dead feature flags, and dual V1/V2 runtime code
  paths are **forbidden both pre-1.0 and post-1.0**.
- **Atomic workspace cutovers:** when a superior domain model, name, or boundary is found, update
  every call site and `//!` `# Design Decisions` note across the workspace in one atomic commit
  and delete the old shape completely. Track public crate API changes via `cargo-public-api`.

### 15.3 Durable journal and state evolution without runtime bloat

- **Version-tagged envelopes:** every durable snapshot, migration record, and flight-recorder
  segment begins with an explicit `schema_version: u32` header and SHA-256 integrity digest.
- **Offline state transformation (`bins/<project>-migrate`):** when persisted schemas or journal
  encodings evolve, `bins/<project>-migrate` transforms verified `N - 1` snapshots and replay
  logs into version `N` offline (verified by round-trip invariant and digest assertions in CI)
  before the new controller starts — keeping live `L0`/`L2b` runtime kernels 100% single-version
  and free of historical branching sludge.

---

## 16. In-Code Single Source of Truth (Zero External Docs)

External documentation directories (`docs/`, standalone ADRs, Markdown runbooks, wikis, and
per-crate `crates/*/README.md` files) are **forbidden** — `rustc` does not compile them, so they
inevitably drift and lie. Code and its comments are the sole specification, compile-checked on
every verification pass by `cargo doc --workspace --no-deps --document-private-items` and
`cargo test --doc`:

| Knowledge Artifact | Mandatory In-Source Home | Compiler / Gate Drift Lock |
| :--- | :--- | :--- |
| **Ubiquitous Glossary** | `crates/<project>-core/src/lib.rs` `//! # Glossary` | Intra-doc links (`[`WatchdogLease`]`) fail `rustdoc` on rename |
| **Layer Authority & Resource Budgets** | Crate-root `//!` headers (`core`, `ports`, `engine-*`, `bins/*`) | `missing_docs = "deny"` + co-located with crate manifest |
| **Conservation Laws, Writers & Transitions** | `//!` headers on `state.rs` / `<entity>.rs` / `interlock.rs` | Intra-doc links to real enum variants + `const { assert! }` |
| **Wire Framing, Endianness & Role Matrix** | `//!` header of `crates/<project>-adapter-*/src/codec.rs` | Co-located directly above `FRAME_BYTES_MAX` and codecs |
| **Active Design Decisions ("Why X, not Y")** | `//! # Design Decisions` on owning module; `# Why:` in `Cargo.toml` | Reviewed and updated in the exact same diff as the code |
| **Operator Recovery & Degraded Procedures** | `bins/*-ctl/src/cli.rs` `--help` / `after_help` + `Error` `Display` | Compiled into the production binary; tested via CLI contracts |

- **Module headers (`//!`) & item docs (`///`):** every module begins with responsibility,
  invariants, and *why* its boundary exists. Every `pub` item begins with a ~15-word summary line
  plus `# Errors`, `# Panics`, and `# Invariants` sections where applicable, intra-doc bracket
  links (`[`Type::method`]`) for every symbol mentioned, and `#[doc(inline)]` on deliberate
  facade exports.
- **Timeless inline `//` comments:** full sentences explaining *why*, physical/financial math, or
  memory-ordering proofs (`// ORDERING: Release pairs with Acquire in ...`) — never restating
  syntax, never commented-out code, and never historical refactoring notes or rule citations
  (`// Moved from utils`, `// Phase 2`, `// Per §4.1`).
- **Tracked `TODO(#123)` & unit constants:** bare `TODO`s and magic numbers are forbidden.

---

## 17. Dependencies and Supply Chain

Decision hierarchy: **`core`/`alloc`/`std` -> workspace crate -> vetted minimal crate -> small,
exhaustively tested domain code** (`L0 core` and `xtask` stop at the standard toolchain, §1).

- **Never hand-roll:** cryptography, TLS, untrusted format parsers, storage engines, compression,
  memory allocators, or low-level lock-free concurrency primitives.
- **Always hand-roll (with exhaustive tests):** domain types, state machines, generational
  arenas, safety interlocks, monetary/physical formulas, digest domain tags, and policies.
- **Zero-compromise admission bar:** every direct dependency in root `Cargo.toml`
  `[workspace.dependencies]` carries an inline `# Why: <purpose & rejected alternatives>` comment,
  active upstream maintenance (zero unmaintained-crate waivers), permissive OSI license,
  `default-features = false` with minimal features, zero advisories, pinned MSRV compatibility,
  **zero duplicate crate versions in `Cargo.lock` (`multiple-versions = "deny"` in `deny.toml`)**,
  and zero unjustified C/`-sys` build scripts.
- **Absolute zero workspace `unsafe`:** `#![forbid(unsafe_code)]` holds across every workspace
  crate without exception. Required OS/hardware FFI lives in an external, standalone wrapper
  repository audited via `cargo-geiger` and Miri/ASan, with the audit documented in `# Why:`
  above its `[workspace.dependencies]` entry before admission.
- **Locked reproducible builds & banned crates:** enforce `--locked` everywhere and pin CI
  actions by full commit SHA; run `cargo-deny`, `cargo-audit`, `cargo-machete`, `cargo-udeps`,
  and `cargo-geiger`. Ban `openssl`, `native-tls` (use `rustls`), `serde_yaml`, `lazy_static`
  (use `LazyLock`), unpinned git deps, and external path deps.

---

## 18. Runtime Performance and Mechanical Sympathy

- **In-code resource budgets:** document bandwidth and latency sketches across **network -> disk
  -> memory -> CPU** (weighted by frequency) in each crate's `src/lib.rs` `//! # Resource Budget`
  header before implementing hot paths.
- **Contiguous batching & register-friendly loops:** amortize syscalls, `fsync`s, and cache
  misses via bounded batch processing over contiguous slices and `FixedArena` arrays rather than
  pointer-chasing nodes. Extract hot compute loops into standalone pure functions over slices and
  primitives so register caching is transparent to LLVM and human auditors.
- **Deterministic performance gates:** enforce `assert_zero_alloc` on hot paths, deterministic
  instruction-count benchmarks in CI against committed baselines, and executable p50/p99/max
  latency budget assertions.

---

## 19. Observability, Secrets and Side-Channel Hardening

- **Structured `stderr` logs, pure `stdout` data:** emit structured JSON telemetry to `stderr`;
  reserve `stdout` exclusively for primary CLI/IPC data contracts. Log each operational failure
  **once** at the handling boundary at the severity of its system consequence.
- **Work-unit spans & single metrics registry:** wrap each command, actuation, or reconciliation
  pass in a `tracing` span with stable IDs (`command_id`, `entity_id`, `generation`, `state`).
  Maintain one typed metrics registry per process driven by injected monotonic clock latencies
  and zero-allocation hot-path counters.
- **4-tier field classification:** classify every log field, span attribute, and metric label as
  `secret | sensitive | internal | public`.
- **Zeroizing secrets & canary-tested redaction:** hold keys, tokens, nonces, and credentials in
  `Zeroize`-on-drop types without `Debug`, `Display`, or `Clone`; **never read secrets from
  environment variables or CLI arguments** (load from `0600` files, OS keyrings, or HSMs).
  Enforce redaction across JSON outputs, error chains, `tracing` visitors, and the panic hook —
  each proven by secret-canary injection tests.
- **Constant-time crypto & OS boundary hardening:** verify MACs, digests, signatures, and auth
  tokens strictly in constant time (`ConstantTimeEq`, never `==`). Canonicalize and jail all file
  paths within an approved root directory, and spawn external processes strictly with explicit
  argument arrays (`Command::new(bin).args([...])`), forbidding shell interpolation (`sh -c`).
- **Durable state is sole authority:** recovery and control decisions never reconstruct truth
  from logs.

---

## 20. Developer Experience (DX) and Operator CLI Experience

### 20.1 Zero-friction developer experience

- **Zero-setup instant clone-to-green:** a fresh `git clone` followed by `cargo xtask quick`
  succeeds completely offline with **zero** environment variables, **zero** container daemons,
  and **zero** manual bootstrap steps in **<= 3 seconds** incremental (`cargo xtask verify` in
  **<= 30 seconds**).
- **3-part compiler-grade diagnostics:** every `arch-gate`, configuration, and CLI failure
  outputs: (1) exact file:line or key + offending value, (2) the violated invariant or
  `CONSTITUTION.md §X.Y` rule, and (3) the exact command or refactor step to fix it.
- **1-command deterministic reproducers:** every DST failure, property-test counterexample, fuzz
  crash, or flight-recorder halt prints a single copy-pasteable command (`cargo xtask replay
  --seed <hex>` or `--journal <path>`) reproducing the exact failure deterministically in < 1s.

### 20.2 Operator-grade CLI contract (`bins/<project>-ctl` & binary CLIs)

- **Strict `<bin> <noun> <verb> [flags]` grammar:** every CLI uses a consistent resource-first
  hierarchy (`ctl actuator arm`, `ctl actuator status`, `ctl ledger verify`, `ctl journal
  replay`) — never mixing verb-first and noun-first subcommands.
- **Universal `--output text|json` & stream purity:** every subcommand supports `--output
  text|json`. `stdout` emits *only* the primary result or versioned JSON envelope
  (`{ "schema_version": 1, "ok": true, "data": ... }` / `{ "schema_version": 1, "ok": false,
  "error": { "code", "kind", "message", "remediation" } }`) so `<bin> ... --output json | jq`
  never breaks. Human `text` mode aligns fixed-width columns with explicit unit headers
  (`LATENCY_US`, `AMOUNT_USD`, `PRESSURE_KPA`), honors `NO_COLOR`, and disables ANSI/spinners
  automatically when `stdout` is not a TTY.
- **Unit-qualified long-form flags & compiled operator recovery:** every numeric/time/size flag
  carries its unit in the flag name (`--timeout-ms`, `--limit-bytes`, `--max-batch-count` — never
  unitless `--timeout 500`). Scripts, CLI `--help` examples, and tests use long-form flags
  exclusively. Degraded-mode, emergency-halt, and restore procedures ship compiled directly inside
  `<project>-ctl` `--help` / `after_help` text and 3-part `Error` `Display` remediations.
- **Mandatory `--dry-run` & target-bound confirmations:** every state-mutating or hardware-
  actuating command implements `--dry-run`, rendering the exact state diff and blast radius
  without side effects. High-consequence commands require typing the exact target ID
  interactively or passing a single-use cryptographic `--confirm-token` (§5) in automation;
  **`--force` flags that bypass safety interlocks are forbidden**.
- **Total exit-code contract & < 50ms introspection:** exit codes map exhaustively (`0` success,
  `2` invalid input/config, `3` auth/policy denial, `4` transport/hardware connectivity, `5`
  interlock/domain halt, `1` internal fault). `--help`, `--version` (printing SemVer, Git commit
  SHA, target triple, and `rustc` version), and shell completions execute in **< 50ms** with zero
  disk, config, or network I/O.

---

## 21. Governance

- **In-code design decisions & Git ledger (zero external ADRs):** active architectural, protocol,
  storage, authority, and dependency rationales — including rejected alternatives and safety/
  performance trade-offs — live directly in the owning module's `//! # Design Decisions` header
  (or `# Why:` in root `Cargo.toml`), updating in the same diff as the code. Historical evolution
  lives in self-contained Git commit bodies (`git log` / `git blame`). Constitutional amendments
  are owner-approved commits to `CONSTITUTION.md`.
- **Change classes:**

| Class | Scope | Mandatory Gate |
| :--- | :--- | :--- |
| Comment / Doc | `//!` or `///` clarity, intra-doc links, glossary | `cargo doc --document-private-items`, `cargo test --doc` + review |
| Code | Feature, clean-cut refactor, bug fix | Full `cargo xtask ci`; class-immunity closure for bugs |
| Configuration | Limits, endpoints, hardware calibration | Typed schema check, `--dry-run` diff, audit record, controlled restart |
| Architecture | Layer, crate split/merge, store, authority, dep | `//! # Design Decisions` / `# Why:` update + `arch-gate` update + owner sign-off |
| Emergency | Active incident containment | Fail-safe halt/mitigation first; full tests + class immunity within 24h or revert |

No change is both emergency and permanent.

- **Commit discipline:** Conventional Commits (`type(scope): imperative summary`) with
  self-contained commit bodies recording context, decision, and rejected alternatives for
  `git blame`; one logical change per commit; **never mix structural refactoring with behavior
  changes**; linear history.
- **Definition of done:** workspace compiles warning-free; `cargo xtask ci` exits `0`; zero
  `#[allow]` or `#[deprecated]` attributes; new behavior fails its test when removed; in-code
  `//!` specs, `L0` `//! # Glossary`, and `///` docs match code in the same commit.
- **Post-incident class immunity:** closing any bug or incident requires (1) a deterministic
  red-before-green regression test, (2) a full workspace sweep eliminating sibling instances, and
  (3) escalating prevention up the §14 enforcement hierarchy — encoding the invariant into a
  compile-time type/typestate, a lint, or a new self-tested `arch-gate` rule whenever
  structurally expressible — so that entire defect class can never compile again.
- **Operational cadence:** monthly reviewed dependency batch, monthly pinned-toolchain bump
  through `nightly`, quarterly architecture, `cargo-llvm-lines`, & `cargo-geiger` review,
  periodic snapshot-restore and emergency-halt drill.

---

## 22. Review Checklist

Every pull request review and codebase compliance audit evaluates all 25 questions. Any **"no"**
blocks merge or compliance sign-off:

1. **Gate evidence & zero waivers:** did `cargo xtask ci` exit `0` offline with zero warnings,
   zero `#[allow]`/`#[deprecated]` attributes, and zero debt or allowlist files?
2. **In-code specification-first:** do `core/src/lib.rs` (`//! # Glossary`), crate `//! # Resource
   Budget` headers, module `//! # Invariants` & `//! # Design Decisions`, and state transition
   matrices compile cleanly under `cargo doc --no-deps --document-private-items` and
   `cargo test --doc`?
3. **Closed-world anatomy, zero external docs & zero `mod.rs`:** do root files/directories match
   §1.2 (`README.md <= 50` lines, **zero `docs/` folder, zero `.md` files in subcrates**), with
   mandatory layer skeletons, **zero `mod.rs` files anywhere**, and zero `build.rs` in `crates/*`?
4. **`#![no_std]` zero-dep `L0` & zero-dep `xtask`:** does `L0 core` enforce `#![no_std]` with an
   empty `[dependencies]` table, and does `xtask` have zero external dependencies?
5. **Concrete value-boundary Sans-IO & sibling DAG:** are `L2b` engines concrete non-generic
   structs driven via `step(now, event, &mut outbox)` with zero proc-macros, zero async, zero
   I/O, zero wall clock, zero leaked third-party types, zero unordered `HashMap`/`HashSet`, and
   zero dependency edges to or from `L2a adapters` (with DAG depth `<= 4`)?
6. **Compile-speed & de-monomorphization:** are dev/test profiles tuned (`line-tables-only`,
   `opt-level = 2` on `"*"` deps), is `.cargo/config.toml` static (zero shell `RUSTFLAGS` drift),
   is each crate capped at **one** `tests/it.rs` integration binary, are generic functions > 15
   lines de-monomorphized, and is `#[inline]` absent without benchmark proof?
7. **Single path:** is every `pub` item reachable through one canonical path (no preludes, glob
   re-exports, or compatibility aliases)?
8. **Formal naming grammar & ceilings:** are all 20 §2.4 weasel/OOP words and ad-hoc
   abbreviations absent, do singular/plural rules, lexical symmetry, and big-endian unit suffixes
   hold, and does every unit meet §3 ceilings (`fn <= 80`, `main.rs <= 50`, `root <= 100`,
   `file <= 500`, `crate <= 12,000`, `dir <= 12`)?
9. **Bounded execution:** is recursion completely absent, and does every loop, queue, channel,
   cache, batch, and decoded collection enforce an explicit upper bound?
10. **Assertions & zero silent discards:** do operational failures return exhaustive typed
    `Result`s (zero `let _ =` / `.ok()` discards, zero `unwrap`/`expect` in production), while
    internal invariants use release-active pair `assert!` and `const { assert!(...) }`?
11. **Compile-time authority & graded interlocks:** are dangerous actions guarded by typestates,
    active monotonic watchdogs, and value-consumed capability permits (`trybuild`-proven), with
    blast-radius isolation (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`)?
12. **Checked domain math, SI units & feed plausibility:** are `f32`/`f64`, `usize`, and
    `core::ops::{Add,Sub,Mul,Div}` excluded from domain quantities/models; are iterator
    combinators preferred over cursor index math; are money, SI units, `Index`, `Count`, and
    `SizeBytes` strongly typed; and do feeds enforce freshness and slew-rate plausibility?
13. **State-machine rigor & bit-exact replay:** does every lifecycle state have one writer, a
    tested transition matrix (positive + negative edges), sealed terminals (`supersedes_id`),
    first-class `Ambiguous` recovery, persist-before-effect ordering, cold-start reconciliation,
    and bit-exact offline replayability in `<project>-replay`?
14. **Storage & tamper integrity:** are transactions short and non-suspending, append-only tables
    trigger/checksum-protected, durability settings test-verified, and explicit-endianness frames
    and domain-separated hash chains verified at startup?
15. **Generational arenas & two-plane memory:** are hot `core`/`engine` paths zero-allocation
    (`assert_zero_alloc`) over pre-allocated contiguous `FixedArena`/`SlotId` structures, free of
    `Arc<Mutex<T>>` state soup, and paced by bounded batch drains with priority halt lanes?
16. **Edge async & ARM64 atomic safety:** are async workers guarded against blocking in release
    mode, free of locks across `.await`, bounded by timeouts, cancel-safe in `select!`, free of
    control-flow `Ordering::Relaxed`, and wired into phased fail-safe shutdown?
17. **Zero `unsafe` & pristine supply chain:** is `#![forbid(unsafe_code)]` active workspace-wide,
    `--locked` enforced, `multiple-versions = "deny"` clean, and banned/unmaintained crates
    absent?
18. **Extensibility & clean-cut evolution:** are core safety states/effects closed exhaustive
    `enum`s while adapters plug in at open edge seams, with zero deprecated shims or multi-
    version runtime branches (and state upgrades isolated to `bins/<project>-migrate`)?
19. **Zero-flake verification, DST & `kani`:** does every test fail when guarded behavior is
    removed, run deterministically without `sleep`, cover positive and negative space, and pass
    DST, `kani` core proofs, `cargo-mutants`, and `kill -9` crash recovery?
20. **Class-immunity bug closure:** for bug fixes, was the test proven red first, was the
    workspace swept for siblings, and was prevention escalated into a type, lint, or self-tested
    `arch-gate` rule?
21. **Side-channel, OS & secret hygiene:** are secrets zeroizing and absent from env vars/CLI
    args, MACs/tokens checked via `ConstantTimeEq`, paths jailed, `sh -c` absent, HashDoS
    prevented on ingress maps, and redaction canary-tested across all outputs and panics?
22. **Sub-second DX & 3-part diagnostics:** do `quick` (<= 3s) and `verify` (<= 30s) succeed
    offline from a clean clone, do failures print 3-part diagnostics, and do DST/fuzz failures
    emit a 1-command deterministic reproducer?
23. **Operator CLI contract & compiled recovery:** do CLIs follow `<bin> <noun> <verb>`, support
    `--output text|json` on pure `stdout`, use unit-suffixed long flags, embed recovery steps in
    `--help` and error remediations, provide `--dry-run` on mutations, forbid interlock-bypassing
    `--force`, and answer `--help`/`--version` in < 50ms with zero I/O?
24. **Compiler-checked in-code truth:** do `//!` and `///` docs explain *why* with valid
    `[`intra::doc`]` links and zero refactoring meta-comments, and does every identifier match
    `core/src/lib.rs` `//! # Glossary`?
25. **Predictable placement:** would an engineer new to the repository predict the exact crate,
    folder, and filename of every item without searching?
