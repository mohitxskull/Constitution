# Critical-Systems Rust Codebase Constitution

> **Status:** NORMATIVE · **Version:** 3.0 · **Owner:** repository owner
>
> The uncompromising architecture, safety, craft, and code-quality law for mission-critical Rust
> codebases. Priority order is absolute:
> **Safety > Correctness > Determinism > Performance > Developer & Operator Experience**.
> Every rule is mandatory: there are no `SHOULD` or `MAY` clauses, zero backward-compatibility
> shims, zero migration debt ratchets, and zero waivers. Perfection is chosen over convenience at
> every boundary — even when compliance requires a clean-slate rewrite.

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
- **Zero debt, zero shims, zero ratchets:** allowlists, debt trackers, `#[allow]` overrides,
  `#[deprecated]` items, compatibility wrappers, and flaky-test quarantines never exist in the
  repository. Any deviation is a defect fixed immediately, or the constitution is amended first
  via an approved ADR (§20).

### 0.3 Operational protocols

This document governs four operational modes across engineers, reviewers, and automated
engineering systems:

1. **Planning & design-before-code:** no production `.rs` code is written for a new system or
   subsystem until six design artifacts exist: (a) ubiquitous domain terms in `docs/glossary.md`
   (§14), (b) conservation and safety invariants in `docs/invariants.md`, (c) trust and fault-
   containment boundaries, (d) state-machine single-writer and transition tables (§8),
   (e) network/disk/memory/CPU resource sketches (§16), and (f) exact crate and file placement in
   the closed-world workspace anatomy (§1.2).
2. **Architectural & implementation decisions:** every design trade-off resolves strictly by
   `Safety > Correctness > Determinism > Performance > Developer & Operator Experience`, enforced
   in order by `Compile-Time Types > Compiler/Clippy Lints > Executable Arch-Gate > Code Review`.
3. **Adversarial review & audit:** rubber-stamp approvals are forbidden. Reviews actively attempt
   to falsify invariants, cite `[§X.Y] path:line`, state the concrete financial, physical, or
   security failure mode, verify that tests fail when guarded logic is removed, and block merge
   on any `"no"` in §21.
4. **Clean-slate codebase convergence:** when bringing a non-compliant codebase under this
   constitution, never bend the target architecture, folder anatomy, or type model to minimize
   diff size or preserve legacy boundaries:
   - *Extract the specification first:* capture the domain glossary, conservation/safety
     invariants, state-machine transition matrices, and black-box golden input/output fixtures
     from the existing system.
   - *Establish the gate:* put `xtask` and `arch-gate` (§13.1) in place first so every rule is
     mechanically enforced from commit one.
   - *Rebuild cleanly bottom-up:* author pure crates in topological order (`L0 core` ->
     `L1 ports` -> isolated siblings `L2a adapters` and `L2b engines` -> `L3 bins/*`) in the
     exact canonical file anatomy (§1.2), replacing legacy code outright rather than wrapping or
     carrying debt. In-place edits are permitted only when a crate already conforms to the
     diamond DAG and Sans-IO state-machine architecture.

---

## 1. Workspace and Crate Architecture

### 1.1 Diamond dependency graph and zero-dependency `L0 core`

The workspace is a strict directed acyclic graph with isolated sibling middle layers:

```text
                  ┌───────────────────────────────────┐
                  │ L3  bins/<project>-<role>         │  composition roots: CLI/config, telemetry,
                  │     (deployment binaries)         │  memory arenas, event-loop I/O bridge
                  └─────────────────┬─────────────────┘
                         depends    │    depends
                    ┌───────────────┴───────────────┐
                    ▼                               ▼
  ┌───────────────────────────────────┐   ┌───────────────────────────────────┐
  │ L2a crates/<project>-adapter-*    │   │ L2b crates/<project>-engine-*     │
  │     external & hardware I/O:      │   │     synchronous Sans-IO kernels:  │
  │     wire/DB DTOs, codecs, buses   │   │     orchestration, interlocks     │
  └─────────────────┬─────────────────┘   └─────────────────┬─────────────────┘
                    │     STRICT SIBLINGS: neither may      │
                    │     depend on the other               │
                    └───────────────┬───────────────┬───────┘
                                    ▼               ▼
                  ┌───────────────────────────────────┐
                  │ L1  crates/<project>-ports        │  pure synchronous boundary traits: store,
                  └─────────────────┬─────────────────┘  transport, hardware bus, clock, crypto
                                    ▼
                  ┌───────────────────────────────────┐
                  │ L0  crates/<project>-core         │  ZERO external crates (core/alloc/std only):
                  └───────────────────────────────────┘  types, units, math, pure state transitions
```

A strict DAG makes an illegal dependency a **Cargo build failure, not a review comment**:

- **`L0 core` has zero third-party dependencies:** its `[dependencies]` table in `Cargo.toml` is
  **empty** (`core`/`alloc`/`std` only — zero `serde`, zero `thiserror`, zero proc-macros). It
  contains zero I/O, filesystem access, networking, async runtime, threads, environment reads,
  CLI parsing, or wall-clock reads. It owns domain types, dimensional and monetary math,
  invariants, and pure state transitions
  `(State, Event, MonotonicTime) -> Result<(State, BoundedEffects), Error>`.
- **`L1 ports` and `L2b engines` are 100% proc-macro-free and synchronous:** neither depends on
  `serde`, `clap`, `sqlx`, `tokio`, `thiserror`, or any procedural-macro or I/O crate. `L1 ports`
  depends only on `L0 core`; `L2b engines` depend only on `L0 core` and `L1 ports`. Keeping
  `L0`–`L1`–`L2b` free of proc-macros guarantees sub-2-second clean kernel builds, zero domain
  supply-chain surface, and unbypassable `Parse, don't validate` constructors.
- **Zero leaked third-party types:** `L0 core`, `L1 ports`, and `L2b engines` never expose any
  external crate type in a public signature. Wire and database DTOs (`#[derive(Serialize,
  Deserialize)]`) live exclusively in `L2a adapter-*/src/codec.rs` and convert to `L0` domain
  types via validated `TryFrom`.
- **`L2a adapters` and `L2b engines` are strictly isolated siblings:** neither may depend on the
  other. `L2a adapters` translate protocols and transport I/O without business policy, risk
  rules, or state-machine orchestration; `L2b engines` drive deterministic Sans-IO step loops,
  durability ordering, safety interlocks, watchdogs, and reconciliation strictly via `L1 ports`.
- **`L3 binaries` (`bins/*`) are composition roots only:** they wire concrete `adapters` to
  `engines`, run the outer runtime/channel bridge, and own process lifecycle (CLI parsing,
  signals, telemetry init, phased shutdown). Zero domain logic lives in `bins/*`. Every library
  crate has at least one workspace dependent (orphan libraries fail `arch-gate`), and no library
  ever depends on a binary.
- **Single authority per concern:** exactly one component owns command admission, interlock/halt
  state, the leader or hardware lease, status projection, policy approval, and audit append. No
  two components both throttle, both write, or both decide the same invariant.
- **Dual enforcement:** dependency direction, zero-dependency `L0`, proc-macro isolation, and
  sibling isolation are enforced by Cargo and verified by `arch-gate` (§13.1).

### 1.2 Closed-world repository and internal crate anatomy

Every file and folder in the repository has one exact place. Unlisted root files, stray dotfiles,
Makefiles, shell scripts, or ad-hoc root folders fail `arch-gate`:

