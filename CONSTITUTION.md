# Critical-Systems Rust Codebase Constitution

> **Status:** NORMATIVE · **Version:** 2.0 · **Owner:** repository owner
>
> The supreme architecture, safety, and code-quality law for mission-critical Rust codebases.
> Priority order is strict: **Safety > Correctness > Determinism > Performance > Ergonomics**.
> Every rule is mandatory: there are no `SHOULD` or `MAY` clauses, zero technical-debt waivers,
> and nothing optional. Every rule is written to be enforced by the type system, compiler lints,
> or an executable gate so the wrong design fails to build rather than surviving to review.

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
- **Zero silent exemptions:** a rule is never skipped because its rationale seems inconvenient.
  Any deviation is a defect fixed in code, or the constitution is amended first via an approved
  ADR (§19).
- **Zero-ratchet steady state:** a compliant codebase has **zero** ratchet allowlist entries and
  no `ratchet.toml` file.

### 0.3 Operational protocols

This document governs four operational modes across human engineers, reviewers, and automated
engineering systems:

1. **Planning & design-before-code:** no production `.rs` code is written for a new system or
   subsystem until five design specifications exist: (a) conservation and safety invariants,
   (b) trust and fault-containment boundaries, (c) state-machine single-writer and transition
   tables (§8), (d) network/disk/memory/CPU resource sketches (§16), and (e) exact crate
   placement in the diamond DAG (§1.1).
2. **Architectural & implementation decisions:** every design trade-off resolves strictly by
   `Safety > Correctness > Determinism > Performance > Ergonomics`, enforced in order by
   `Compile-Time Types > Compiler/Clippy Lints > Executable Arch-Gate > Code Review`.
3. **Adversarial review & audit:** rubber-stamp approvals are forbidden. Reviews actively attempt
   to falsify invariants, cite `[§X.Y] path:line`, state the concrete financial, physical, or
   security failure mode, verify that tests fail when guarded logic is removed, and block merge
   on any `"no"` in §20.
4. **Full-codebase transformation & strangler ratchet:** converging an existing legacy codebase
   never flips workspace-wide compile errors that blind test execution. Execute in strict order:
   - *Lock behavior first:* capture observable behavior with characterization and golden tests.
   - *Gate and baseline:* install `xtask` and `arch-gate` (§13.1) with a machine-checked
     `ratchet.toml` enforcing `new_violations == 0` and strictly decreasing violation counts.
   - *Bottom-up strangler migration:* refactor and graduate crates in topological order
     (`L0 core` -> `L1 ports` -> `L2a adapters` and `L2b engines` -> `L3 bins/*`) in small,
     atomic, compiling, test-green commits.
   - *Ratchet extinction:* burn `ratchet.toml` to zero, delete `ratchet.toml`, and verify
     `cargo xtask ci` exits `0` with zero warnings. Compliance is illegal while `ratchet.toml`
     exists.

---

## 1. Workspace and Crate Architecture

### 1.1 Diamond dependency graph (Sans-IO hexagonal layers)

The workspace is a strict directed acyclic graph with isolated sibling middle layers:

```text
                  ┌───────────────────────────────────┐
                  │ L3  bins/*                        │  composition roots: CLI/config, telemetry,
                  │     (deployment binaries)         │  memory arenas, event-loop I/O bridge
                  └─────────────────┬─────────────────┘
                         depends    │    depends
                    ┌───────────────┴───────────────┐
                    ▼                               ▼
  ┌───────────────────────────────────┐   ┌───────────────────────────────────┐
  │ L2a crates/*-adapter-*            │   │ L2b crates/*-engine-*             │
  │     external & hardware I/O:      │   │     synchronous Sans-IO kernels:  │
  │     wire codecs, DBs, buses, TLS  │   │     orchestration, interlocks     │
  └─────────────────┬─────────────────┘   └─────────────────┬─────────────────┘
                    │     STRICT SIBLINGS: neither may      │
                    │     depend on the other               │
                    └───────────────┬───────────────┬───────┘
                                    ▼               ▼
                  ┌───────────────────────────────────┐
                  │ L1  crates/*-ports                │  pure synchronous boundary traits: store,
                  └─────────────────┬─────────────────┘  transport, hardware bus, clock, crypto
                                    ▼
                  ┌───────────────────────────────────┐
                  │ L0  crates/*-core                 │  pure domain algebra: types, units, math,
                  └───────────────────────────────────┘  invariants, pure state transitions
```

A strict DAG makes an illegal dependency a **Cargo build failure, not a review comment**:

- **`L0 core` is pure:** it depends on no workspace crate and contains zero I/O, filesystem
  access, networking, async runtime, threads, environment reads, CLI parsing, or wall-clock
  reads. It owns domain types, dimensional and monetary math, invariants, and pure state
  transitions `(State, Event, MonotonicTime) -> Result<(State, BoundedEffects), Error>`.
- **`L1 ports` defines synchronous boundaries:** it depends only on `L0 core`, contains zero
  `async fn` or `Future` types, and **never leaks third-party dependency types** (`sqlx`,
  `rusqlite`, `reqwest`, `tokio`, `prost`) in any public signature.
- **`L2a adapters` and `L2b engines` are strictly isolated siblings:** both depend only on
  `L0 core` and `L1 ports`, and **never depend on each other**.
- **`L2a adapters` translate and transport only:** they implement `L1 ports` or edge I/O workers
  for databases, networks, and hardware buses. They contain zero domain policy, safety-interlock
  decisions, risk rules, or state-machine orchestration.
- **`L2b engines` are 100% synchronous Sans-IO deterministic kernels:** they contain zero
  `async`/`.await`, zero Tokio dependencies, and zero direct syscalls. They drive `L0` state
  machines, durability ordering, safety interlocks, watchdogs, and reconciliation strictly via
  command/event values and `L1 ports`.
- **`L3 binaries` (`bins/*`) are composition roots only:** they wire concrete `adapters` to
  `engines`, run the outer runtime/channel bridge, and own process lifecycle (CLI parsing,
  signals, structured logging, phased shutdown). Zero domain logic lives in `bins/*`. Every
  library crate has at least one workspace dependent (orphan libraries fail `arch-gate`), and no
  library ever depends on a binary.
- **Single authority per concern:** exactly one component owns command admission, interlock/halt
  state, the leader or hardware lease, status projection, policy approval, and audit append. No
  two components both throttle, both write, or both decide the same invariant.
- **Dual enforcement:** dependency direction and sibling isolation are enforced both by Cargo's
  crate graph and by `arch-gate` (§13.1).

### 1.2 Canonical workspace layout and Cargo inheritance

```text
<repo-root>/
├── Cargo.toml                 # virtual workspace: edition, rust-version, [workspace.dependencies], [workspace.lints]
├── Cargo.lock                 # committed and enforced via --locked
├── rust-toolchain.toml        # pinned channel and components (rustfmt, clippy)
├── rustfmt.toml               # max_width = 100, edition = "2024"
├── clippy.toml                # function line, argument, complexity, and test-expect thresholds
├── deny.toml                  # cargo-deny license, advisory, ban, and source policy
├── CONSTITUTION.md            # sole normative architectural and code-quality law
├── AGENTS.md                  # 3-line auto-binding pointer to CONSTITUTION.md (CLAUDE.md -> AGENTS.md)
├── bins/                      # L3 deployment composition roots (one crate per role)
│   ├── <project>-controller/  # live daemon / hardware or ledger controller
│   ├── <project>-cli/         # operator CLI (never links daemon runtime/network stack)
│   └── <project>-replay/      # deterministic offline replay / simulator binary
├── crates/                    # flat directory of cohesive library crates
│   ├── <project>-core/        # L0 pure domain model, units, math, state transitions
│   ├── <project>-ports/       # L1 synchronous port traits and capability boundaries
│   ├── <project>-engine-*/    # L2b synchronous Sans-IO orchestration & interlock kernels
│   ├── <project>-adapter-*/   # L2a DB, wire, IPC, and hardware-bus adapters
│   └── test-support/          # dev-only fakes, port contract suites, deterministic simulator
├── xtask/                     # sole build, lint, test, and arch-gate runner
├── fuzz/                      # cargo-fuzz targets and seed corpora for every parser/codec
└── docs/
    └── adr/                   # numbered Architecture Decision Records + index.md
```

- **Flat crate layout:** all library crates live directly under `crates/` and all binaries under
  `bins/`. Nested sub-workspaces are forbidden.
- **Single workspace manifest authority:** root `Cargo.toml` defines `edition = "2024"`,
  `rust-version` (pinned MSRV), `version`, `license`, `[workspace.dependencies]`, and
  `[workspace.lints]`. Every member crate inherits via `.workspace = true`.
- **Split by reason to change:** crate boundaries reflect independent lifecycles, failure blast
  radii, or external dependency isolation — never arbitrary line counts. Catch-all crates
  (`utils`, `common`, `helpers`, `shared`, `types`) are forbidden.
- **Single repository & automatic discovery:** one lockfile, one toolchain pin, atomic
  cross-crate refactors. `CONSTITUTION.md` is the sole normative law (rules are never duplicated
  into secondary docs); root `AGENTS.md` (with `CLAUDE.md` symlinked to `AGENTS.md`) contains
  only a 3-line directive binding automated tools and reviews to `CONSTITUTION.md` by default.

### 1.3 Binaries and feature isolation

- **One binary per deployment role:** mega-binaries whose subcommands pull disjoint dependency
  stacks are forbidden. An operator CLI never links a daemon's live actuation or network stack;
  a live controller never compiles simulation harnesses.
- **Disjoint role features:** environment capabilities (`live-io`, `sim`) are mutually exclusive
  across binaries and built/linted in **separate Cargo invocations**, preventing Cargo feature
  unification from silently compiling simulation code into a live binary.
- **Minimal explicit features:** declare `default-features = false` on dependencies wherever
  supported and enable only required features.
- **Strictly additive features:** Cargo features never alter the runtime semantics of existing
  items. `#[cfg(feature = ...)]` is confined to `bins/*` and adapter selection; it is forbidden
  inside `core` and `engines`.
- **Powerset verification:** `cargo hack --feature-powerset` runs nightly across all libraries.
  `workspace-hack` crates are forbidden (any build-time remedy must be justified by measured
  `cargo build --timings` data and an ADR).

---

## 2. Modules, Files and Folders

### 2.1 The one module convention

- **Rust 2018+ file hierarchy:** a module is `src/x.rs`; if `x` has child modules, they live in
  `src/x/<child>.rs` alongside `src/x.rs`.
- **`mod.rs` is banned in production source:** `src/**/mod.rs` is forbidden, with **one**
  exception: a multi-file unit-test subtree rooted at `src/**/tests/mod.rs` (plus
  `<crate>/tests/<helper>/mod.rs` in integration tests, where Cargo otherwise compiles top-level
  `tests/*.rs` files as separate test binaries).
- **No ambiguous roots:** `x.rs` and `x/mod.rs` never both exist. A standalone `src/tests.rs` is
  forbidden (§12.1).

### 2.2 Thin module roots and bounded depth

- **Thin roots:** `lib.rs`, `main.rs`, and any parent `x.rs` that owns an `x/` directory contain
  only `//!` docs, `mod` declarations, and deliberate facade `pub use` exports — **at most 100
  lines**. Implementation logic lives in leaf modules.
- **Domain naming:** modules are named for domain concepts (`interlock`, `ledger`,
  `reconciliation`, `watchdog`), never for code shape (`helpers`, `utils`, `common`, `misc`,
  `types`, `models`).
- **Maximum depth:** directory nesting below `<crate>/src/` is at most **3 levels**. Needing a
  fourth level signals a missing crate split or muddled domain naming.
- **Regroup on growth:** a module exceeding its budget becomes a thin `x.rs` root with cohesive
  `x/<child>.rs` leaves and an optional `x/tests/` tree.

### 2.3 Directory ceilings

- **12-entry cap:** every directory under `src/`, `tests/`, and `docs/` holds at most **12
  entries** (the flat workspace `crates/` root is exempt).
- **Unambiguous names:** repeated directory names are valid only when the parent path qualifies
  them unambiguously (`adapter-can/src/frame` vs `adapter-tcp/src/frame`).

### 2.4 File naming and internal top-down order

- **File names:** `snake_case.rs` — singular noun for a primary type (`permit.rs`, `command.rs`),
  plural for a directory of siblings (`policies/`), verb for a focused operation (`reconcile.rs`).
- **One primary type per file:** a file named for a type owns that type and its `impl` blocks.
  Sibling domain types get sibling files. Test files mirror their subject (`tests/rollback.rs`).
- **Big-endian identifier suffixes:** append units and qualifiers at the end of variable, field,
  and constant names in descending order of significance (`timeout_ms_max`, `timeout_ms_min`,
  `pressure_kpa_limit`, `batch_count_max`, `payload_bytes_len`). Related identifiers align
  visually and unit mismatches stand out immediately.
- **Top-down reading order inside every `.rs` file:**
  1. `//!` module purpose and invariants
  2. `use` imports (grouped per §2.6)
  3. Compile-time constants and `const { assert!(...) }` checks
  4. Public types (struct fields first, associated constructors/methods next)
  5. Inherent `impl` blocks, then trait `impl` blocks
  6. Private helper types and pure leaf functions
  7. `#[cfg(test)] mod tests`

### 2.5 Where code belongs

| Artifact | Mandatory Home |
| :--- | :--- |
| Pure types, units, exact math, invariants, pure state transitions | `crates/<project>-core` (`L0`) |
| Synchronous port traits (store, bus, clock, entropy, crypto) | `crates/<project>-ports` (`L1`) |
| Wire codecs, DB drivers, OS locks, network/hardware-bus clients | `crates/<project>-adapter-*` (`L2a`) |
| Deterministic runtime loops, durability sequencing, interlocks | `crates/<project>-engine-*` (`L2b`) |
| CLI, config loading, telemetry init, adapter-to-engine wiring | `bins/<project>-*` (`L3`) |
| Hand-written fakes, port contract suites, deterministic simulator | `crates/test-support` (dev-only) |
| Formatting, lint, test, coverage, and `arch-gate` runner | `xtask` (dev-only) |

Cross-cutting helpers have **one** owner module. Duplication is permitted only across two
symmetric sites marked `// Keep in sync with <path>`; the third use requires extraction.

### 2.6 Imports and single public path

- **Import order:** `core`/`alloc`/`std`, external crates, workspace crates, `crate::`,
  `super::`, `self::`, separated by blank lines.
- **No glob imports:** wildcard `use foo::*` is forbidden in production code (`use super::*` is
  allowed strictly inside `#[cfg(test)]`; note that splitting code into a child submodule
  requires explicit imports in both child and test module).
- **Single canonical path per public item:** every `pub` item in a crate is reachable through
  **exactly one** public path. `prelude` modules, `pub use foo::*` glob re-exports, re-exporting
  third-party items as your own API, and "temporary" backward-compatibility re-export shims are
  forbidden. Deliberate facade re-exports from private/`pub(crate)` submodules carry
  `#[doc(inline)]`.
- **Acyclic modules:** cyclic dependencies between sibling modules (`a <-> b`) are forbidden;
  extract the shared concept into `L0` or a lower sibling module.

### 2.7 Visibility boundaries

- **Minimal surface:** private by default; escalate through `pub(super)` and `pub(crate)` before
  `pub`. Every `pub` item is a documented, semver-tracked contract.
- **Encapsulated invariants:** domain structs keep all fields private, expose validated
  constructors (`new` / `try_new`), and provide getters without a `get_` prefix. Public fields
  are allowed only on pure passive data carriers inside adapter codecs.

### 2.8 Repository hygiene

- **Clean tree:** zero build artifacts, databases, logs, `.proptest-regressions`, crash dumps,
  or secrets in version control.
- **Generated source:** generated at build time, never committed, unless an ADR authorizes it
  with a CI `--check` regeneration test in its own isolated module.