```text
<repo-root>/                         # CLOSED ROOT SET — no stray files, scripts, or folders
├── Cargo.toml                       # virtual workspace: edition = "2024", rust-version, deps, lints
├── Cargo.lock                       # committed and enforced via --locked
├── rust-toolchain.toml              # pinned compiler channel and components (rustfmt, clippy)
├── rustfmt.toml                     # max_width = 100, edition = "2024"
├── clippy.toml                      # function line (80), arg (5), complexity (15), test thresholds
├── deny.toml                        # cargo-deny: licenses, advisories, bans (multiple-versions=deny)
├── .gitignore                       # build outputs and OS artifacts only
├── CONSTITUTION.md                  # sole normative architectural and code-quality law
├── AGENTS.md                        # 3-line auto-binding pointer to CONSTITUTION.md
├── CLAUDE.md -> AGENTS.md           # symlink for automatic Claude Code enforcement
├── README.md                        # system overview, architecture summary, quickstart
├── bins/                            # L3 deployment binaries (one crate per operational role)
│   ├── <project>-controller/        # live hardware / ledger / execution daemon
│   │   └── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   ├── <project>-ctl/               # operator CLI (never links daemon live runtime stack)
│   │   └── src/{main.rs, cli.rs, config.rs, run.rs, output.rs}
│   ├── <project>-replay/            # bit-exact offline flight-recorder replay binary
│   └── <project>-migrate/           # offline schema/state migration & backup verifier
├── crates/                          # flat directory of cohesive library crates
│   ├── <project>-core/              # L0 pure zero-dep domain model
│   │   └── src/{lib.rs, error.rs, id.rs, unit.rs, time.rs, policy.rs, <entity>.rs}
│   ├── <project>-ports/             # L1 synchronous boundary traits (1 file per port)
│   │   └── src/{lib.rs, error.rs, clock.rs, store.rs, bus.rs, crypto.rs, watchdog.rs}
│   ├── <project>-engine-<domain>/   # L2b synchronous Sans-IO kernel
│   │   └── src/{lib.rs, error.rs, config.rs, state.rs, step.rs, interlock.rs, reconcile.rs}
│   ├── <project>-adapter-<target>/  # L2a external wire, storage, or hardware-bus adapter
│   │   └── src/{lib.rs, error.rs, config.rs, codec.rs, driver.rs}
│   └── test-support/                # dev-only fakes, port contract suites, deterministic simulator
├── xtask/                           # sole workspace gate, replay, and automation binary
├── fuzz/                            # cargo-fuzz targets + fuzz/corpus/<target>/
├── benches/                         # deterministic instruction-count & latency benchmarks
├── fixtures/                        # golden wire/hash/replay vectors + MANIFEST.sha256
└── docs/                            # living documentation tree (gated by docs/index.md)
    ├── index.md                     # master reachability root
    ├── glossary.md                  # canonical domain vocabulary (1 word per concept)
    ├── architecture.md              # layer map, authority table, data/control planes
    ├── invariants.md                # conservation laws, safety bounds, threat boundaries
    ├── protocol.md                  # framing, endianness, canonicalization, authority matrix
    ├── runbooks/                    # operator degraded-mode, halt, and restore procedures
    └── adr/                         # index.md + NNNN-<slug>.md Architecture Decision Records
```

- **Optional `deploy/` directory:** container specs, systemd units, and hardware provisioning
  manifests live exclusively under `deploy/`, never scattered at repository root.
- **Mandatory layer skeleton files:**
  - Every fallible crate defines its single error taxonomy in **`src/error.rs`** (always
    singular; never `errors.rs` or scattered across leaf files).
  - `L2a adapter-*` crates separate `config.rs`, `codec.rs` (wire/DB DTOs & serialization),
    `driver.rs` (or `client.rs` for network transport), and `error.rs`, plus domain leaves as
    needed.
  - `L2b engine-*` crates separate `config.rs`, `state.rs`, `step.rs` (deterministic tick
    kernel), `interlock.rs`, `reconcile.rs`, and `error.rs`, plus domain leaves as needed.
  - `L3 bins/*` separate `main.rs` (<= 50 lines: panic/redaction hook, CLI parse, exit-code map),
    `cli.rs`, `config.rs`, `run.rs` (composition + phased shutdown), and `output.rs`.
- **Crate naming grammar:** every workspace crate matches `<project>-core`, `<project>-ports`,
  `<project>-engine-<noun>`, `<project>-adapter-<target>`, `test-support`, `xtask`, or
  `<project>-<role>` under `bins/`.
- **Single workspace manifest & automatic discovery:** root `Cargo.toml` defines
  `edition = "2024"`, `rust-version`, `version`, `license`, `[workspace.dependencies]`, and
  `[workspace.lints]`; members inherit via `.workspace = true`. `CONSTITUTION.md` is the sole
  normative law; `AGENTS.md` (with `CLAUDE.md` symlinked to it) holds only a 3-line pointer
  binding all automated tools and reviews to `CONSTITUTION.md`.

### 1.3 Binaries and feature isolation

- **One binary per operational role:** mega-binaries whose subcommands link disjoint dependency
  graphs are forbidden. `<project>-ctl` never links live hardware drivers or daemon listeners;
  `<project>-controller` never compiles simulation harnesses.
- **Disjoint role features:** environment capabilities (`live-io`, `sim`) are mutually exclusive
  and built/linted in **separate Cargo invocations** so Cargo feature unification never activates
  simulation code inside a live control binary.
- **Minimal additive features:** set `default-features = false` on every dependency with an
  explicit minimal feature list. Features are strictly additive and never change the meaning of
  existing code. `#[cfg(feature = ...)]` appears only in `bins/*` and adapter selection — never
  in `core`, `ports`, or `engines`.
- **Powerset verification:** `cargo hack --feature-powerset` runs nightly across all libraries.
  `workspace-hack` crates are forbidden.

---

## 2. Modules, Files and Naming Grammar

### 2.1 The one module convention

- **Rust 2018+ hierarchy:** a module is `src/x.rs`; its children live in `src/x/<child>.rs`.
- **`mod.rs` is banned in production source:** `src/**/mod.rs` is forbidden, with **one**
  exception: a multi-file unit-test tree at `src/**/tests/mod.rs` (and `<crate>/tests/<dir>/mod.rs`
  for integration-test helpers, since Cargo compiles top-level `tests/*.rs` files as separate
  test binaries).
- **No ambiguous roots:** `x.rs` and `x/mod.rs` never coexist. A standalone `src/tests.rs` is
  forbidden (§12.1).

### 2.2 Thin module roots and bounded depth

- **Thin roots:** `lib.rs`, `main.rs`, and any parent `x.rs` owning an `x/` folder contain only
  `//!` docs, `mod` declarations, and deliberate facade `pub use` exports — **<= 100 lines**
  (`main.rs` **<= 50 lines**). Implementation logic lives exclusively in leaf files.
- **Maximum depth:** directory nesting below `<crate>/src/` is at most **3 levels**. Needing a
  fourth level means a crate boundary or domain noun is misnamed.

### 2.3 Directory ceilings

- **12-entry cap:** every directory under `src/`, `tests/`, `fixtures/`, and `docs/` holds at
  most **12 entries** (the flat `crates/` and `docs/adr/` directories are exempt).
- **Path-qualified uniqueness:** repeated directory names are valid only when their parent path
  disambiguates them immediately (`adapter-can/src/frame` vs `adapter-tcp/src/frame`).

### 2.4 Formal naming grammar and lexical symmetry

- **Banned weasel and vague OOP words (`arch-gate` enforced):** the tokens `util`, `utils`,
  `helper`, `helpers`, `common`, `shared`, `misc`, `base`, `manager`, `handler`, `processor`,
  `service`, `data`, `info`, `obj`, `val`, `tmp`, `temp`, `new2`, and `v2` are **forbidden** in
  crate, directory, file, module, trait, type, and variable names. Name every item for the exact
  domain invariant, physical role, or transformation it owns (`AdmissionGate`, `WatchdogLease`,
  `CanFrameCodec`, `reconcile.rs` — never `OrderManager` or `DataProcessor`).
- **Ubiquitous single-word glossary:** every domain concept defined in `docs/glossary.md` uses
  **one exact word** across Rust types, variables, SQL columns, wire JSON keys, CLI flags, and
  metrics. Ad-hoc abbreviations (`cfg`/`conf`, `ctx`, `msg`, `tx`/`txn`, `src`/`dst`, `idx`,
  `cnt`, `sz`) are forbidden (`config`, `context`, `message`, `transaction`, `source`/`target`,
  `index`, `count`, `size_bytes`; primitive loop counters `i`/`j` in tight math slices are the
  sole exception).
- **Singular versus plural grammar:**
  - Files, structs, enums, traits, and type aliases are **always singular** (`error.rs`,
    `command.rs`, `policy.rs`, `enum FaultKind`).
  - Directories grouping multiple distinct domain siblings and collection variables/fields are
    **always plural** (`policies/`, `pending_commands`, `active_leases`).
  - Action-only leaf modules use an imperative singular verb (`reconcile.rs`, `verify.rs`).