- **Typed configuration & hashed assets:** committed fixtures/assets carry a SHA-256 manifest.
  Configuration is parsed once at startup into validated typed structs; raw string key lookups
  and `std::env::var` calls outside `bins/*` are forbidden.
- **Separate bulk diffs:** regenerated snapshots or reference docs commit separately from logic
  changes. Vendored third-party code requires an ADR.

---

## 3. Size Budgets and Structural Limits

| Unit | Hard Ceiling | Target |
| :--- | :---: | :---: |
| Production lines per function | **80** | 50 |
| Production lines per file | **500** | 350 |
| Thin module root (`lib.rs`, `main.rs`, parent `x.rs`) | **100** | 60 |
| Inline `#[cfg(test)]` block inside a production file | **150** | 100 |
| Dedicated test file (`tests/*.rs`) | **800** | 600 |
| Entries per directory (excluding flat `crates/` root) | **12** | <= 9 |
| Directory depth below `<crate>/src/` | **3** | <= 2 |
| Parameters per function | **5** | <= 3 |
| Control-flow indentation depth | **3** | <= 2 |

- **Gate constants, never moving pins:** every ceiling above is a constant enforced by
  `arch-gate` (§13.1). Raising a constant to fit an oversized file or function is forbidden;
  split the responsibility instead.
- **Physical screen rule:** an 80-line, 100-column function fits on one screen without scrolling,
  so a reviewer or auditor holds every precondition, branch, and postcondition in view at once.

---

## 4. Control Flow, Assertions, Types and Functions

### 4.1 NASA Power-of-10 control flow and bounded execution

- **Zero recursion:** direct and mutual recursion are forbidden in production code. Express
  tree/graph traversals iteratively with an explicit fixed-capacity stack so stack usage is
  statically bounded.
- **Put a limit on everything:** every loop, retry budget, queue, channel, cache, batch drain,
  and deserialized collection has an explicit constant or startup-validated upper bound. Long-
  lived event loops assert progress/watchdog invariants on every tick.
- **Push `if`s up and `for`s down:** centralize branching decisions (`match` / `if`) in parent
  orchestrator functions; keep leaf functions pure, flat, and operating over pre-validated
  values or batches.
- **Positive invariants and explicit branches:** state conditions positively (`index < count`,
  never `!(index >= count)`). Break compound boolean expressions into explicit `match` tables or
  `if / else` branches so both positive (valid) and negative (invalid) spaces are visible.
- **Deterministic collections & HashDoS boundary:** unordered `std::collections::HashMap` and
  `HashSet` (`RandomState`) are **forbidden in `L0 core` and `L2b engines`** wherever iteration
  order can affect emitted effects, reconciliation sequence, wire output, or state digests — use
  `BTreeMap`, `BTreeSet`, sorted slices, or deterministic arena indices. At untrusted external
  ingress (`L2a adapters`), use `BTreeMap` or DoS-resistant keyed SipHash (never unseeded
  non-cryptographic fast hashers exposed to attacker-controlled keys).

### 4.2 Assertions versus operational errors

- **Strict fault dichotomy:**
  - *Operational errors* (network timeout, disk full, corrupt external frame, hardware NACK,
    rate limit, policy denial) are expected environmental events: return a typed `Result<T, E>`
    and handle every variant exhaustively. Never panic on external input.
  - *Programmer bugs / invariant corruption* (impossible internal state, violated precondition,
    broken arithmetic invariant after validation) must **never** be guessed past or converted into
    limping execution: assert with `assert!` (**active in release builds**, never `debug_assert!`
    alone for safety invariants) so corrupt processes abort immediately into supervisor/fail-safe
    halt rather than corrupting capital or hardware.
- **Pair assertions:** assert every critical data invariant at **two independent code paths** —
  immediately before writing to storage or the wire, and immediately after reading back; in both
  producer and consumer.
- **Atomic & compile-time assertions:** split compound checks (`assert!(a); assert!(b);` rather
  than `assert!(a && b)`). Enforce constant, buffer-size, and protocol-limit relationships at
  compile time via `const { assert!(...) }`.

### 4.3 Strong types and typestates

- **Parse, don't validate:** if a domain value exists, it is valid. Enforce invariants in
  constructors (`new` only when all inputs are valid by type; `try_new` returning a typed error
  otherwise).
- **Zero primitive obsession:** wrap every identifier, account, sequence number, physical SI
  quantity, monetary value, and credential handle in a dedicated newtype. Domain types never use
  raw `String` for identifiers.
- **Typestate lifecycles:** encode resource and hardware states in the type system
  (`Actuator<Disarmed> -> Actuator<Armed>`, `Session<Unverified> -> Session<Verified>`) so
  out-of-order calls fail at compile time rather than returning `Err(InvalidState)` at runtime.
- **Algebraic data modeling:** replace boolean parameters (`fn actuate(cmd, true)` is forbidden)
  and string tags with enums; replace co-dependent `Option` fields with sum types; mark public
  cross-crate enums and config structs `#[non_exhaustive]`.
- **Explicit call-site options:** pass explicit typed config/option structs rather than relying
  on hidden library defaults whose upstream change could silently shift behavior.
- **Canonical derive & conversion conventions:**
  - Derive order: `Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default`.
  - Public types implement `Debug` (redacted if sensitive, §18); human-facing types implement
    `Display`.
  - `as_` = cheap borrowed view, `to_` = allocating/computed transform, `into_` = consuming
    conversion. Fallible conversions implement `TryFrom`, never a panicking `From`.
- **Total external status mapping:** external wire/hardware status codes map explicitly one-by-
  one without catch-all wildcards collapsing unknown values into known domain states. Unmapped
  codes classify as `Unknown`/`Ambiguous`, with one unit test per documented external status.

### 4.4 Functions, traits and macros

- **Function discipline:** single responsibility, guard clauses first, <= 3 nesting levels, <= 5
  parameters (use a typed command struct or validated `.build() -> Result<T, E>` builder beyond
  5), zero `&mut` out-parameters, `&self` unless mutation is essential (documenting `&mut self`
  state changes), and `#[must_use]` on pure functions, builders, capability tokens, and guards.
- **Trait discipline:** small single-purpose contracts; seal public traits (`private::Sealed`)
  whenever external implementations could break domain invariants; forbid default methods that
  silently no-op; pair every `L1 port` trait with a deterministic fake and shared contract test
  suite in `crates/test-support`.
- **Async trait rule:** `L1 ports` and `L2b engines` are strictly synchronous (§1.1). Inside
  `L2a adapters`, prefer concrete types over generics and static generics (`fn f(&self, ...) ->
  impl Future<Output = T> + Send`) over `dyn`; add `+ 'static` only when the returned future
  itself is spawned, and use `Pin<Box<dyn Future<Output = T> + Send + '_>>` solely for
  heterogeneous adapter collections.
- **Macros as last resort:** solve with functions, generics, and traits first; use small hygienic
  `macro_rules!` only to eliminate mechanical boilerplate; **ban procedural macros for domain or
  engine logic**. Macros never hide control-flow exits or emit undocumented public items.

---

## 5. Authority, Safety Interlocks and Capability Types

Authority over capital, cryptography, or physical hardware is a **compile-time linear value**,
never a boolean check or caller convention:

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

- **Unforgeable single-use tokens:** every capability token has private fields, a `pub(crate)` or
  module-private constructor inside its sole authority module, `#[must_use]`, and **no `Clone`,
  `Copy`, `Default`, or `Deserialize`**.
- **Consumed by value:** protected actions take the token **by value** (`permit: Permit`), never
  by shared reference (`&Permit`). Compile-fail tests (`trybuild`) verify that unpermitted calls
  and double-uses fail compilation.
- **Fail-safe boot and hardware interlocks:** controllers boot into `Disarmed` / `Safe`. Moving
  money or energizing costly hardware requires three simultaneous proofs: (1) an active
  monotonic watchdog lease, (2) a clear interlock state, and (3) a consumed capability token.
- **Fault-containment zones & graded degradation:** controllers enforce explicit blast-radius
  isolation across operating modes (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`). Faults
  in non-essential subsystems (telemetry sinks, reporting, or an isolated peer/entity) shed
  non-critical load, block new risk, and stabilize active actuators or positions — **never**
  crashing or halting the primary control loop or healthy peers.
- **OS-backed process authority:** file locks, Unix domain sockets, and hardware device handles
  live in owner-only (`0700`) directories enforced by OS permissions.
- **Cryptographically bound operator confirmations:** dangerous manual actions bind to a
  single-use nonce, a monotonic expiry, and a domain-separated SHA-256 digest of exact
  parameters (target, action, limits). Pending nonces live in a bounded fixed-capacity memory
  table; consumed nonces persist durably before execution.
- **Pure deny-by-default policy:** policy evaluators are pure deterministic functions, deny by
  default, record the exact matched rule ID on every allow/deny decision, and admit **zero
  remote runtime overrides** (every policy change is a reviewed, tested commit or signed config).
- **Mandatory idempotency:** every mutating command carries a client/intent idempotency identity;
  replays return the stored outcome without triggering a second external effect.

---

## 6. Errors

- **One typed taxonomy per crate:** libraries define structured `thiserror` types and expose an
  opaque `pub struct Error` with `.kind() -> ErrorKind` accessors and preserved `source()`
  chains so internal representations evolve without breaking callers. `anyhow` is forbidden
  outside `bins/*` top-level `main`, where it converts immediately into the binary's typed user
  or structured-output contract.
- **Structured context, zero string parsing:** errors carry typed fields (IDs, limits, codes),
  never pre-formatted prose alone. `Result<_, String>` and matching on `.to_string()` are
  forbidden. Every fallible `pub` function documents `# Errors`.
- **Closed external outcome classification:** every adapter maps external/hardware responses into
  `Auth | RateLimit | Transient | Permanent | Ambiguous` via an exhaustive table tested against
  every documented code. Unknown codes log redacted context and classify as `Ambiguous`, **never**
  success or permanent rejection.
- **Undecodable success is ambiguous:** a `2xx` / hardware-ACK response whose payload fails
  decoding or checksum validation is `Ambiguous`, never `Rejected`.
- **Zero blind mutation retries:** mutating external commands never auto-retry on timeout or
  `Ambiguous`; engines reconcile authoritative external state first (§8). Only provably
  idempotent reads retry under bounded backoff.
- **Total CLI exit codes:** `0` success, `2` invalid input/config, `3` auth/authority denial,
  `4` transport/hardware connectivity, `5` domain/interlock halt, `1` internal fault — tested
  exhaustively. No error path ever exits `0`.
- **Zero silent discards:** `let _ =`, `.ok()`, and `.unwrap_or_default()` on `Result` are
  forbidden unless justified on the **same line** with
  `// DISCARD-OK(telemetry|shutdown|best-effort): <exact reason>`. `arch-gate` validates both
  category and rationale.

---

## 7. Numerics, Money, Physical Units and Time

- **Explicit fixed-width integers:** domain, storage, and wire types use explicit portable widths
  (`u8`..`u128`, `i8`..`i128`). Architecture-sized `usize`/`isize` appears solely at in-memory
  slice/array indexing sites.
- **Distinct `Index`, `Count`, and `SizeBytes`:** never mix 0-based indices, 1-based counts, and
  byte sizes without explicit checked conversion helpers (`index + 1 == count`,
  `count * stride == size_bytes`).
- **Exact decimal money:** financial values pair exact fixed-scale integer minor units or checked
  decimals with an explicit currency code (`Money { amount, currency }`). `f32`/`f64` is
  forbidden in accounting, pricing, risk, or limit predicates. Overflow and division-by-zero
  return typed errors (never silent wrap, saturation, or zero).
- **Explicit rounding and division intent:** declare rounding per domain rule —
  midpoint-away-from-zero for statutory fees/taxes, conservative ceiling for risk/margin/safety
  margins, floor for executable lot/actuation sizing — and call `div_ceil`, checked exact
  division, or explicit floor division so remainder semantics are self-documenting.
- **Dimensional SI physical units:** physical quantities use unit-qualified newtypes
  (`Micrometers`, `Millimeters`, `Microseconds`, `Millivolts`, `Milliamps`, `NewtonMillimeters`,
  `MillidegreesCelsius`). Raw floating-point sensor readings validate `is_finite()` and physical
  range bounds at adapter ingress before converting into scaled fixed-point or bounded domain
  newtypes.
- **Ingress freshness & slew-rate plausibility:** syntactically valid sensor, telemetry, and
  market/pricing inputs must validate **monotonic freshness**
  (`now_mono - sample_mono <= staleness_max`) **and** physical/domain slew-rate plausibility
  (`|delta| / dt <= slew_rate_max`) before entering state machines. Stale or physically
  implausible samples reject into degraded/quarantine handling rather than driving decisions.
- **No silent `as` casts or unchecked `[]`:** numeric conversions use lossless `From` or checked
  `TryFrom`. Slice/vector indexing on untrusted or computed indices uses `.get(i)`.
- **Deterministic injected time:** standardize on one datetime crate; store and transmit UTC
  exclusively; never use calendar-month/day arithmetic for money, risk, or safety windows without
  an explicit day-count specification; read the OS wall clock in **exactly one** adapter module
  and inject time everywhere else via a `Clock` port. Drive all timeouts, rate gates, leases,
  watchdogs, and deadlines from monotonic ticks, never wall-clock timestamps or `sleep`-in-a-loop
  drift.

---

## 8. Sans-IO State Machines, Watchdogs and Durable Intents

Every entity with a lifecycle (command, actuation, transfer, mission task, lease, workflow) is
an explicit persisted state machine — never a bag of booleans or implicit task stack state:

```rust
/// Canonical L0 pure transition: deterministic, synchronous, zero I/O, bounded effects.
pub fn transition(
    state: &LifecycleState,
    event: LifecycleEvent,
    now_mono_ns: MonotonicNanos,
) -> Result<(LifecycleState, BoundedVec<Effect, MAX_EFFECTS>), TransitionError>;
```

- **Single-writer table:** every state documents its sole writer component and authority source
  (local policy, external response, reconciliation). Two writers for one state is a defect.
- **Normative transition matrix:** `From | Event | Guard | Emitted Effect | To` is documented and
  tested with >= 1 positive test per legal row and negative tests proving illegal edges reject.
- **Terminal states are sealed:** once terminal, a record emits zero further external effects.
  Retrying business intent mints a new record linked via `supersedes_id` with a fresh identity.
- **First-class ambiguity:** `Ambiguous` / `Unknown` is an explicit persisted state, never
  collapsed into success or failure. It resolves solely by querying authoritative external truth
  against the durable intent record — never from volatile memory.
- **Generation gating vs external facts:** stale internal events from superseded generations are
  dropped with a structured audit event. Authoritative external facts (executions, hardware
  telemetry confirmations, settlements) apply **exactly once** keyed by unique external ID,
  enforced by database constraints rather than memory sets alone.
- **Post-persistence immutability:** identity, target, direction, scope, and requested magnitude
  never mutate in place after creation; modifications create versioned or replacement records.
- **Persist before effect:** commit and audit every durable intent transition *before* emitting
  the external network or hardware command.
- **Cold-start recovery duty:** on boot, engines reconcile every `Ambiguous` and
  persisted-but-undispatched record to closure before admitting new commands.
- **Dead-man monotonic watchdog:** active controllers refresh a bounded monotonic watchdog lease
  only after invariant and health checks pass each tick. Lease expiry, tamper failure, or
  unhandled fault transitions hardware/execution immediately into deterministic `FailSafe`/`Halt`.
- **Granular vs global halt:** per-entity quarantine blocks (cleared only by reconciliation) are
  separate from global emergency halt interlocks.
- **Flight-recorder deterministic replay:** because `L0 core` and `L2b engines` are synchronous
  Sans-IO step machines driven solely by sequenced events and monotonic timestamps, engines
  journal sequenced inbound events so `bins/<project>-replay` can replay any production session,
  near-miss, or incident offline **bit-for-bit**, asserting identical state digests and emitted
  effects.

---

## 9. Persistence and Storage Durability

- **Durable intent precedes external action:** write and `fsync`/commit the justifying intent
  record before actuating hardware or transmitting a mutating network call.
- **Short, non-suspending write transactions:** enforce single-writer or strict
  serializable/immediate write lock acquisition per partition (e.g., `BEGIN IMMEDIATE` in SQLite,
  serializable/advisory-locked tx in Postgres, exclusive append lock in embedded journals). Never
  hold a transaction across I/O waits, network calls, or suspension boundaries.
- **Strict schema ownership:** each engine/module owns its tables or keyspaces exclusively; cross-
  module state access goes through typed Rust APIs, never shared raw table writes.
- **Constraint-enforced idempotency:** unique constraints enforce single application on
  `command_id`, `external_fact_id`, `idempotency_key`, and `consumed_nonce`.
- **Engine-enforced append-only history:** ledgers, external facts, audit chains, and state
  transitions are protected at the storage layer (`BEFORE UPDATE` / `BEFORE DELETE` abort
  triggers in SQL engines, or sealed CRC32C/SHA-256 append segments in journal engines) — never
  by application discipline alone.
- **Canonical pair-asserted encodings:** store UUIDs as lowercase canonical strings or fixed
  16-byte arrays, enums as `snake_case`, money as exact decimal string + ISO/domain currency
  code, physical quantities as explicit fixed-width integers in named base units, and structured
  blobs as canonical bytes paired with a SHA-256 digest column asserted on both write and read.
- **Verified durability configuration:** every storage connection sets and **asserts in a test**
  its durability invariants (e.g., SQLite `journal_mode=WAL`, `synchronous=FULL`,
  `foreign_keys=ON`, `busy_timeout`; Postgres `synchronous_commit=on`; journal `fsync` on file
  and parent directory).
- **Forward-only verified migrations:** migrations are numbered, transactional, SHA-256
  checksummed, and CI-tested against a fixture at version `N - 1`. Rollback is backup restore,
  never a down-migration.
- **Verified backups and crash proof:** backups use the storage engine's consistent snapshot API
  (never raw `cp` on a live file) and are periodically restore-verified. Crash safety is proven
  by `kill -9` injection at every persistence boundary (§12.5).

---

## 10. Wire Protocols, Framing and Cryptographic Canonicalization

### 10.1 Serialization

- **Strict schemas:** `serde` wire and config structs declare explicit `rename_all` and
  `deny_unknown_fields` on configuration and control planes. Unknown control fields never drop
  silently.
- **Explicit schema versioning:** every persisted or wire envelope carries an explicit version
  field. Pre-1.0 versions may break atomically; post-1.0 within-version evolution is additive.
- **Exact wire numerics:** `f32`/`f64` is forbidden for monetary or exact control setpoints on
  the wire.
- **Golden round-trip & rejection fixtures:** every wire type has committed golden fixtures,
  round-trip tests, and unknown/malformed-field rejection tests in CI.

### 10.2 Framed protocols and peer authority

- **Bounded length-prefixed framing & explicit endianness:** frames follow
  `version || u32_be_len || payload` (plus checksum/MAC where transport is untrusted), enforce a
  hard `frame_bytes_max` cap before allocating, verify frame integrity *before* parsing variable
  fields, process one request and one response per frame in deterministic order, and reject
  truncated frames or trailing bytes. Every multi-byte binary wire or hardware-bus field declares
  endianness explicitly (`from_be_bytes`/`to_be_bytes` or `from_le_bytes`/`to_le_bytes`);
  host-endian binary casts are forbidden.
- **Bounded decoders:** JSON/structured decoders enforce both byte-length and nesting-depth caps.
- **Monotonic relative deadlines:** requests carry `ttl_ms` relative to ingress monotonic time —
  never absolute wall-clock timestamps vulnerable to NTP/PTP jumps.
- **OS/cryptographic peer identity:** authority derives from authenticated transport identity
  (mTLS cert, Unix `SO_PEERCRED` UID/GID, signed hardware token), never from self-asserted
  payload fields (`actor` fields are audit attribution only).
- **Tested authority matrix & actionable rejections:** an explicit `Role x MessageType ->
  Allow/Deny` table is tested exhaustively over every role and message variant. Rejections never
  return a success envelope; error payloads carry a typed error kind, message, and remediation.
- **Single-version rejection by default:** mismatched protocol versions fail closed with a typed
  diagnostic error; multi-version negotiation requires an ADR.

### 10.3 Canonicalization and tamper-evident hash chains

- **Deterministic canonical bytes:** hashed JSON payloads use RFC 8785 (JCS) over versioned
  schemas, encoding exact decimals as strings so precision never shifts. Binary digests use
  big-endian fixed-width integers and `u32` big-endian length prefixes for variable fields so
  concatenation collisions are mathematically impossible.
- **Domain-separated digests:** every hash prefixes its purpose tag:
  `SHA256("<project>/<purpose>/v1\0" || canonical_bytes)`.
- **Contiguous audit hash chains:** audit records chain from a documented genesis digest using
  contiguous sequence numbers assigned inside the write transaction (never gap-prone
  auto-increment) and a unique constraint on `prev_hash`.
- **Golden vectors & startup tamper halt:** every canonicalized type has committed golden hash
  vectors. Startup verifies audit-chain continuity and prefix digests; any mismatch triggers an
  immediate **tamper halt and operator alert** — never automatic "repair".

---

## 11. Memory Planes, Paced Batching and Edge Concurrency

### 11.1 Two-plane memory discipline

- **Data / Decision Plane (`L0 core` and `L2b engines`):** pre-allocate arenas, slabs, ring
  buffers, and fixed-capacity collections (`ArrayVec`/fixed arrays) during initialization.
  **Hot-path transitions perform zero dynamic heap allocations per tick/event**, enforced by a
  counting-allocator unit-test gate (`assert_zero_alloc`).
- **Control / Adapter Plane (`L2a adapters`, startup config, cold diagnostics):** heap allocation
  is permitted strictly with explicit capacity bounds (`with_capacity(bound)`), hard ingress byte
  caps, buffer reuse across requests, and `Box<[T]>` / `Box<str>` for immutable owned sequences.
- **Zero lazy `.clone()` and zero buffer bleed:** pass read views (`&str`, `&[T]`) rather than
  cloning to appease borrow checks. Clear/zeroize reused I/O scratch buffers before reuse so
  stale payload bytes never bleed across frames or tenants.

### 11.2 Single-owner state and paced batching

- **No `Arc<Mutex<T>>` state soup:** shared mutable domain/engine state behind `Arc<Mutex<_>>` or
  `Arc<RwLock<_>>` is forbidden. Every mutable state graph has **one owning thread or engine
  loop**, mutated sequentially via message passing over bounded channels with documented
  capacities (`unbounded_channel` is forbidden).
- **Run at your own pace:** engines never execute unbounded work reactively per external packet.
  They pull from inbound rings/channels in bounded batches (`batch_count_max`), amortizing
  storage flushes and keeping latency deterministic under load spikes.
- **Priority control lanes:** emergency halt, watchdog, and health signals travel on dedicated
  bounded channels drained **before** normal data-plane work (`biased;` / priority poll) so flood
  traffic never starves safety interlocks.

### 11.3 Edge async and process lifecycle (`L2a adapters` and `L3 binaries`)

- **Async strictly at the edge:** async runtimes (Tokio) exist only in `L2a adapters` and `L3
  binaries` to multiplex network/device I/O into bounded channels feeding synchronous `L2b
  engines`.
- **Release-mode worker blocking guard:** blocking syscalls, disk I/O, and CPU spins on async
  worker threads are forbidden and detected in release builds via a thread-local flag set in the
  runtime's `on_thread_start` hook (never `Handle::try_current()`, which succeeds inside
  `spawn_blocking`).
- **Lock, atomic, and cancellation safety:** synchronous locks are never held across `.await`
  (`clippy::await_holding_lock = "deny"`). Where adapter locks exist, lock ordering is
  documented and acyclic. `Ordering::Relaxed` atomics are forbidden except on passive monotonic
  telemetry counters that never gate control flow or memory visibility (preventing ARM64 weak-
  memory races); synchronization atomics use `SeqCst` or documented `Acquire`/`Release` pairs
  naming the guarded invariant. Every `select!` branch is provably cancel-safe or persists state
  prior to `.await`. Every I/O call and shutdown phase carries an explicit monotonic timeout.
- **Structured concurrency:** every background thread or task is named, owned by a supervisor
  handle or `JoinSet`, and joined on shutdown. Fire-and-forget spawning is forbidden.
- **Phased fail-safe shutdown:** `Running -> DrainingCriticalOnly -> SafeDisarmAndFlush ->
  HardStop`, completing within the supervisor's kill budget.
- **Fail-fast release abort:** `[profile.release]` sets `panic = "abort"` (kept unwind-capable in
  `dev`/`test` profiles so standard test harnesses operate cleanly; crash tests run isolated
  child binaries). Process supervisors enforce restart rate-limits so poison inputs halt cleanly
  rather than crash-looping.

---

## 12. Verification, Deterministic Simulation and Formal Proofs

### 12.1 Test placement

| Verification Kind | Mandatory Location |
| :--- | :--- |
| Focused private-invariant unit tests | Inline `#[cfg(test)] mod tests` (<= 150 lines) |
| Exhaustive unit suites, table & property tests | `src/<module>/tests/` |
| Public crate-API integration tests | `<crate>/tests/` |
| Deterministic Simulator (DST) & port contracts | `crates/test-support` + engine test suites |
| Subprocess `kill -9` crash & CLI acceptance | Dedicated integration binary tests (1 file/command family) |
| Parser/codec fuzz harnesses & corpora | Workspace `fuzz/` crate |

- A standalone `src/tests.rs` is forbidden; `proptest!` and `#[kani::proof]` harnesses live next
  to the invariants they verify.
- Every test creates its own RAII `TempDir` / isolated DB instance by value (never `.keep()`,
  never writing into the repository tree).

### 12.2 Naming, assertions and bad-test elimination

- **Sentence naming:** `subject_condition_expected` (covering both positive valid space and
  negative boundary/rejection space).
- **Contract assertions:** one behavior per test; match typed error variants and structured
  fields (never display strings or log lines); include failure context messages on non-obvious
  assertions; never depend on OS thread/task scheduling order.
- **Delete or fix any defective test** that: (1) cannot fail (tautological), (2) asserts mock
  invocation counts rather than state/output properties, (3) depends on wall time, sleep, or
  test execution order, (4) pins buggy behavior as expected, (5) repeats identical inputs for
  fake count, (6) copies production implementation logic instead of using an independent oracle,
  or (7) is `#[ignore]` without a tracked issue or `contract`-lane tag.
- **Zero flakiness:** injected clock, seeded RNG, zero `sleep`, zero live network. A flaky test
  is quarantined with owner + expiry and fixed or deleted before expiry; **never auto-retry
  failing tests**.

### 12.3 Deterministic Simulation Testing (DST)

- `crates/test-support` provides a single-threaded, seeded **Deterministic Simulator** driving
  `L2b engines` over simulated `L1 ports` (virtual monotonic clock, fault-injecting storage,
  reordering/dropping transport, simulated hardware bus).
- Every PR runs >= 256 DST seeds (`ci`) and `nightly` runs >= 10,000 seeds, asserting global
  conservation, safety-interlock invariants, idempotency, and post-crash recovery convergence
  after every simulated step. Any failing seed becomes a permanent named regression test.

### 12.4 Property testing and bounded model checking (`kani`)

- **Property tests (`proptest`):** disable `failure_persistence` (shrunk failures become named
  code tests, never committed seed files); use boundary-biased generators (`0`, `1`, `MAX - 1`,
  `MAX`, duplicates, expired TTLs); verify stateful command sequences against a simple reference
  model (>= 256 cases in `ci`, >= 1,024 in `nightly`).
- **Formal proofs (`kani`):** critical `L0 core` checked math, fee/risk/unit rounding, canonical
  framing bounds, and safety-interlock predicates carry `#[kani::proof]` bounded model-checking
  harnesses verified in `nightly` to prove zero panic, overflow, or invariant violation across
  all bit-patterns within domain bounds.

### 12.5 Fuzzing and OS fault injection

- **Parser fuzzing:** every external parser/decoder (JSON, binary frames, config, hardware
  telemetry, CSV) has a `cargo-fuzz` target calling the **exact production entry point** with an
  invariant/round-trip oracle. Compile-only fuzz checks fail the gate; `ci` runs smoke iterations
  and `nightly` runs sustained fuzz budgets.
- **Process `kill -9` crash matrix:** fault-injection tests spawn real child binaries, issue
  `SIGKILL` across every persistence and actuation boundary, cold-restart, run startup
  reconciliation (§8), and assert zero data corruption and **at-most-once / exactly-once**
  external effect semantics under injected `5xx`, `429`, timeouts, truncated frames, duplicate
  and out-of-order deliveries, clock jumps, and `ENOSPC` (disk full).

### 12.6 Fakes, external probes, coverage and mutation

- **Contract-verified fakes:** hand-written fakes in `crates/test-support` pass the exact same
  port contract suite as real adapters. Mocking frameworks are forbidden in `core` and `engines`.
  Deterministic mock servers script fault modes and record requests without fabricating unreceived
  successes. Production code contains zero test-only branches.
- **Scheduled external contract probes:** real-system probes mark `#[ignore = "contract-lane"]`
  locally, execute read-only on schedule (`contract` lane), page on failure, never skip silently,
  and run mutating probes only on explicit operator trigger with hard micro-caps and immediate
  cancellation.
- **Ratcheting coverage & mutation proof:** per-crate coverage enforces non-decreasing floors
  without `--ignore-run-fail`. `cargo-mutants` runs on PR diffs (`ci`) and full crates
  (`nightly`); surviving mutants are fixed (or explicitly marked `#[mutants::skip]` with a proof
  comment on equivalent mutants). Every bug fix lands with a red-before-green regression test
  **plus** a codebase-wide sweep eliminating sibling instances of the defect class.

---

## 13. Lints, Formatting, `xtask` and Architecture Gates

- **Enforcement hierarchy:** compile-time types and typestates first, compiler/Clippy lints
  second, executable `arch-gate` tests third, code review last.
- **Pinned toolchain & formatting:** `rust-toolchain.toml` pins the exact compiler version.
  `rustfmt.toml` enforces 4-space indentation and `max_width = 100` via `cargo fmt --check`.
- **Single gate runner:** `cargo xtask` is the **sole** automation entry point (`quick`, `ci`,
  `nightly`, `contract`, `release`). Makefiles, shell scripts, or duplicate CI command glue are
  forbidden. Clippy runs per binary with `-D warnings` (never `--workspace` across conflicting
  feature sets).
- **Workspace lint, profile, and `clippy.toml` baseline** (inherited by every crate):

```toml
# Cargo.toml
[workspace.lints.rust]
unsafe_code = "forbid"                    # Zero unsafe anywhere in workspace; no exceptions
unused_must_use = "deny"
missing_debug_implementations = "deny"

[workspace.lints.clippy]
all = { level = "deny", priority = -1 }
pedantic = { level = "deny", priority = -1 }
allow_attributes = "deny"                 # Forbids #[allow]; use #[expect(lint, reason = "...")]
cognitive_complexity = "deny"
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"                            # Explicit assert! only for invariant violations (§4.2)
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

[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
overflow-checks = true                    # Hardware/money safety: integer overflow never wraps

# clippy.toml — enforces §3 ceilings and test-only .expect("reason") at compile time
# allow-unwrap-in-tests = false
# allow-expect-in-tests = true
# allow-dbg-in-tests = false
# cognitive-complexity-threshold = 15
# too-many-lines-threshold = 80
# too-many-arguments-threshold = 5
```

- **Strict lint suppression hygiene:** `#[expect(lint, reason = "...")]` is the sole permitted
  override (auto-failing when stale); `#[allow]` is banned except at module scope on untouched
  machine-generated code naming its generator. `#[expect(dead_code)]` is forbidden (delete dead
  code); `#[deprecated]` is forbidden pre-1.0.

### 13.1 Executable `arch-gate` specification

`xtask` / an `arch-gate` test suite parses `Cargo.toml` metadata and the AST/source tree to fail
CI on everything the type system alone cannot express:

1. **Diamond DAG & sibling isolation:** verifies `L0 -> L1 -> (L2a || L2b) -> L3` and proves
   zero edges exist between any `*-adapter-*` and `*-engine-*` crate.
2. **Layer purity, determinism & Sans-IO enforcement:** proves `L0 core` and `L2b engines`
   import zero async runtimes (`tokio`, `async-std`), network/DB drivers, filesystem I/O,
   wall-clock APIs, or unordered `std::collections::{HashMap, HashSet}`, and that `L0`/`L1`
   public APIs expose zero third-party types.
3. **Module & export layout:** enforces `mod.rs` ban in `src/` (outside `tests/mod.rs`), bans
   `src/tests.rs`, bans `prelude` modules and `pub use *`, and checks §3 file, function,
   module-root, depth, parameter, and 12-entry directory ceilings.
4. **Forbidden constructs:** bans `unsafe`, direct/mutual recursion in production modules,
   `unbounded_channel`, `Arc<Mutex<...>>` / `Arc<RwLock<...>>` in `core` and `engines`,
   undocumented `Ordering::Relaxed`, shell-interpolated subprocesses (`sh -c`), unannotated
   `Result` discards, `println!`/`eprintln!` outside CLI output adapters, `std::env::var` outside
   `bins/*`, `.proptest-regressions` files, historical meta-comments, and any lingering
   `ratchet.toml` when claiming full compliance.
5. **Live-needle self-tests:** every `arch-gate` rule includes a unit test feeding a synthetic
   violation fixture to prove the detector still fires after refactors.

### 13.2 Non-bypassable hermetic CI lanes

`--ignore-run-fail` and automatic test retries are forbidden; a gate that cannot fail is a bug.
`quick` and `ci` are **100% hermetic and runnable offline**:

| Lane | Trigger | Mandatory Checks |
| :--- | :--- | :--- |
| `quick` | Inner loop | `fmt --check`, per-binary `clippy -D warnings`, `arch-gate`, targeted `nextest` |
| `ci` | Every PR / merge | Full per-binary `clippy -D warnings`, `nextest`, `arch-gate` + live-needle self-tests, `trybuild` capability compile-fail proofs, DST (>= 256 seeds) + flight-recorder replay determinism, `assert_zero_alloc` hot-path checks, Miri on pure `L0 core` & `L2b engines`, `kill -9` crash matrix, golden wire/hash fixtures, `cargo-public-api` diff, diff `cargo-mutants`, coverage floors, fuzz smoke iterations, docs reachability/link gate, `cargo-deny`, `cargo-machete` |
| `nightly` | Scheduled nightly | Full `cargo-mutants`, `kani` formal proofs on `L0 core`, DST (>= 10,000 seeds), sustained `cargo-fuzz`, Loom concurrency models on adapter primitives, `cargo hack --feature-powerset`, instruction-count benchmark regression gate, `cargo-udeps`, `cargo-audit`, `cargo-geiger` |
| `contract` | Scheduled / operator | Read-only external system/hardware contract probes (mutating probes operator-triggered only) |
| `release` | Signed tag | Full `ci` + `nightly` verification, latency/instruction budget verification, reproducible `--locked` build, signed artifacts & SBOM |

---

## 14. Documentation

- **Module headers (`//!`):** every module begins with what responsibility it owns, what
  invariants it upholds, and **why** its boundary exists.
- **Public item docs (`///`):** begin with a single-line summary (~15 words), followed by usage
  context and canonical `# Errors` and `# Panics` sections wherever applicable. Deliberate facade
  re-exports carry `#[doc(inline)]`.
- **High-signal timeless comments:** write complete sentences explaining *why* and domain
  math/hardware constraints — never restating *what* the syntax already says, never leaving
  commented-out code, and never embedding stale ticket IDs, refactoring history, migration phases,
  or rule citations (`// Moved from utils.rs`, `// Phase 2`, `// Per §4.1`).
- **Tracked work & named constants:** every `TODO` cites an issue (`TODO(#123): ...`). Magic
  numbers are forbidden; promote them to unit-suffixed constants with rationale comments.
- **Gated living docs:** every crate has a `README.md` (responsibility, architecture layer, key
  invariants). Every Markdown doc in `docs/` is reachable from `docs/index.md` with CI-verified
  relative links and updates in the same commit as the behavior it describes.

---

## 15. Dependencies and Supply Chain

Evaluate in strict order: **`core`/`std` -> existing workspace crate -> vetted minimal third-
party crate -> small, fully tested domain code**.

- **Never hand-roll:** cryptography, TLS, untrusted wire/format parsers, storage engines,
  compression, memory allocators, or low-level lock-free primitives.
- **Always hand-roll (with exhaustive tests):** domain state machines, safety interlocks,
  accounting/physical formulas, ID/digest domain tags, and authorization policies.
- **Strict admission bar:** every new direct dependency requires written justification (an ADR
  for foundational crates), active maintenance (release within 12 months or explicit ADR waiver),
  OSI-approved permissive license, `default-features = false` with minimal features, clean
  advisories, pinned MSRV compatibility, zero avoidable duplicate major versions, and zero
  unjustified C/`-sys` build scripts.
- **Absolute zero workspace `unsafe`:** workspace crates never use `unsafe` (§13). If hardware or
  OS interfacing requires FFI, it lives in an external, standalone, single-purpose wrapper
  repository vetted by `cargo-geiger`, Miri/ASan, and an ADR before admission.
- **Reproducible supply chain:** commit `Cargo.lock` and pass `--locked` on every build/test
  invocation; pin all CI actions/containers by full commit SHA; audit continuously with
  `cargo-deny`, `cargo-audit`, `cargo-machete`, `cargo-udeps`, and `cargo-geiger`.
- **Banned dependencies:** `openssl` and `native-tls` (use `rustls`), `serde_yaml`,
  `lazy_static` (use `std::sync::LazyLock`), unpinned git dependencies, out-of-workspace path
  dependencies, and any unmaintained advisory-flagged crate. Dependency updates land as dedicated
  reviewed commits, never mixed with feature work.

---

## 16. Performance and Mechanical Sympathy

- **Design-time resource sketches:** before coding hot subsystems, budget bandwidth and latency
  across the four physical resources in order of cost: **network -> disk -> memory -> CPU**,
  weighted by invocation frequency.
- **Batching and cache sympathy:** amortize syscalls, `fsync`s, channel crossings, and cache
  misses by processing bounded batches over contiguous flat slices/arrays rather than pointer-
  chasing nested heap allocations. Extract tight inner compute loops into standalone pure
  functions taking primitive/slice arguments so register caching is transparent to both compiler
  and reader.
- **Deterministic measurement:** guard hot paths with `assert_zero_alloc` unit assertions and
  instruction-count benchmarks (deterministic on shared CI) compared against committed baselines.
  Updating a benchmark baseline requires a reviewed commit demonstrating the measurement.
- **Enforced latency budgets:** critical path p50/p99/max budgets are codified in executable
  tests and production SLO monitors, never left as aspirational comments.

---

## 17. Compatibility and Versioning

- **Pre-1.0 zero-shim rule:** before `1.0.0`, delete superseded types, paths, and adapters
  outright in a single atomic commit updating every call site. Compatibility aliases and dead
  migration shims are forbidden.
- **Post-1.0 disciplined semver:** public library surfaces are tracked by `cargo-public-api`;
  breaking changes require an ADR and migration guide. Approved deprecations point to their
  replacement for exactly one minor release and are deleted on schedule.
- **Fail-closed protocol versions:** wire protocols reject version mismatches immediately unless
  multi-version support is explicitly chartered by an ADR.

---

## 18. Observability, Secrets and Redaction

- **Structured stderr telemetry, clean stdout contract:** emit structured JSON logs to `stderr`;
  reserve `stdout` strictly for machine-parseable CLI/IPC output contracts. Log each operational
  error **once** at the handling boundary at the severity of its system consequence — never
  log-and-rethrow upstream.
- **Work-unit spans and single metrics authority:** wrap each command, actuation, or
  reconciliation pass in a `tracing` span carrying stable fields (`command_id`, `entity_id`,
  `generation`, `state`). Maintain **one** typed metrics registry per process using latencies
  computed from the injected monotonic clock and zero-allocation hot-path counters.
- **Mandatory data classification:** classify every log field, span attribute, and metric label
  as `secret | sensitive | internal | public`.
- **Zeroizing secrets & universal redaction:** wrap keys, tokens, nonces, and credentials in
  `Zeroize`-on-drop types without `Debug`, `Display`, or `Clone` leaks; **never pass secrets via
  environment variables or CLI flags** (load from `0600` files, OS keyrings, or HSMs). Enforce
  redaction across JSON serializers, error chains, `tracing` visitors, and the process panic
  hook — each proven by a secret-canary injection test.
- **Constant-time verification & OS boundary hardening:** verify MACs, digests, signatures, and
  auth tokens strictly in constant time (`ConstantTimeEq`, never `==`). Canonicalize and jail
  all filesystem paths inside an approved root directory, and spawn external processes strictly
  with explicit argument vectors (`Command::new(bin).args([...])`), forbidding shell
  interpolation (`sh -c`).
- **Logs are never authority:** operational decisions and recovery reconstruct strictly from
  durable verified state (§9), never from log streams.

---

## 19. Governance

- **Architecture Decision Records (ADRs):** irreversible, security-sensitive, dependency, or
  architectural changes require `docs/adr/NNNN-slug.md` (status, date, context, decision,
  rejected alternatives, safety/performance consequences, affected sections, approval) indexed in
  `docs/adr/index.md`.
- **Change classes:**

| Class | Scope | Mandatory Gate |
| :--- | :--- | :--- |
| Editorial | Docs clarity, typo, broken link | `cargo xtask ci` docs gate + review |
| Code | Feature, refactor, bug fix | Full `cargo xtask ci`, red-before-green + class sweep for bugs |
| Configuration | Limits, endpoints, hardware calibration | Typed schema validation, audit record, controlled restart |
| Architecture | Layer boundary, new authority, store, crate, dep | Approved ADR + `arch-gate` update + owner sign-off |
| Emergency | Active incident containment | Safe halt/mitigation first; ADR + full tests within 24h or revert |

No change is both emergency and permanent.

- **Commit discipline:** Conventional Commits (`type(scope): imperative summary`) with
  self-contained commit bodies explaining *why* for `git blame`; one logical change per commit;
  **never mix structural refactoring with behavior changes**; short-lived branches; squash or
  linear fast-forward merges.
- **Definition of done:** workspace compiles warning-free; `cargo xtask ci` exits `0`;
  `ratchet.toml` is absent and zero raised size ceilings or `#[allow]` attributes exist; new
  behavior fails its test when removed; docs and ADRs match code in the same commit.
- **Post-incident class immunity:** closing any bug or incident requires (1) a red-before-green
  regression test, (2) a full workspace sweep eliminating sibling instances, and (3) escalating
  prevention up the enforcement hierarchy — encoding the invariant as a compile-time
  type/typestate, a lint, or a new `arch-gate` rule with a live-needle self-test whenever
  structurally expressible — so the defect class can never compile again.
- **Operational cadence:** monthly reviewed dependency batch, monthly pinned-toolchain upgrade
  through full `nightly` gate, quarterly architecture & `cargo-geiger` audit, periodic backup-
  restore and emergency-halt drill.

---

## 20. Review Checklist

Every pull request review and codebase compliance audit evaluates all 20 questions. Any **"no"**
blocks merge or compliance sign-off:

1. **Gate evidence:** did `cargo xtask ci` exit `0` in the current tree with zero warnings and no
   `ratchet.toml` or allowlist pins?
2. **Design-before-code:** for new subsystems, are invariants, fault-containment boundaries,
   transition tables, and resource sketches documented?
3. **Sibling DAG & Sans-IO purity:** are `L0 core` and `L2b engines` 100% synchronous and pure
   (zero async, zero I/O, zero wall clock, zero unordered `HashMap`/`HashSet`), and are
   `adapters` and `engines` strictly isolated from importing one another?
4. **Zero leaked types & single path:** do `core` and `ports` expose zero third-party types, and
   is every `pub` item reachable through exactly one canonical path (no preludes, no glob
   re-exports, no compatibility shims)?
5. **File & module discipline:** is `src/**/mod.rs` absent (outside `tests/mod.rs`), is every
   module named for domain meaning (no `utils`/`common`/`helpers`/`types`), and does every file
   (<= 500), function (<= 80), root (<= 100), and directory (<= 12) meet §3 ceilings?
6. **Bounded execution:** is recursion completely absent, and does every loop, queue, channel,
   cache, batch, and decoded collection enforce an explicit upper bound?
7. **Assertions & error split:** do operational errors return exhaustive typed `Result`s (zero
   silent discards, zero `unwrap`/`expect` in libraries), while internal invariant checks use
   release-active pair `assert!` and `const { assert!(...) }`?
8. **Compile-time authority & graded interlocks:** are dangerous actions guarded by typestates,
   active monotonic watchdogs, and value-consumed capability tokens (`trybuild`-tested), with
   blast-radius isolation (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`)?