- **Lexical and character-length symmetry:** pair opposite operations and counterparts with
  symmetric vocabulary and aligned character length where natural: `source` / `target` (6/6),
  `encode` / `decode` (6/6), `admit` / `abort`, `arm` / `disarm`, `acquire` / `release`,
  `persist` / `recover`, `min` / `max`.
- **Big-endian unit and qualifier suffixes:** place primary noun first, unit second, and bound
  or statistic last (`latency_us_p99`, `latency_us_max`, `timeout_ms_min`, `pressure_kpa_limit`,
  `batch_count_max`, `frame_bytes_len`). Related identifiers sort and align into scannable
  columns, making unit mismatches visually obvious.
- **Acronym casing:** follow standard Rust UpperCamelCase for acronyms in types (`CanFrame`,
  `HsmKeyId`, `UtcTimestamp`, `Crc32Digest` — never `CANFrame` or `HSMKeyID`).
- **Top-down file reading order:** every `.rs` file is ordered strictly top-down:
  (1) `//!` module purpose and invariants, (2) `use` imports (§2.6), (3) constants and
  `const { assert!(...) }` checks, (4) primary public types (fields before constructors/methods),
  (5) inherent `impl`s then trait `impl`s, (6) private helper types and pure leaf functions,
  (7) `#[cfg(test)] mod tests`.

### 2.5 Where code belongs

| Artifact | Mandatory Home |
| :--- | :--- |
| Zero-dep domain types, units, money, math, pure state transitions | `crates/<project>-core` (`L0`) |
| Synchronous port traits (clock, store, bus, crypto, watchdog) | `crates/<project>-ports` (`L1`) |
| Wire/DB DTOs (`codec.rs`), drivers, TLS, SQL, hardware-bus I/O | `crates/<project>-adapter-*` (`L2a`) |
| Deterministic `step()` kernels, durability ordering, interlocks | `crates/<project>-engine-*` (`L2b`) |
| CLI AST, config load, telemetry init, runtime bridge, exit codes | `bins/<project>-*` (`L3`) |
| Hand-written fakes, port contract suites, deterministic simulator | `crates/test-support` (dev-only) |
| Build, lint, `arch-gate`, deterministic seed replay, verification | `xtask` (dev-only) |

Cross-cutting helpers have **one** owner module. Duplication is permitted only across two
symmetric call sites marked `// Keep in sync with <path>`; the third site requires extraction.

### 2.6 Imports and single public path

- **Import grouping:** `core`/`alloc`/`std`, external crates, workspace crates, `crate::`,
  `super::`, `self::`, separated by blank lines.
- **No glob imports:** wildcard `use foo::*` is forbidden in production code (`use super::*` is
  permitted strictly inside `#[cfg(test)]`; moving items into child submodules requires explicit
  imports in both child and test module).
- **Single canonical path per public item:** every `pub` item in a crate is reachable through
  **exactly one** public path. `prelude` modules, `pub use foo::*` glob re-exports, re-exporting
  third-party types as crate API, and backward-compatibility re-export aliases are forbidden.
  Deliberate facade exports from private/`pub(crate)` modules carry `#[doc(inline)]`.
- **Acyclic modules:** sibling module cycles (`a <-> b`) are forbidden; extract shared types to
  a lower module.

### 2.7 Visibility boundaries

- **Private by default:** escalate through `pub(super)` and `pub(crate)` before `pub`.
- **Encapsulated invariants:** domain types keep all fields private behind `new` / `try_new`
  constructors and getters without a `get_` prefix. Public fields exist only on crate-private
  adapter `codec.rs` DTOs.

### 2.8 Repository hygiene

- **Pristine tree:** zero build outputs, databases, logs, `.proptest-regressions`, crash dumps,
  or secrets in git.
- **Generated code:** built at compile time, never committed, unless an ADR mandates committing
  it in an isolated module guarded by a CI `--check` freshness test.
- **Hashed fixtures & typed config:** every file under `fixtures/` is listed in
  `fixtures/MANIFEST.sha256` and verified in CI. Configuration parses once at startup in
  `bins/*/src/config.rs` into strongly typed validated structs; stringly lookups and
  `std::env::var` outside `bins/*` are forbidden.

---

## 3. Size Budgets and Structural Limits

| Unit | Hard Ceiling | Target |
| :--- | :---: | :---: |
| Production lines per function | **80** | <= 50 |
| Binary `main.rs` lines | **50** | <= 35 |
| Thin module root (`lib.rs`, parent `x.rs`) | **100** | <= 60 |
| Production lines per leaf file | **500** | <= 350 |
| Inline `#[cfg(test)]` block inside a production file | **150** | <= 100 |
| Dedicated test file (`tests/*.rs`) | **800** | <= 600 |
| Source column width (`rustfmt.toml`) | **100** | <= 100 |
| Entries per directory (excluding `crates/` and `docs/adr/`) | **12** | <= 9 |
| Directory depth below `<crate>/src/` | **3** | <= 2 |
| Parameters per function (`clippy.toml`) | **5** | <= 3 |
| Cognitive complexity per function (`clippy.toml`) | **15** | <= 10 |
| Control-flow indentation depth | **3** | <= 2 |

- **Immutable gate constants:** ceilings are enforced simultaneously by `clippy.toml` and
  `arch-gate` (§13). Raising any ceiling to accommodate bloat is forbidden; decompose by domain
  responsibility instead.

---

## 4. Control Flow, Assertions, Types and Functions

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
  `if / else` trees that make both positive (valid) and negative (rejected) spaces explicit.
- **Deterministic collections & HashDoS boundary:** unordered `std::collections::HashMap` and
  `HashSet` (`RandomState`) are **forbidden in `L0 core` and `L2b engines`** — randomized
  iteration order breaks deterministic command emission, state hashing, and replay. Use
  `BTreeMap`, `BTreeSet`, sorted slices, or deterministic slot indices. At untrusted external
  ingress (`L2a adapters`), use `BTreeMap` or DoS-resistant keyed SipHash (never unseeded fast
  hashers exposed to attacker-controlled keys).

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
  before writing to storage or the wire and right after reading back; in both sender and
  receiver.
- **Atomic & compile-time assertions:** split compound checks (`assert!(a); assert!(b);`). Assert
  constant, buffer-size, and framing relationships at compile time via `const { assert!(...) }`.
- **Minimize variable scope:** declare bindings immediately before first use at the narrowest
  block scope to eliminate place-of-check to place-of-use (POCPOU) bugs.

### 4.3 Strong types and typestates

- **Parse, don't validate:** existence of a domain value proves validity. `new` exists only when
  every input combination is valid by type; otherwise provide `try_new` returning a typed error.
- **Zero primitive obsession:** wrap every ID, account, sequence number, physical SI quantity,
  monetary value, and key handle in a distinct newtype. Raw `String` identifiers in domain types
  are forbidden.
- **Typestate lifecycles:** encode hardware, session, and protocol state legality in type
  parameters (`Actuator<Disarmed> -> Actuator<Armed>`, `Channel<Unverified> -> Channel<Verified>`)
  so illegal call sequences fail compilation.
- **Algebraic data modeling:** ban boolean parameters (`fn actuate(cmd, true)`) and string mode
  tags in favor of descriptive enums; replace co-dependent `Option` fields with sum types; mark
  cross-crate enums and config structs `#[non_exhaustive]`.
- **Explicit call-site options:** pass explicit option structs at call sites rather than relying
  on hidden defaults.
- **Canonical derive & conversion rules:**
  - Derive order: `Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default`.
  - Public types implement `Debug` (redacted if sensitive, §18); user/operator-facing domain
    types implement `Display`.
  - `as_` = borrowed view, `to_` = allocating/computed transform, `into_` = owning conversion.
    Fallible conversions implement `TryFrom`, never panicking `From`.
- **Total external status mapping:** map external wire/hardware status codes one-by-one without
  catch-all wildcards collapsing unknown values into valid domain states. Unknown codes map to
  `Unknown`/`Ambiguous` with one unit test per documented code.

### 4.4 Functions, traits and macros

- **Inverse-hourglass functions:** <= 5 parameters (use a typed command struct or validated
  `.build() -> Result<T, E>` builder beyond 5), narrow return type, guard clauses first, <= 3
  nesting levels, zero `&mut` out-parameters, `&self` unless mutation is required, and
  `#[must_use]` on pure functions, builders, capability tokens, and guards.