9. **Exact numerics, units & feed plausibility:** are `f32`/`f64` and `usize` excluded from
   money, control decisions, storage, and wire models; are money, SI physical units, `Index`,
   `Count`, and `SizeBytes` strongly typed with big-endian unit names; and do external feeds
   enforce freshness and slew-rate plausibility?
10. **State-machine rigor & flight-recorder replay:** does every lifecycle state have one writer,
    a tested transition matrix (positive + negative edges), sealed terminals (`supersedes_id`),
    first-class `Ambiguous` handling, persist-before-effect ordering, cold-start reconciliation,
    and bit-exact offline replayability in `<project>-replay`?
11. **Storage & tamper integrity:** are transactions short and non-suspending, append-only tables
    trigger/checksum-protected, durability settings test-verified, and explicit-endianness frames
    and domain-separated hash chains verified at startup?
12. **Two-plane memory & single-owner state:** are hot `core`/`engine` paths zero-allocation
    (`assert_zero_alloc`), free of `Arc<Mutex<T>>` state soup, and paced by bounded batch drains
    with priority halt lanes?
13. **Edge async & ARM64 atomic safety:** are async workers protected by the release-mode
    blocking guard, free of locks across `.await`, bounded by timeouts, cancel-safe in `select!`,
    free of control-flow `Ordering::Relaxed`, and wired into phased fail-safe shutdown?
14. **Zero `unsafe` & clean supply chain:** is `#![forbid(unsafe_code)]` active across every
    workspace crate, `--locked` enforced, banned crates absent, and `cargo-deny`/`machete` green?
15. **Test quality & DST:** does every test fail if the guarded behavior is removed, run
    deterministically without `sleep`, cover positive and negative space, and pass Deterministic
    Simulation Testing and `kill -9` crash recovery?
16. **Class-immunity bug closure:** if fixing a bug, was the test proven red first, was the
    workspace swept for siblings, and was prevention escalated into a type, lint, or `arch-gate`
    rule wherever structurally expressible?
17. **Side-channel, OS & secret hygiene:** are secrets zeroizing and absent from env vars/CLI
    args, MACs/tokens checked in constant time, paths jailed, `sh -c` absent, and redaction
    proven across logs, errors, spans, and panics by canary tests?
18. **HashDoS resistance:** do untrusted external ingress maps use `BTreeMap` or keyed DoS-
    resistant hashing rather than unseeded fast hashers?
19. **Timeless docs & hygiene:** do `//!` and `///` docs explain *why*, are all docs linked from
    `docs/index.md`, and is the tree free of historical refactoring meta-comments?
20. **Predictable placement:** would an engineer new to the repository predict the exact crate,
    directory, and filename of every item added or modified?