- **Trait discipline:** single-purpose traits; seal public traits (`private::Sealed`) whenever
  external impls could violate invariants; ban silent no-op default methods; pair every `L1 port`
  trait with a hand-written fake and shared contract test suite in `crates/test-support`.
- **Async trait rule:** `L1 ports` and `L2b engines` contain zero `async fn` and zero `Future`
  types (§1.1). Inside `L2a adapters`, prefer concrete types over generics and static generics
  (`fn f(&self, ...) -> impl Future<Output = T> + Send`) over `dyn`; add `+ 'static` only when
  spawning the future itself, and use `Pin<Box<dyn Future<Output = T> + Send + '_>>` solely for
  heterogeneous adapter collections.
- **Macros as last resort:** procedural macros are banned in `core`, `ports`, and `engines`
  (§1.1). Use small hygienic `macro_rules!` only when generics and traits cannot eliminate
  repetitive boilerplate; macros never hide control-flow exits or generate undocumented `pub`
  items.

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
  `trybuild` compile-fail tests prove unpermitted calls and double-spends fail to compile.
- **Fail-safe boot and triple-proof actuation:** systems boot into `Disarmed` / `Safe`. Moving
  capital or energizing hardware requires three simultaneous proofs: (1) an active monotonic
  watchdog lease, (2) a clear safety interlock, and (3) a value-consumed capability permit.
- **Fault-containment zones & graded degradation:** controllers isolate blast radii across four
  explicit modes: `Nominal -> Degraded -> SafeHold -> EmergencyHalt`. Faults in non-essential
  subsystems (telemetry sinks, reporting, or an isolated peer/entity) shed non-critical load,
  block new risk, and stabilize active actuators or positions — **never** crashing or halting the
  primary control loop or healthy peers.
- **OS-enforced local authority:** file locks, domain sockets, and device handles reside in
  owner-only (`0700`) directories verified at startup.
- **Cryptographically bound confirmations:** high-consequence manual actions bind to a single-use
  nonce, a monotonic expiry, and a domain-separated SHA-256 digest of exact parameters (target,
  action, limits). Pending nonces live in a fixed-capacity memory table; consumed nonces persist
  durably before execution.
- **Pure deny-by-default policy:** policy functions are pure, deterministic, deny by default,
  record the exact matched rule ID for every decision, and allow **zero remote policy bypasses**.
- **Mandatory idempotency:** every mutating command carries an explicit idempotency key; repeats
  return the stored outcome without re-executing side effects.

---

## 6. Errors

- **Single taxonomy in `src/error.rs`:** every fallible crate defines its error taxonomy in
  `src/error.rs`, exposing an opaque `pub struct Error` with `.kind() -> ErrorKind`, structured
  context accessors, and preserved `source()` chains. `L0 core`, `L1 ports`, and `L2b engines`
  implement `Display` and `core::error::Error` directly without proc-macros; `L2a adapters` may
  use `thiserror`. `anyhow` is forbidden everywhere except top-level `bins/*/src/main.rs` glue,
  where it maps immediately into the binary's typed output and exit-code contract.
- **Structured fields & 3-part diagnostics:** errors carry typed domain fields (IDs, limits,
  codes) and render actionable diagnostics (**what failed**, **which invariant/rule failed**, and
  **how to remediate**). `Result<_, String>` and re-parsing `.to_string()` are forbidden. Every
  fallible `pub` function documents `# Errors`; every `assert!`-guarded `pub` function documents
  `# Panics`.
- **Canonical `From` conversions:** propagate cross-layer errors via explicit `From` impls into
  contextual crate errors rather than ad-hoc string-formatting `.map_err` closures.
- **Closed external outcome table:** every adapter classifies external/hardware responses into
  `Auth | RateLimit | Transient | Permanent | Ambiguous` in `src/error.rs`, tested against every
  documented code. Unrecognized codes log redacted context and classify as `Ambiguous` — never
  success or permanent rejection.
- **Undecodable `2xx`/ACK is `Ambiguous`:** an acknowledgment whose body fails decoding or
  integrity verification classifies as `Ambiguous`, never `Rejected`.
- **Zero blind mutation retries:** mutating requests never auto-retry on timeout or `Ambiguous`;
  reconcile authoritative external state first (§8). Only idempotent reads retry with bounded
  backoff.
- **Unconditional ban on silent `Result` discards:** `let _ =`, `.ok()`, and
  `.unwrap_or_default()` on `Result` are **forbidden everywhere with zero comment loopholes**.
  Intentionally lossy paths (such as non-blocking telemetry emission) call an explicit named
  handler (`telemetry::emit_counting_drops(...)`) that matches the `Result` and increments a
  dropped-event metric counter.

---

## 7. Numerics, Money, Physical Units and Time

- **Explicit fixed-width integers:** domain, storage, and wire models use explicit widths
  (`u8`..`u128`, `i8`..`i128`). Architecture-dependent `usize`/`isize` is confined strictly to
  in-memory slice indexing.
- **Checked arithmetic everywhere:** with `arithmetic_side_effects = "deny"` (§13), all numeric
  operations use explicit checked or domain-specified methods (`checked_add`, `checked_sub`,
  `checked_mul`, `checked_div`), returning typed errors on overflow or zero divisor.
- **Distinct `Index`, `Count`, and `SizeBytes`:** never mix 0-based indices, 1-based counts, and
  byte lengths without explicit checked conversions (`index -> count` adds `1`; `count ->
  size_bytes` multiplies by element byte stride).
- **Exact decimal money & explicit rounding:** represent financial quantities as exact fixed-scale
  minor units or checked decimals paired with currency (`Money { amount, currency }`). `f32`/`f64`
  is forbidden in accounting, pricing, risk, or interlock predicates. Declare rounding mode
  explicitly per rule (midpoint-away-from-zero for statutory tax/fees, conservative ceiling for
  risk/margin/safety clearance, floor for executable lot/actuation sizing) and use explicit
  `div_ceil`, checked exact division, or floor division.
- **Dimensional SI physical units:** wrap physical quantities in unit-bearing newtypes
  (`Micrometers`, `Millimeters`, `Microseconds`, `Millivolts`, `Milliamps`, `NewtonMillimeters`,
  `MillidegreesCelsius`). Validate `is_finite()` and physical hardware bounds on raw sensor
  floats at adapter ingress before converting into fixed-point or bounded domain newtypes.
- **Ingress freshness & slew-rate plausibility:** external sensor, telemetry, and pricing feeds
  enforce **monotonic freshness** (`now_mono - sample_mono <= staleness_ms_max`) **and**
  physical/domain slew-rate plausibility (`|delta| / dt <= slew_rate_max`) prior to state entry.
  Stale or physically implausible samples reject into degraded/quarantine paths.
- **No silent `as` casts or unchecked `[]`:** use lossless `From` or checked `TryFrom`; use
  `.get(index)` on computed or external indices.
- **Deterministic injected time:** standardize on one datetime crate (confined to adapters/bins if
  external); store and transmit UTC exclusively; never apply calendar-month/day arithmetic to
  money, risk, or safety windows without an explicit day-count convention; read OS wall clock in
  **exactly one** adapter module and inject time via `L1` `Clock`. Drive all timeouts, leases,
  watchdogs, rate gates, and cutoffs from monotonic ticks — never wall clock or `sleep` loops.

---

## 8. Sans-IO State Machines, Watchdogs and Flight-Recorder Replay

Every lifecycle entity (command, actuation, transfer, mission task, lease, workflow) is an
explicit persisted state machine — never ad-hoc booleans or implicit async stack state:

```rust
/// Canonical L0 pure transition: zero deps, deterministic, synchronous, bounded effects.
pub fn transition(
    state: &LifecycleState,
    event: LifecycleEvent,
    now_mono_ns: MonotonicNanos,
) -> Result<(LifecycleState, BoundedEffects<Effect, MAX_EFFECTS>), TransitionError>;
```

- **Single-writer table:** every state names its sole writer component and truth source (local
  decision, external response, reconciliation). Two writers for one state is a defect.
- **Normative transition matrix:** `From | Event | Guard | Emitted Effect | To` is documented in
  `docs/invariants.md` and code, with >= 1 positive test per legal row and negative tests proving
  every illegal edge rejects.
- **Sealed terminal states:** terminal records emit zero further effects. Retrying business
  intent creates a new record linked via `supersedes_id` with a fresh identity.
- **First-class ambiguity:** `Ambiguous` / `Unknown` is an explicit persisted state resolved
  solely by reconciling the durable record against authoritative external queries — never guessed
  from volatile memory.
- **Generation gating vs external facts:** late internal events from older generations drop with
  an audit record. Authoritative external facts (fills, hardware confirmations, settlements)
  apply **exactly once** keyed by unique external ID enforced by storage constraints.
- **Post-persistence immutability & persist-before-effect:** identity, target, direction, scope,
  and requested magnitude never mutate after creation. Every state transition commits and audits
  durably *before* dispatching the corresponding network or hardware command.
- **Mandatory cold-start reconciliation:** on startup, engines reconcile every `Ambiguous` and
  persisted-but-undispatched record to closure before admitting new commands.
- **Dead-man monotonic watchdog:** active engines renew a bounded monotonic watchdog lease only
  after passing per-tick invariant checks. Lease expiry, tamper mismatch, or invariant panic
  drops hardware/execution immediately into deterministic `SafeHold` / `EmergencyHalt`.
- **Granular quarantine vs global halt:** per-entity quarantine blocks (cleared only by
  reconciliation) are isolated from system-wide emergency halts.
- **Flight-recorder bit-exact replay:** engines journal every sequenced inbound event and
  monotonic timestamp so `bins/<project>-replay` can replay any production session, near-miss, or
  incident offline **bit-for-bit**, asserting identical state digests and emitted effects.

---

## 9. Persistence and Storage Durability

- **Durable intent before external effect:** commit and `fsync` the justifying record before
  energizing hardware or transmitting a mutating external request.
- **Short, non-suspending write transactions:** enforce single-writer or strict immediate/
  serializable write isolation per partition (`BEGIN IMMEDIATE` in SQLite, serializable/advisory-
  locked tx in Postgres, exclusive append lock in embedded journals). Never hold a transaction
  across network I/O, IPC waits, or suspension points.
- **Exclusive schema ownership:** each engine owns its tables or keyspaces; cross-component reads
  and writes occur strictly through typed Rust APIs.
- **Constraint-enforced idempotency:** unique constraints guard `command_id`, `external_fact_id`,
  `idempotency_key`, and `consumed_nonce`.
- **Storage-enforced append-only history:** ledgers, external facts, audit chains, flight-
  recorder journals, and state transitions forbid mutation at the storage engine layer (`BEFORE
  UPDATE` / `BEFORE DELETE` abort triggers in SQL, or sealed CRC32C/SHA-256 segments in append
  journals).
- **Pair-asserted canonical encodings:** store UUIDs as canonical lowercase strings or 16-byte
  big-endian arrays, enums as `snake_case`, money as exact decimal string + currency code,
  physical quantities as fixed-width integers in named SI base units, and structured payloads as
  canonical bytes paired with a SHA-256 digest column verified on both write and read.
- **Test-verified durability settings:** every connection configures and **asserts in a test**
  its durability settings (`WAL` + `synchronous=FULL` + `foreign_keys=ON` + `busy_timeout` in
  SQLite; `synchronous_commit=on` in Postgres; file + parent-directory `fsync` in journals).
- **Forward-only checksummed migrations:** numbered, transactional, SHA-256 checksummed, and
  CI-tested against `N - 1` fixtures via `bins/<project>-migrate`. Downgrades use verified
  snapshot restores, never reverse migrations.
- **Verified snapshots & crash proof:** backups use native consistent snapshot APIs (never raw
  `cp` on live files) and pass automated restore verification. Crash safety is proven by
  `kill -9` injection across every persistence boundary (§12.5).

---

## 10. Wire Protocols, Framing and Cryptographic Canonicalization

### 10.1 Serialization

- **Strict adapter DTOs:** `serde` models live in `L2a adapter-*/src/codec.rs` with explicit
  `rename_all`, `deny_unknown_fields` on all config and control planes, explicit schema version
  fields, and zero `f32`/`f64` fields for money or control setpoints.
- **Golden round-trip & rejection vectors:** every wire and persisted DTO has SHA-256-manifested
  golden vectors in `fixtures/` testing round-trip fidelity and unknown/malformed field rejection.

### 10.2 Framed protocols, endianness and peer authority

- **Bounded framing & explicit endianness:** frames follow `version || u32_be_len || payload`
  (plus MAC/CRC32C), enforce `frame_bytes_max` *before* buffer slice access, verify integrity
  *before* field parsing, process one request/response per frame in deterministic order, and
  reject truncated frames or trailing bytes. Every multi-byte integer declares endianness
  explicitly (`from_be_bytes`/`to_be_bytes` or `from_le_bytes`/`to_le_bytes`); host-endian binary
  serialization is forbidden.
- **Depth- and byte-bounded decoders:** structured decoders cap both total bytes and nesting
  depth.
- **Monotonic relative deadlines:** requests carry `ttl_ms` relative to ingress monotonic time —
  never wall-clock deadlines vulnerable to NTP/PTP steps.
- **Authenticated transport peer identity:** authority derives from OS/cryptographic transport
  identity (mTLS certificate, Unix `SO_PEERCRED`, HSM-signed token), never self-reported payload
  fields (`actor` is audit metadata only).
- **Exhaustive authority matrix & actionable errors:** `Role x MessageType -> Allow/Deny` is
  table-tested over every role and message type. Rejections never return success envelopes and
  always carry typed error kind, message, and remediation.
- **Single-version fail-closed:** version mismatches reject immediately with a typed diagnostic.

### 10.3 Canonicalization and tamper-evident hash chains

- **Collision-free canonical bytes:** JSON digests use RFC 8785 (JCS) with exact decimals encoded
  as strings; binary digests use big-endian fixed-width integers and `u32` big-endian length
  prefixes on variable fields.
- **Domain-separated SHA-256:** `SHA256("<project>/<purpose>/v1\0" || canonical_bytes)`.
- **Contiguous audit chains:** records chain from a documented genesis hash with contiguous
  in-transaction sequence numbers and a unique constraint on `prev_hash`, verified against golden
  vectors in `fixtures/`.
- **Startup tamper halt:** startup verifies audit-chain prefix inclusion and digest continuity;
  any mismatch triggers an immediate **tamper halt and operator page** — never silent repair.

---

## 11. Memory Planes, Paced Batching and Edge Concurrency

### 11.1 Two-plane memory discipline

- **Zero-alloc Data / Decision Plane (`L0 core` and `L2b engines`):** pre-allocate arenas, slabs,
  ring buffers, and stack-backed fixed-capacity buffers (`BoundedVec` / fixed arrays) at startup.
  **Hot-path `step()` and `transition()` calls perform zero dynamic heap allocations**, proven by
  a counting-allocator test gate (`assert_zero_alloc`).
- **Bounded Control / Adapter Plane (`L2a adapters`, startup, cold diagnostics):** heap
  allocations must pre-size via `with_capacity(bound)` under hard ingress caps, reuse scratch
  buffers across frames, and store immutable heap sequences as `Box<[T]>` / `Box<str>`. Use a
  vetted deterministic allocator (e.g., `mimalloc` or system allocator benchmarked under load) at
  the binary root when justified by latency profiles.
- **Zero lazy `.clone()` and zero buffer bleed:** pass borrowed views (`&str`, `&[T]`) on read
  paths. Zeroize/clear reused I/O buffers before reuse so residual bytes never bleed across
  frames or security contexts.

### 11.2 Single-owner state and paced batching

- **No `Arc<Mutex<T>>` state soup:** shared mutable domain/engine state behind `Arc<Mutex<_>>` or
  `Arc<RwLock<_>>` is forbidden. Every mutable state graph has **one owning thread or engine
  loop**, fed sequentially over bounded channels with documented capacities (`unbounded_channel`
  is forbidden).
- **Run at your own pace:** engines drain inbound queues in bounded batches (`batch_count_max`)
  at their own deterministic cadence, amortizing storage flushes and preventing external packet
  storms from dictating unbounded reactive execution.
- **Priority control lanes:** emergency halt, watchdog, and health channels are polled **before**
  normal data-plane traffic (`biased;` / priority ring drain) so traffic spikes never starve
  safety interlocks.

### 11.3 Edge async, ARM64 atomics and process lifecycle

- **Async strictly at the edge:** async runtimes (Tokio) exist solely in `L2a adapters` and `L3
  bins/*` to multiplex external sockets/devices into bounded channels driving synchronous
  `L2b engines`.
- **Release-mode worker blocking guard:** blocking syscalls, disk I/O, and CPU spins on async
  workers are forbidden and caught in release builds via a thread-local flag set in
  `on_thread_start` (never `Handle::try_current()`, which returns `Ok` inside `spawn_blocking`).
- **Lock, ARM64 atomic, and cancellation safety:** synchronous locks are never held across
  `.await` (`clippy::await_holding_lock = "deny"`), and any adapter lock hierarchy is documented
  and acyclic. `Ordering::Relaxed` is **forbidden** except on passive monotonic telemetry
  counters that never gate control flow or memory visibility; synchronization atomics require
  `Ordering::SeqCst` or documented `Acquire`/`Release` pairs naming the guarded invariant. Every
  `select!` arm is cancel-safe, and every I/O operation and shutdown phase has a monotonic
  timeout.
- **Structured concurrency & phased fail-safe shutdown:** every spawned thread/task is named,
  owned in a supervisor handle/`JoinSet`, and joined cleanly through
  `Running -> DrainingCriticalOnly -> SafeDisarmAndFlush -> HardStop` within supervisor budget.
- **Release panic abort:** `[profile.release]` sets `panic = "abort"` and
  `overflow-checks = true`, paired with supervisor restart rate-limits against poison-input crash
  loops.

---

## 12. Verification, Deterministic Simulation and Formal Proofs

### 12.1 Test placement

| Verification Kind | Mandatory Location |
| :--- | :--- |
| Focused private-invariant unit tests | Inline `#[cfg(test)] mod tests` (<= 150 lines) |
| Exhaustive unit suites, transition matrices, proptests | `src/<module>/tests/` |
| Public crate-API integration tests | `<crate>/tests/` |
| Deterministic Simulator (DST) & port contract suites | `crates/test-support` + engine tests |
| Subprocess `kill -9` crash matrix & CLI UX contract tests | `bins/<role>/tests/` (1 file/noun) |
| Parser and frame-codec fuzz harnesses & corpora | Workspace `fuzz/` crate |

- Standalone `src/tests.rs` files are forbidden. Every test owns an isolated RAII `TempDir` by
  value (never `.keep()`, never mutating repository paths).

### 12.2 Naming, assertions and zero-flake law

- **Sentence naming:** `subject_condition_expected`, covering both positive valid space and
  negative boundary/rejection space.
- **Contract assertions:** one behavior per test; assert on exact typed error variants, fields,
  state digests, and emitted commands — never display strings, log prose, or task scheduling
  order.
- **Eliminate defective tests:** delete or rewrite any test that cannot fail (tautological),
  asserts mock call counts instead of state properties, sleeps or reads wall time, pins buggy
  behavior, repeats identical inputs, copies production logic instead of using an independent
  oracle, or carries `#[ignore]` outside the `contract` lane.
- **Zero-flake intolerance:** flaky tests are never quarantined, ignored, or retried — any
  nondeterminism blocks merge until eliminated at its root seam.

### 12.3 Deterministic Simulation Testing (DST)

- `crates/test-support` implements a single-threaded seeded **Deterministic Simulator** driving
  `L2b engines` across simulated `L1 ports` (virtual monotonic clock, fault-injecting store,
  dropping/reordering/duplicating bus, simulated hardware faults).
- `ci` runs >= 256 seeds and `nightly` runs >= 10,000 seeds, asserting conservation laws,
  interlock safety, idempotency, flight-recorder replay bit-identity, and crash recovery after
  every step. Every failing seed prints a single-command reproducer (`cargo xtask replay --seed
  <hex>`) and becomes a permanent regression test.

### 12.4 Property testing and bounded model checking (`kani`)

- **Property tests (`proptest`):** `failure_persistence` disabled (shrunk counterexamples become
  named unit tests); boundary-biased generators (`0`, `1`, `MAX - 1`, `MAX`, expired TTLs, slew
  spikes); stateful command sequences checked against an independent reference oracle (>= 256
  `ci` cases, >= 1,024 `nightly` cases).
- **Formal proofs (`kani`):** `L0 core` checked arithmetic, monetary/unit rounding, index/stride
  conversions, and safety-interlock predicates carry `#[kani::proof]` harnesses run in `nightly`
  to mathematically prove absence of panic, overflow, or invariant breach within domain bounds.

### 12.5 Fuzzing and OS fault injection

- **Production-entrypoint fuzzing:** every external decoder/parser (JSON, binary frames, config,
  hardware packets, CLI args) has a `cargo-fuzz` target invoking the real production parser with
  non-zero iteration budgets in `ci` and sustained runs in `nightly`.
- **Subprocess `kill -9` crash matrix:** tests spawn real compiled binaries, issue `SIGKILL` at
  every persistence and actuation boundary, restart cold, verify startup reconciliation (§8), and
  assert zero corruption and exactly-once external effect semantics across timeouts, `5xx`,
  `429`, truncated frames, duplicate/out-of-order deliveries, clock jumps, and `ENOSPC`.

### 12.6 Fakes, external probes, coverage and mutation

- **Contract-verified fakes:** hand-written fakes in `crates/test-support` pass the exact same
  port contract suite as real `L2a` adapters. Mocking libraries and test-only branches in
  production code are forbidden.
- **Scheduled external contract probes:** `#[ignore = "contract-lane"]` probes run read-only on
  schedule, page on failure, never skip silently, and allow mutating probes solely on explicit
  operator trigger with micro-caps and immediate teardown.
- **Ratcheting coverage & zero surviving mutants:** per-crate line/branch coverage floors rise
  monotonically without `--ignore-run-fail`. `cargo-mutants` runs on PR diffs (`ci`) and full
  crates (`nightly`); surviving mutants are killed by stronger tests (or annotated with
  `#[mutants::skip]` + mathematical equivalence proof).

---

## 13. Lints, Formatting, `xtask` and Architecture Gates

- **Enforcement hierarchy:** compile-time types and typestates first, compiler/Clippy lints
  second, executable `arch-gate` tests third, code review last.
- **Pinned toolchain & formatting:** `rust-toolchain.toml` pins the exact compiler release.
  `rustfmt.toml` enforces 4-space indentation, `max_width = 100`, and `edition = "2024"` via
  `cargo fmt --check`.
- **Sole automation binary:** `cargo xtask` is the **only** automation runner (`quick`, `ci`,
  `nightly`, `contract`, `release`, `replay`). Makefiles and `.sh` scripts are forbidden. Clippy
  runs per binary with `-D warnings` (never `--workspace` across disjoint feature sets).
- **Compiler-verified workspace lint, profile, and `clippy.toml` baseline:**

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

[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
overflow-checks = true                    # Capital/hardware safety: overflow never wraps

# clippy.toml — enforces §3 ceilings and descriptive test .expect("reason") at compile time
# allow-unwrap-in-tests = false
# allow-expect-in-tests = true
# allow-dbg-in-tests = false
# cognitive-complexity-threshold = 15
# too-many-lines-threshold = 80
# too-many-arguments-threshold = 5
```

- **Zero dead-code or deprecation attributes:** `#[expect(lint, reason = "...")]` is the sole
  permitted lint override (auto-failing when stale). `#[allow]` (outside untouched generated-code
  modules), `#[expect(dead_code)]`, and `#[deprecated]` are forbidden everywhere.

### 13.1 Executable `arch-gate` specification

`xtask` / `arch-gate` parses `Cargo.toml` metadata, filesystem trees, and Rust ASTs, emitting
3-part diagnostics (location, violated `§X.Y` rule, exact remediation) on failure:

1. **Closed-world tree & crate anatomy:** enforces the closed root file/directory whitelist,
   crate naming grammar, mandatory layer skeleton files (`error.rs`, adapter `codec.rs`, engine
   `step.rs`/`interlock.rs`, binary `main.rs`/`cli.rs`/`output.rs`), orphan-library absence, and
   `fixtures/MANIFEST.sha256` integrity (§1.2).
2. **Diamond DAG, zero-dep `L0` & proc-macro isolation:** proves `L0 core` has zero external
   dependencies, `L1 ports` and `L2b engines` have zero proc-macro/async/I/O crates, zero edges
   exist between `*-adapter-*` and `*-engine-*` crates, and `L0`/`L1`/`L2b` leak zero third-party
   types (§1.1).
3. **Determinism & naming grammar:** bans `std::collections::{HashMap, HashSet}` and wall-clock
   APIs in `L0 core` and `L2b engines`; bans `src/**/mod.rs` (outside `tests/mod.rs`),
   `src/tests.rs`, `prelude` modules, `pub use *`, and all §2.4 weasel/OOP words; enforces §3
   file, root, `main.rs`, test, depth, and 12-entry directory ceilings.
4. **Forbidden constructs:** bans `unsafe`, `#[deprecated]`, direct/mutual recursion in
   production modules, `unbounded_channel`, `Arc<Mutex<...>>`/`Arc<RwLock<...>>` in `core` and
   `engines`, control-flow `Ordering::Relaxed`, shell-interpolated `sh -c`, silent `Result`
   discards (`let _ =` / `.ok()`), `println!`/`eprintln!` outside `bins/*/src/output.rs`,
   `std::env::var` outside `bins/*`, `.proptest-regressions`, and historical meta-comments.
5. **Live-needle self-tests:** every `arch-gate` detector is verified by a unit test feeding a
   synthetic violation fixture to prove the rule still fires after refactors.

### 13.2 Non-bypassable hermetic CI lanes

`--ignore-run-fail` and automatic retries are forbidden. `quick` and `ci` run **100% offline**:

| Lane | Trigger | Mandatory Checks |
| :--- | :--- | :--- |
| `quick` | Inner loop (<= 10s) | `fmt --check`, per-binary `clippy -D warnings`, `arch-gate`, targeted `nextest` |
| `ci` | Every PR / merge | Full per-binary `clippy -D warnings`, `nextest`, `arch-gate` + live-needle self-tests, `trybuild` capability/typestate proofs, DST (>= 256 seeds) + flight-recorder replay bit-identity, `assert_zero_alloc` hot-path gates, Miri on `L0 core` & `L2b engines`, `kill -9` crash matrix, CLI `--output json` & `--dry-run` contract tests, `fixtures/MANIFEST.sha256` & golden vectors, `cargo-public-api`, diff `cargo-mutants`, coverage floors, fuzz smoke, docs & glossary gate, `cargo-deny`, `cargo-machete` |
| `nightly` | Scheduled nightly | Full `cargo-mutants`, `kani` formal proofs on `L0 core`, DST (>= 10,000 seeds), sustained `cargo-fuzz`, Loom adapter concurrency models, `cargo hack --feature-powerset`, instruction-count & latency budget benchmarks, `cargo-udeps`, `cargo-audit`, `cargo-geiger` |
| `contract` | Scheduled / operator | Read-only external system/hardware contract probes |
| `release` | Signed tag | Full `ci` + `nightly`, reproducible `--locked` build, restore drill check, signed artifacts & SBOM |

---

## 14. Documentation and Ubiquitous Glossary

- **`docs/glossary.md` authority:** defines every domain noun, unit, state name, and role once;
  code, schemas, CLI flags, and docs use that exact spelling without synonyms.
- **Module headers (`//!`) & item docs (`///`):** every module header states responsibility,
  invariants, and *why* the boundary exists. Every `pub` item begins with a ~15-word summary line
  plus `# Errors` and `# Panics` sections where applicable, and `#[doc(inline)]` on deliberate
  facade re-exports.
- **Timeless prose comments:** full sentences explaining *why* and physical/financial invariants
  — never restating syntax, never commented-out code, and never historical refactoring notes or
  rule citations (`// Moved from utils`, `// Phase 2`, `// Per §4.1`).
- **Tracked `TODO(#123)` & unit constants:** bare `TODO`s and magic numbers are forbidden.
- **Reachability gate:** every crate has a `README.md`; every document under `docs/` is reachable
  from `docs/index.md` with CI-verified relative links and updates atomically with code changes.

---

## 15. Dependencies and Supply Chain

Decision hierarchy: **`core`/`std` -> workspace crate -> vetted minimal crate -> small,
exhaustively tested domain code** (`L0 core` stops at `core`/`std`, §1.1).

- **Never hand-roll:** cryptography, TLS, untrusted format parsers, storage engines, compression,
  memory allocators, or low-level lock-free concurrency primitives.
- **Always hand-roll (with exhaustive tests):** domain types, state machines, safety interlocks,
  monetary/physical formulas, digest domain tags, and authorization policies.
- **Zero-compromise admission bar:** every direct dependency requires an ADR for foundational
  crates, active upstream maintenance (zero unmaintained-crate waivers), permissive OSI license,
  `default-features = false` with minimal features, zero advisories, pinned MSRV compatibility,
  **zero duplicate crate versions in `Cargo.lock` (`multiple-versions = "deny"` in `deny.toml`)**,
  and zero unjustified C/`-sys` build scripts.
- **Absolute zero workspace `unsafe`:** `#![forbid(unsafe_code)]` holds across every workspace
  crate without exception. Required OS/hardware FFI lives in an external, standalone wrapper
  repository audited via `cargo-geiger`, Miri/ASan, and an ADR before admission.
- **Locked reproducible builds & banned crates:** enforce `--locked` everywhere and pin CI
  actions by full commit SHA; run `cargo-deny`, `cargo-audit`, `cargo-machete`, `cargo-udeps`,
  and `cargo-geiger`. Ban `openssl`, `native-tls` (use `rustls`), `serde_yaml`, `lazy_static`
  (use `LazyLock`), unpinned git deps, and external path deps.

---

## 16. Performance and Mechanical Sympathy

- **Design-time resource budgets:** sketch bandwidth and latency across **network -> disk ->
  memory -> CPU** (weighted by frequency) in `docs/architecture.md` before implementation.
- **Contiguous batching & register-friendly loops:** amortize syscalls, `fsync`s, and cache
  misses via bounded batch processing over flat contiguous slices/arrays rather than pointer-
  chasing heap nodes. Extract hot compute loops into standalone pure functions over slices and
  primitives so register allocation is transparent.
- **Deterministic performance gates:** enforce `assert_zero_alloc` on hot paths, deterministic
  instruction-count benchmarks in CI against committed baselines, and executable p50/p99/max
  latency budget assertions.

---

## 17. Clean-Cut Evolution (Zero Legacy Baggage)

- **Zero compatibility shims at any version:** `#[deprecated]`, type aliases to old names,
  adapter wrappers preserving superseded APIs, dead feature flags, and dual V1/V2 runtime code
  paths are **forbidden both pre-1.0 and post-1.0**.
- **Atomic workspace cutovers:** when a cleaner model, name, or boundary is adopted, update every
  call site across the workspace in one atomic commit and delete the old shape completely. Track
  deliberate public surface changes with `cargo-public-api` and an ADR post-1.0.
- **Offline state migration:** persisted storage or journal format upgrades execute offline via
  `bins/<project>-migrate` against verified backups before starting the new binary — never by
  bloating live engines with multi-version branching logic.

---

## 18. Observability, Secrets and Side-Channel Hardening

- **Structured `stderr` logs, pure `stdout` data:** emit structured JSON telemetry to `stderr`;
  reserve `stdout` exclusively for primary CLI/IPC data contracts. Log each operational failure
  **once** at the handling boundary at the severity of its consequence.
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

## 19. Developer Experience (DX) and Operator CLI Experience

### 19.1 Zero-friction developer experience

- **Zero-setup 10-second clone-to-green:** a fresh `git clone` followed by `cargo xtask quick`
  succeeds completely offline with **zero** environment variables, **zero** container daemons,
  and **zero** manual bootstrap steps in **<= 10 seconds** incremental (and **<= 2 seconds** for
  `core`/`ports`/`engines` edits due to §1.1 proc-macro isolation).
- **3-part compiler-grade diagnostics:** every `arch-gate`, configuration, and CLI failure
  outputs: (1) exact file:line or key + offending value, (2) the violated invariant or
  `CONSTITUTION.md §X.Y` rule, and (3) the exact command or refactor step to fix it.
- **1-command deterministic reproducers:** every DST failure, property-test counterexample, fuzz
  crash, or flight-recorder halt prints a single copy-pasteable command (`cargo xtask replay
  --seed <hex>` or `--journal <path>`) reproducing the exact failure deterministically in < 1s.

### 19.2 Operator-grade CLI contract (`bins/<project>-ctl` & binary CLIs)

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
- **Unit-qualified long-form flags:** every numeric/time/size flag carries its unit in the flag
  name (`--timeout-ms`, `--limit-bytes`, `--max-batch-count` — never unitless `--timeout 500`).
  Scripts, runbooks, and tests use long-form flags exclusively.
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

## 20. Governance

- **Architecture Decision Records (ADRs):** cross-cutting architectural, protocol, authority,
  storage, or dependency decisions require `docs/adr/NNNN-<slug>.md` (status, date, context,
  decision, rejected alternatives, safety/performance impact, affected sections, owner sign-off)
  indexed in `docs/adr/index.md`.
- **Change classes:**

| Class | Scope | Mandatory Gate |
| :--- | :--- | :--- |
| Editorial | Docs clarity, glossary precision | `cargo xtask ci` docs/link gate + review |
| Code | Feature, clean-cut refactor, bug fix | Full `cargo xtask ci`; class-immunity closure for bugs |
| Configuration | Limits, endpoints, hardware calibration | Typed schema check, `--dry-run` diff, audit record, controlled restart |
| Architecture | Layer, crate, store, authority, protocol, dep | Approved ADR + `arch-gate` detector update + owner sign-off |
| Emergency | Active incident containment | Fail-safe halt/mitigation first; ADR + full tests within 24h or revert |

No change is both emergency and permanent.

- **Commit discipline:** Conventional Commits (`type(scope): imperative summary`) with
  self-contained commit bodies explaining *why* for `git blame`; one logical change per commit;
  **never mix structural refactoring with behavior changes**; linear history.
- **Definition of done:** workspace compiles warning-free; `cargo xtask ci` exits `0`; zero
  `#[allow]` or `#[deprecated]` attributes; new behavior fails its test when removed; docs,
  `docs/glossary.md`, and ADRs match code in the same commit.
- **Post-incident class immunity:** closing any bug or incident requires (1) a deterministic
  red-before-green regression test, (2) a full workspace sweep eliminating sibling instances, and
  (3) escalating prevention up the §13 enforcement hierarchy — encoding the invariant into a
  compile-time type/typestate, a lint, or a new self-tested `arch-gate` rule whenever
  structurally expressible — so that entire defect class can never compile again.
- **Operational cadence:** monthly reviewed dependency batch, monthly pinned-toolchain bump
  through `nightly`, quarterly architecture & `cargo-geiger` review, periodic snapshot-restore
  and emergency-halt drill.

---

## 21. Review Checklist

Every pull request review and codebase compliance audit evaluates all 22 questions. Any **"no"**
blocks merge or compliance sign-off:

1. **Gate evidence & zero waivers:** did `cargo xtask ci` exit `0` offline with zero warnings,
   zero `#[allow]`/`#[deprecated]` attributes, and zero debt/allowlist files?
2. **Design-before-code:** do `docs/glossary.md`, `docs/invariants.md`, fault-containment
   boundaries, state transition matrices, and resource budgets reflect the design?
3. **Closed-world anatomy:** do root files/directories and crate skeletons (`error.rs`, adapter
   `codec.rs`, engine `step.rs`/`interlock.rs`, binary `main.rs`/`cli.rs`/`output.rs`) match §1.2
   with zero stray scripts or orphan crates?
4. **Zero-dep `L0` & sibling Sans-IO DAG:** does `L0 core` have zero external dependencies, are
   `L0`/`L1`/`L2b` 100% synchronous and proc-macro-free (zero async, I/O, wall clock, leaked
   third-party types, or unordered `HashMap`/`HashSet`), and are `adapters` and `engines`
   completely isolated from one another?
5. **Single path & module layout:** is `src/**/mod.rs` absent (outside `tests/mod.rs`), and is
   every `pub` item reachable through one canonical path (no preludes, glob re-exports, or
   compatibility shims)?
6. **Formal naming grammar & ceilings:** are all §2.4 weasel/OOP words and ad-hoc abbreviations
   absent, do singular/plural rules and big-endian unit suffixes hold, and does every unit meet
   §3 ceilings (`fn <= 80`, `main.rs <= 50`, `root <= 100`, `file <= 500`, `dir <= 12`)?
7. **Bounded execution:** is recursion completely absent, and does every loop, queue, channel,
   cache, batch, and decoded collection enforce an explicit upper bound?
8. **Assertions & zero silent discards:** do operational failures return exhaustive typed
   `Result`s (zero `let _ =` / `.ok()` discards, zero `unwrap`/`expect` in production), while
   internal invariants use release-active pair `assert!` and `const { assert!(...) }`?
9. **Compile-time authority & graded interlocks:** are dangerous actions guarded by typestates,
   active monotonic watchdogs, and value-consumed capability permits (`trybuild`-proven), with
   blast-radius isolation (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`)?
10. **Exact numerics, SI units & feed plausibility:** are `f32`/`f64` and `usize` excluded from
    money, control predicates, storage, and wire models; is checked arithmetic used everywhere;
    are money, SI units, `Index`, `Count`, and `SizeBytes` strongly typed; and do feeds enforce
    freshness and slew-rate plausibility?
11. **State-machine rigor & bit-exact replay:** does every lifecycle state have one writer, a
    tested transition matrix (positive + negative edges), sealed terminals (`supersedes_id`),
    first-class `Ambiguous` recovery, persist-before-effect ordering, cold-start reconciliation,
    and bit-exact offline replayability in `<project>-replay`?
12. **Storage & tamper integrity:** are transactions short and non-suspending, append-only tables
    trigger/checksum-protected, durability settings test-verified, and explicit-endianness frames
    and domain-separated hash chains verified at startup?
13. **Two-plane memory & single-owner state:** are hot `core`/`engine` paths zero-allocation
    (`assert_zero_alloc`), free of `Arc<Mutex<T>>` state soup, and paced by bounded batch drains
    with priority halt lanes?
14. **Edge async & ARM64 atomic safety:** are async workers guarded against blocking in release
    mode, free of locks across `.await`, bounded by timeouts, cancel-safe in `select!`, free of
    control-flow `Ordering::Relaxed`, and wired into phased fail-safe shutdown?
15. **Zero `unsafe` & pristine supply chain:** is `#![forbid(unsafe_code)]` active workspace-wide,
    `--locked` enforced, `multiple-versions = "deny"` clean, and banned/unmaintained crates
    absent?
16. **Clean-cut evolution:** are compatibility shims, dead flags, and multi-version runtime
    branches completely absent (with state upgrades isolated to `bins/<project>-migrate`)?
17. **Zero-flake verification, DST & `kani`:** does every test fail when guarded behavior is
    removed, run deterministically without `sleep`, cover positive and negative space, and pass
    DST, `kani` core proofs, `cargo-mutants`, and `kill -9` crash recovery?
18. **Class-immunity bug closure:** for bug fixes, was the test proven red first, was the
    workspace swept for siblings, and was prevention escalated into a type, lint, or self-tested
    `arch-gate` rule?
19. **Side-channel, OS & secret hygiene:** are secrets zeroizing and absent from env vars/CLI
    args, MACs/tokens checked via `ConstantTimeEq`, paths jailed, `sh -c` absent, HashDoS
    prevented on ingress maps, and redaction canary-tested across all outputs and panics?
20. **DX & 3-part diagnostics:** does `cargo xtask quick` succeed offline from a clean clone in
    <= 10s incremental, do failures print 3-part diagnostics, and do DST/fuzz failures emit a
    1-command deterministic reproducer?
21. **Operator CLI contract:** do CLIs follow `<bin> <noun> <verb>`, support `--output text|json`
    on pure `stdout`, use unit-suffixed long flags, provide `--dry-run` on mutations, forbid
    interlock-bypassing `--force`, and answer `--help`/`--version` in < 50ms with zero I/O?
22. **Timeless docs & predictable placement:** do `//!` and `///` docs explain *why* without
    refactoring meta-comments, do all docs resolve from `docs/index.md`, and would a new engineer
    predict the exact crate, folder, and filename of every item without searching?
