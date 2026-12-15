# Rust Codebase Constitution

> **Status:** NORMATIVE · **Version:** 1.0 · **Owner:** repository owner
>
> The architecture and code-quality law for Rust codebases. Applied in full, it yields
> world-class architecture and world-class code quality. Every rule is mandatory: there are no
> SHOULD or MAY rules, and nothing in this document is optional. It is written to be cited in
> review and enforced by a gate, so the wrong thing is hard to write rather than merely
> discouraged.

## 0. Application

- Adoption is all-or-nothing. A project that adopts this document adopts every rule in it.
  Partial adoption is not adoption.
- A rule is never dropped because its reason seems not to apply. A project that cannot follow
  a rule does not adopt this document.
- A deviation is a defect. It is fixed in the code, or the constitution is amended by an ADR
  (§19) before the deviation exists.

## 1. Workspace and crate architecture

### 1.1 Layered dependency graph

The workspace is a directed acyclic graph of layers, from a pure core to composition roots:

```
L0  core        pure model: types, invariants, state machines. No I/O, no runtime, no clock.
L1  ports       traits and OS primitives: persistence, transport ports, clock, crypto.
L2  adapters    external integrations: HTTP/WS clients, databases, wire formats.
L3  engines     orchestration: state machines, risk, reconciliation, runtime loops.
L4  binaries    composition roots: one binary per deployment role.
```

A layered DAG makes the wrong dependency a **build failure, not a review comment**. A lower
layer never depends on a higher one, so the compiler enforces the architecture.

- The pure core depends on no other workspace crate, and contains no I/O, async runtime,
  network client, argument parser or wall-clock read.
- Adapters contain no business decisions (state machines, risk rules, reconciliation logic).
  They translate and transport; engines decide. Orchestration is never duplicated per adapter.
- Binaries are composition roots only: they wire layers and own process concerns (logging,
  signals, argument parsing). Business rules live below them.
- A crate that is depended on by nothing is a binary. A binary is never a dependency of a
  library.
- Cross-cutting helpers have exactly one owner crate. Two crates implementing the same helper
  is a defect.
- One authority per concern: exactly one component owns order admission, halt state, the lease,
  the status document, approval decisions and the audit append. No two components both
  throttle, both write, or both decide the same thing.
- The dependency direction is enforced twice: by a static architecture test and, where the
  boundary can be expressed as a type, by the compiler.

### 1.2 One crate per concern

- Crates split by **reason to change**, never by file count. A crate boundary is a compilation
  and ownership boundary: it exists when a component has its own lifecycle, dependencies or
  audience.
- Every crate is cohesive and named for its concern. A crate named `utils` is forbidden.
- The workspace is one repository: one shared toolchain pin, one lockfile, atomic refactors.

### 1.3 Binaries and feature isolation

- One binary per deployment role (server, CLI, worker). A mega-binary whose subcommands have
  different dependency sets is forbidden: a CLI never links a daemon's network stack, and a
  daemon never includes simulation code.
- Feature sets between binaries are **disjoint**: `live` in the daemon, `sim` in the research
  binary, neither in the CLI.
- Each binary is built and linted in a **separate cargo invocation**. Cargo unifies features
  across one invocation, which silently turns on `live` code in a `sim` build.
- `default-features = false` everywhere it matters, with the exact feature list declared.
- Features are additive and never change the meaning of existing code. A feature that changes
  runtime semantics is an architecture decision, not a convenience flag.
- `cfg(feature)` is confined to composition roots and adapter selection. It never appears in
  domain logic.
- `cargo hack --feature-powerset` runs on library crates nightly.
- A `workspace-hack` god crate is forbidden. Build-time remedy, when measured necessary, is a
  generated dev-only crate justified by `cargo build --timings`.

## 2. Modules, files and folders

### 2.1 The one module convention

- A module is `x.rs`; its children live in `x/`. `mod.rs` is banned, with exactly one
  exception: a test tree's root is `tests/mod.rs`, because a standalone `tests.rs` inside
  `src/` is forbidden (§12.1).
- `x.rs` and `x/` never both exist for the same module.
- The architecture gate enforces the convention: `x.rs` XOR `x/mod.rs`, and `mod.rs` only
  under a `tests/` directory.

### 2.2 Module roots are thin

- A module root contains declarations, re-exports and docs only, and is at most 200 lines.
- One concern per module: one reason to change.
- Modules are named for domain concepts (`orders`, `reconciliation`). Names for shape
  (`helpers`, `utils`, `common`, `misc`, `types`) are forbidden.
- Depth is bounded at three levels below a crate's `src/`. A concern that needs a fourth level
  is not named correctly.
- A module that grows sub-concerns or its own test tree becomes a directory with named
  children and a `tests/` child.
- A module root that grows past its ceiling is regrouped, never widened by raising the pin.

### 2.3 Directory ceilings

- A directory holds at most 8 entries. Oversized directories are pinned in a ratchet allowlist
  that shrinks only.
- A repeated directory name is allowed only when the path qualifies it (`runtime` in `common/`
  versus `engine/`). Two directories a reader cannot tell apart are renamed.

### 2.4 File naming

- `snake_case.rs`: singular for a type module (`order.rs`), plural for a collection
  (`orders/`), verb for an action (`flatten.rs`).
- A file named after a type contains that type and its impls. Sibling types get sibling files.
- Test files mirror their subject: `tests/rollback.rs` for `rollback.rs`.
- The library root is `lib.rs`; the binary root is `main.rs`.

### 2.5 Where code belongs

| Kind | Home |
| :--- | :--- |
| Pure types, invariants, state machines | core crate |
| Shared ports, OS primitives, stores, rate gates, crypto | ports crate |
| Wire formats, HTTP/WS clients, DB drivers | adapter crates |
| Order/risk/portfolio kernels, runtime loops | engine crates |
| Process wiring and binaries | composition-root crates |
| Test doubles, fixtures, contract harness | dedicated test-support crate (dev-only) |
| Gate and architecture tests | dedicated tooling crate (dev-only) |

A helper used by two modules has exactly one owner. Duplication is allowed only for two
symmetric call sites that must evolve together, marked `// Keep in sync with X`. The third use
forces an abstraction.

### 2.6 Imports

- Order: `std`, external crates, workspace crates, `crate`, `super`, `self`.
- No wildcard imports in production code. `use super::*` is allowed only inside
  `#[cfg(test)]`.
- No cyclic module dependencies: a cycle means a concern is split wrongly.
- Re-exports are deliberate facades, never convenience. A `prelude` is the only glob re-export.
- When code moves into a submodule, imports are re-added per file and per test module:
  `use super::*` does not see the parent module's imports.
- A re-export seam created by a regroup is temporary: new code imports the deep path, and the
  seam is replaced by the deliberate API.

### 2.7 Visibility boundaries

- Private by default. `pub(crate)` before `pub`.
- A `pub` item is an API commitment: documented, tested and semver-covered.
- Public structs have private fields and accessors, except plain data carriers.
- Modules expose the smallest surface callers need. Implementation types stay private.
- Construction goes through validated constructors, never public fields.

### 2.8 Directory hygiene

- No build artifacts, databases, logs or generated files in the source tree.
- Generated code is built, never committed, unless an ADR says otherwise - and then it carries
  a `--check` regeneration test.
- Committed assets have a manifest with hashes.
- Configuration schemas are typed. Stringly config in code is forbidden.
- Docs live next to what they describe; long-form architecture docs live in a dedicated
  directory.
- Vendored source requires an ADR. Vendored reference docs are deliberate source and are never
  deleted casually.
- Regenerated documentation is committed separately from code changes, so review is never
  drowned by bulk diffs.

## 3. Size budgets (ratchet)

| Unit | Ceiling | Target |
| :--- | :---: | :---: |
| Production lines per file | 1,000 | 800 |
| Production lines per function | 300 | 200 |
| Test module lines | 1,200 | 1,000 |

- Ceilings are **gate constants**, never per-file pins that move to fit the largest file.
- An allowlist exception shrinks only: a new entry fails the gate, and an expired entry fails
  the gate.
- A file over budget is split, never exempted.

## 4. Types and functions

### 4.1 Types

- Newtypes for ids, units and money. No primitive obsession in a public signature.
- Enums instead of booleans or string tags. A boolean parameter (`fn send(order, true)`) is
  forbidden.
- `#[non_exhaustive]` on public enums and config structs.
- Sum types instead of `Option` fields that are valid only together.
- **Parse, don't validate:** a type that exists is valid. Validation happens at construction
  and returns a typed error.
- No `String` for an identifier in a domain type.
- Derive order: `Debug`, `Clone`, `Copy`, `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash`,
  `Default`.
- Getters have no `get_` prefix. `as_` is a cheap borrowed conversion, `to_` an expensive or
  copying one, `into_` an owning one. Fallible conversion is `TryFrom`, never a panicking
  `From`.
- External status strings are never mapped by wildcard. Every documented status maps
  explicitly, an unmapped status is `Unknown`/`Ambiguous`, and the mapping table has one test
  per status.
- Floating point appears only at a wire boundary or in analytics that never feeds a decision
  field. Every conversion to an exact type is checked.

### 4.2 Functions

- One responsibility. Guard clauses early; nesting at most three levels.
- At most five parameters. Beyond that, a validated builder whose `build()` checks once.
- No `&mut` output parameters: return the value.
- `&self` unless mutation is required; `&mut self` is documented.
- `#[must_use]` where ignoring the result is a bug.
- `new` exists only when every input is valid by type; otherwise the constructor is `try_new`
  returning a typed error.

### 4.3 Traits

- Small and focused: one responsibility.
- Public traits are sealed (`pub trait Foo: private::Sealed`) when external implementations
  would break invariants.
- `async fn` in a public trait is forbidden: it hides the future's `Send`-ness. The shape is
  `fn f(...) -> impl Future<Output = T> + Send + 'static` with owned parameters when the future
  is spawned.
- No default method that silently does the wrong thing.
- Static dispatch in hot paths; `dyn` at boundaries and for heterogeneous collections.
- Every trait has a test double in the test-support crate.

## 5. Authority and capability types

Authority that protects something important is a value, never a convention.

- Each capability is a token type: private fields, private constructor, no `Clone`, no `Copy`,
  no `Default`, no `Deserialize`. Only its authority module mints it.
- The token is **consumed by value** by exactly one action. A borrowed token (`&Permit`) is
  forbidden wherever it would authorize unlimited repeated actions.
- A path that lacks the token does not compile. This is the strongest enforcement and is
  preferred over a lint or a review rule.
- Where the capability is not a type (a file lock, an OS lease), the OS enforces it: the
  authority lives in a directory only its owner can write.
- Confirmations for dangerous operations are bound to a single-use nonce, an expiry and a hash
  of the exact operation (account, action, parameters). Unconsumed nonces live in a bounded
  in-memory structure; only consumed nonces are persisted.
- Policy decisions are small pure functions, deny by default, unit-tested, and the matched rule
  is recorded for every decision.
- Mutating requests are idempotent by an explicit identity: a repeat returns the existing result
  and never creates a second effect.
- No remote override of a policy decision exists. Every override is a code change with review.

## 6. Errors

- One `thiserror` taxonomy per crate. `anyhow` exists only at the binary boundary, and even
  there is converted into a typed user-facing error before display.
- A crate exposes an opaque `pub struct` with `.kind()` rather than a `pub enum` with "private"
  variants (impossible in Rust): callers match on the kind.
- Errors carry structured fields (ids, codes), not only formatted strings.
- Every fallible public function documents `# Errors`.
- No `Result<_, String>` in a public API.
- No error is stringified and re-parsed to recover its kind.
- Wrapping preserves the `source()` chain. A missing cause is an error, never a default.
- External outcomes are classified into a closed set: `Auth`, `RateLimit`, `Transient`,
  `Permanent`, `Ambiguous`. The classification table is per adapter and tested against every
  documented code. An unknown code is logged redacted and classified `Ambiguous`, never
  success.
- A 2xx response with an undecodable body is `Unknown`, never `Rejected`.
- A mutating request is never blindly retried, whatever the error kind. Only idempotent reads
  retry.
- Exit-code mapping (for CLIs) is total and tested: success 0, invalid input 2, auth 3,
  connectivity 4, domain/halt 5, internal 1. An error never maps to 0.
- **No silent discards:** `let _ =`, `.ok()` and `unwrap_or_default()` on a `Result` are
  forbidden without a same-line justification such as
  `// DISCARD-OK(telemetry): a metrics counter must not fail an order path`. The allowed
  categories are `telemetry`, `shutdown` and `best-effort`. Every remaining discard is pinned in
  the gate with its type and reason, and the pin list shrinks.

## 7. Numerics, money and time

- Money uses exact decimal types with checked arithmetic. Overflow is an error, never zero or
  saturation. Floating point for accounting is forbidden.
- Rounding is explicit per use: midpoint-away-from-zero for statutory fees and taxes,
  conservative round-up for risk and margin requirements, round-down for lot and contract
  sizing.
- No silent `as` casts: `TryFrom` with an error, or a documented widening.
- Division checks for zero. Indexing (`[]`) is replaced by `get()` in every path receiving
  untrusted indices.
- One datetime crate. Local time never enters storage: timestamps are UTC and converted at the
  boundary. Calendar arithmetic is never used for risk or money.
- Wall clock is read in exactly one module and injected everywhere else behind a `Clock`
  trait. Monotonic time drives windows and timeouts.
- Scheduled cutoffs are computed from the injected clock, never from a `sleep` in a loop.

## 8. State machines and durable intents

Every long-lived record with a lifecycle (order, job, deployment, workflow) is an explicit state
machine, never an ad-hoc set of booleans.

- **Writers table:** every state names exactly one writer component and its source of truth
  (local decision, external response, reconciliation). A state with two writers is a defect.
- **Transition table:** `From | Event | Guard | Side effect | To` is normative, and every row
  has at least one test. Illegal edges are rejected by the type or the guard.
- **Terminal states are terminal:** they admit no new external actions. A retry after a
  terminal outcome creates a **linked replacement record** (`supersedes_id`) with a fresh
  identity; it never reopens the old record.
- **Ambiguity is first class:** `Ambiguous`/`Unknown` is its own state, never treated as
  success or failure. It is resolved only from the durable record plus an authoritative
  external query, never from memory.
- **Generation gating:** late events from an older generation are discarded with a logged
  reason, never applied. Externally-originated facts (fills, payments) are applied exactly once,
  keyed by their external id, and never dropped by generation.
- **Exactly once** is enforced by a database unique constraint on the external id, not by
  application logic alone.
- **Immutability after persistence:** identity, side, scope and requested quantity never
  change. A modification is a new version; a quantity increase is a new record.
- **Persist before effect:** every transition is committed and audited before the next external
  action.
- **Recovery is a startup duty:** every ambiguous record and every persisted-but-unsent record
  is reconciled before any new work is admitted.
- A durable per-entity block is separate from a global halt and is cleared only by
  reconciliation.

## 9. Persistence and durability

- Durable intent before external effect: the record that justifies an action is written before
  the action is performed.
- One writer per database. Write transactions are short (`BEGIN IMMEDIATE` for SQLite) and are
  never held across an `await` or a network call.
- Each module owns its tables. No module writes another's tables.
- Unique constraints encode idempotency (`order_id`, `execution_id`, `idempotency_key`,
  `nonce`).
- Append-only tables (ledger, fills, audit, transitions) are protected by `BEFORE UPDATE` and
  `BEFORE DELETE` triggers that abort. Protection is not a convention.
- Canonical storage forms: UUIDs as lowercase strings, enums as snake_case, money as amount plus
  currency (decimal strings, never floats), structured payloads as canonical JSON bytes with a
  companion hash column.
- Every connection sets and verifies its pragmas (WAL, foreign keys, busy timeout, durability
  level) in a test.
- Crash safety is a test, not a hope: the process is killed at every persistence boundary and
  exactly-once recovery is asserted.
- Ambiguous outcomes are reconciled against the external system's truth before retrying. A
  mutating call is never blindly retried.
- Migrations are forward-only, numbered, transactional, checksummed and tested against a
  database at the previous version. A downgrade is a restore, never a reverse migration.
- Backups use the database's own backup mechanism, never a raw copy of a live file, and a
  restore is not complete until it is verified.

## 10. Wire protocols and canonicalization

### 10.1 Serialization

- `serde` with explicit `rename_all`; `deny_unknown_fields` for configuration and control
  planes. A field is never ignored.
- Schema versions are explicit. Pre-1.0 they may change incompatibly; post-1.0, changes within
  a version are additive only.
- No `f64` for money in a serialized wire type.
- Every wire type has a round-trip test and an unknown-field test.
- Golden request/response fixtures are committed and round-tripped in CI.

### 10.2 Framed protocols

- A frame is version + length prefix + payload. The length equals the bytes read, a maximum
  size is enforced, and truncated frames and trailing bytes are errors.
- One request per frame, one response per frame, in order per connection.
- JSON decoding is depth- and length-limited.
- Every request carries a mandatory deadline relative to the monotonic clock (`ttl_ms`), never
  an absolute wall-clock deadline that an NTP step breaks.
- Peer identity comes from the OS (uid, peer credentials), never from the payload. An `actor`
  field is audit attribution only and never changes authority.
- An authority matrix exists per message type and is tested as a table over every role.
- A rejection never returns success. Errors use a typed kind plus a message and remediation.
- The version field exists only to reject a mismatched pair. A multi-version server requires an
  ADR.

### 10.3 Canonicalization and hashing

- One canonical form per hashed payload: RFC 8785 JCS for JSON, applied to versioned schemas.
- Hashes are domain-separated:
  `SHA256("project/<purpose>/v1" || canonical_bytes)`, with length-prefixed variable fields
  (`u32` big-endian length) and big-endian fixed integers, so concatenation ambiguities cannot
  exist.
- Decimal money is canonicalized as a JSON **string**, never a number, so precision cannot
  change in canonicalization.
- Hash chains use a documented genesis value, contiguous sequence numbers computed inside the
  write transaction (never `AUTOINCREMENT`) and a unique previous hash.
- Every canonicalized type has a golden-vector test.
- Audit chains are verified by prefix inclusion at startup. A mismatch is a tamper event that
  halts and pages; it is never "repaired" silently.

## 11. Concurrency and async

- No blocking filesystem, database or network call on an async worker. Use a dedicated
  blocking thread or `spawn_blocking`.
- A release-mode guard detects blocking calls on worker threads: a thread-local flag set in the
  runtime's thread-start hook, because `Handle::try_current()` still succeeds inside
  `spawn_blocking`.
- All channels are bounded. `unbounded_channel` is forbidden, and capacity is documented with
  its reason.
- Backpressure is preferred to loss for everything that matters.
- A synchronous mutex is never held across `.await`. The lock hierarchy is strict, documented,
  and acquiring in reverse order is a defect. `clippy::await_holding_lock` and
  `await_holding_invalid_type` catch it at compile time.
- Every network call and shutdown step has a timeout.
- Futures in `select!` are cancel-safe, or made cancel-safe by persisting state before the
  await.
- Structured concurrency: every task is owned, named and joined. Fire-and-forget spawning in a
  loop is forbidden.
- High-priority event streams get their own channel and are polled with `biased;`, so a flood
  of low-value events cannot starve them.
- Shutdown is phased: `Running -> DrainingCriticalOnly -> HardStop`. New work stops, critical
  in-flight work drains within a budget, wedged tasks are aborted, durable state is flushed,
  and the process exits before the supervisor sends SIGKILL.
- Panics abort the process in engines (`panic = "abort"`). There is no catch-and-continue.
  Supervisors use start limits so a poison input cannot crash-loop.
- Tests use a paused clock and seeded RNG, never `sleep`.

## 12. Testing

### 12.1 Placement

| Kind | Location |
| :--- | :--- |
| Small private-item unit test | Inline `#[cfg(test)] mod tests`, under 200 lines |
| Volume, fixtures, property strategies | `src/<module>/tests/` |
| Public-API integration | Crate-root `tests/` |
| End-to-end, crash, chaos | Dedicated integration crate or harness |
| CLI acceptance | One file per command family |

- A standalone `tests.rs` inside `src/` is forbidden.
- `proptest!` lives beside the property it guards, never in a shared `properties.rs`.
- Each test gets its own temp directory and database. `TempDir` is returned by value so RAII
  cleans up: never `.keep()`, never a write into the repository.

### 12.2 Naming and assertions

- Test names are sentences: `subject_condition_expected`.
- One behavior per test. Assert on the contract, not the log.
- Error assertions match the variant and fields, never the message string.
- Assertions never depend on task scheduling order.
- Every assertion that is non-obvious carries a message explaining the expectation.

### 12.3 What makes a test bad

Any test that has one of these defects is fixed or deleted:

- It can only pass (no possible failure).
- It asserts a mock was called rather than that a property holds.
- It depends on time, ordering or another test.
- It pins the bug: it asserts the current wrong output as expected.
- Its case count comes from repeating one fixture instead of distinct inputs.
- It duplicates the implementation instead of using an independent oracle.
- It is skipped or ignored without a tracked reason.

### 12.4 Determinism

- Injected clock, seeded RNG, no sleeps, no real network, no shared temp paths.
- A flaky test is a defect: it is quarantined with an owner and expiry, and fixed or deleted
  before expiry. A failing test is never auto-retried.

### 12.5 Property tests

- `failure_persistence` is disabled. A shrunk failure becomes a named regression test, never a
  committed seed file.
- The oracle is an independent spec (a simpler model or a wider integer), never copied helper
  logic from the code under test.
- Generators are boundary-biased: `0`, `MAX`, `MAX - 1`, duplicates, expired deadlines.
- Stateful behavior is tested with generated operation sequences checked against a reference
  model after every step.
- At least 256 cases run in CI and 1,024 nightly.

### 12.6 Fuzzing

- Every parser (JSON, binary frames, CSV, config, protocol) has a fuzz target with a real
  corpus and an oracle: no panic, no hang, no NaN where forbidden, round-trip where applicable.
- The fuzzer invokes the actual production parser, never a sibling struct.
- Compile-only "fuzzing" is a gate failure: the harness executes iterations.
- A crash becomes a corpus seed plus a regression test.

### 12.7 Fault injection

- Tests run a real child process, kill it with `kill -9` at every boundary, restart cold, check
  integrity, and assert exactly-once behavior.
- Injected faults: timeouts, 5xx, 429 with reset, malformed and truncated bodies, duplicate and
  out-of-order events, disconnects, clock jumps, disk full.
- Each injected fault has a documented expected outcome.

### 12.8 Doubles and mock servers

- Hand-written fakes implement the same port as the real adapter and pass the same contract
  suite. Mocking frameworks are forbidden for core logic.
- A mock server scripts responses per request in deterministic order, offers fault modes
  (timeout, 500, 429 with reset, malformed body, duplicate fill, out-of-order fill,
  cancel-after-fill), and records every request so tests assert exactly-once. It never
  simulates success for a request it did not receive.
- Test-only branches in production code are forbidden. Use traits, generics or
  `#[cfg(test)]`.
- A fixture never hides a risky default.

### 12.9 Real external systems

- Contract tests are `#[ignore]` locally and run read-only against the real system in a
  scheduled lane.
- Mutating probes run only when an operator explicitly triggers them, capped in size, tagged,
  and cancelled immediately.
- A failure pages. A skip is never silent.

### 12.10 Coverage and mutation

- Coverage runs per crate with floors, never with `--ignore-run-fail`. The floor is raised as
  coverage rises and never lowered.
- Mutation testing runs on the PR diff and fully nightly. A surviving mutant is a missing test
  or dead code: both are fixed, never waived. A waiver is a `#[mutants::skip]` at the exact
  item with a reason.
- Every bug fix includes the pre-fix failing test (mutation proof) and a sweep for sibling
  instances of the same class. "One test per bug" is not closure.

## 13. Lints, formatting and the gate

- The toolchain is pinned in `rust-toolchain.toml`, never floating. `rustfmt` defaults are
  enforced by `cargo fmt --check`.
- Workspace lints are declared once in the root `Cargo.toml` and inherited: `unsafe_code`
  forbid, `clippy::all` deny, a curated `pedantic` set, `unwrap_used`/`expect_used`/`panic`
  deny in libraries, `await_holding_lock` deny, `print_stdout`/`print_stderr` deny in
  libraries, and `indexing_slicing`, `arithmetic_side_effects`, `cast_possible_truncation`,
  `float_cmp` deny in money and numeric crates.
- `#[expect(lint, reason = "...")]` is the only suppression. `#[allow]` is forbidden by
  `clippy::allow_attributes`. A suppression fails when the lint stops firing, so a stale
  expectation is deleted. Generated code is the sole exception: its own module, never
  hand-edited, with a module-level `#[allow]` naming the generator.
- `#[expect(dead_code)]` is forbidden: delete the code. `#[deprecated]` is forbidden before a
  compatibility policy exists.
- CI runs clippy with `-D warnings` per binary. `--workspace` is never used when features
  differ.
- `xtask` is the only gate runner: `cargo xtask quick` for the inner loop and `cargo xtask ci`
  for the full gate. A Makefile, shell script or second entry point for the same commands is
  forbidden.
- Enforcement preference: compile-time types first, lints second, executable architecture
  tests third.

### 13.1 Architecture gates

Executable architecture tests (a dev-only test crate that reads the source tree) enforce what
the type system cannot:

- Layer direction (no upward dependency).
- Module convention (`x.rs` XOR `x/mod.rs`).
- File-size ceilings and directory entry ceilings.
- Forbidden constructs: `unsafe`, `unbounded_channel`, `std::sync::Mutex` where banned,
  wall-clock reads outside the time module, `proptest-regressions` persistence, silent
  discards, `println!` outside app layers, environment reads outside the boundary.
- Every gate rule has a self-test ("live needle") that proves the rule still matches something,
  so a refactor cannot silently disable it.

Every allowlist entry carries an owner and an expiry date and shrinks only.

### 13.2 The gate must be able to fail

- `--ignore-run-fail` is never used. Execution is never replaced by compilation. A stress run always carries its repetition count.
- A failing test is never auto-retried. A rerun reproduces an infrastructure failure only, and its result is recorded.
- A lane that cannot fail is a bug.

### 13.3 CI lanes

All five lanes exist:

| Lane | When | Contents |
| :--- | :--- | :--- |
| `quick` | Local | fmt, per-binary clippy, focused tests |
| `ci` | Every PR | full clippy `-D warnings`, nextest, compile-fail tests for capability tokens, crash matrix, arch/DAG gate, docs link gate, mutation on diff, Miri on the pure core, coverage, golden fixtures and public-API snapshot, fuzz smoke, `cargo-deny` and `cargo-machete` |
| `nightly` | Nightly | full mutation, fuzz budget, stress counts, full coverage, workspace Miri, Loom, feature powerset, benchmarks against baseline, `cargo-udeps`, `cargo-audit` |
| `contract` | Scheduled | read-only real-system probes |
| `release` | Tag | full gate, benchmarks against budgets, signed artifacts |

- The public API surface is tracked with `cargo-public-api`, so changes are visible in review.
- Allocation assertions guard hot paths in unit tests.
- Miri runs on the pure core on every PR and on the workspace nightly.

## 14. Documentation

- Module headers (`//!`) state what and **why**.
- `///` is on every public item, with `# Errors` and `# Panics` where they apply.
- Comments explain why, never what. Commented-out code is forbidden.
- A `TODO` names a tracked issue: `TODO(#123): ...`.
- Magic numbers become named constants with units.
- Every crate has a README: purpose, usage, links to the relevant design doc.
- Rationale comments (`Why: ...`) carry no orphan review or finding IDs. They describe the
  behavior, not the ticket that once found it.
- Long-form design docs live beside the code they describe and stay current: a stale doc is a
  defect.
- Docs are gated: every document is reachable from the docs index, every relative link
  resolves, and an orphan document or broken link fails CI. Documentation is updated in the
  same change as the code it describes, or the change is provably internal.

## 15. Dependencies and supply chain

The decision order is: std, then an existing workspace crate, then a vetted dependency, then
hand-rolled code only for small, domain-specific, fully testable logic.

- **Never hand-roll:** cryptography, TLS validation, parsers of untrusted input, databases,
  allocators, sync primitives, compression. These are vetted crates.
- **Hand-roll:** state machines, business formulas, id derivations, policy checks - with tests.
- A new direct dependency has a written reason (an ADR for large ones) and an allowlist row with
  an owner and expiry.
- Requirements for a dependency: maintained (a release in the last 12 months or an explicit
  reason), an OSI-approved license, `default-features = false` with an explicit feature list,
  advisory-clean, compatible with the pinned toolchain, no duplicate major version when
  avoidable, and no C or native dependency unless justified.
- `Cargo.lock` is committed for binaries and every build uses `--locked`. CI actions are pinned
  by commit SHA.
- Tooling: `cargo-deny` (licenses, bans, advisories, sources), `cargo-audit`, `cargo-machete`
  (unused), `cargo-udeps` (nightly), `cargo-geiger` (unsafe surface) at review.
- Banned: `openssl` and `native-tls` (TLS is `rustls`), `serde_yaml` (unmaintained),
  `lazy_static` (`LazyLock` exists), git dependencies without a pinned rev, path dependencies
  outside the workspace, and every unmaintained crate.
- `unsafe` in a dependency is reviewed. It is never a reason to allow `unsafe` in workspace
  code.
- Dependency update batches are reviewed commits, never a side effect of a build.

## 16. Performance

- Measure before optimizing: benchmarks with a stored baseline, using instruction counts
  (deterministic) rather than wall clock on shared CI.
- Allocation assertions in unit tests guard hot paths.
- A benchmark baseline update is a reviewed commit with the benchmark that justified it.
- Latency budgets are documented per operation and guarded by a test or an SLO, never by a
  comment.

## 17. Compatibility and versioning

- Pre-1.0 there is no backward-compatibility guarantee. Replaced code paths and shims are
  deleted outright, and a rename is a hard change in one commit with every call site updated.
- Post-1.0 the public surface follows semver, and a breaking change needs an ADR and a
  migration note.
- Deprecations stay visible for one minor version with a pointer to the replacement, and are
  removed on schedule.
- Protocol versions exist to reject mismatched pairs, not to serve multiple versions at once.
  A multi-version server requires an ADR.

## 18. Observability, secrets and redaction

- Logs are structured (JSON) to stderr. Stdout is reserved for the program's output contract
  (the JSON envelope). Log once at the boundary, at the level of the consequence; never
  log-and-return-and-log-again upstream.
- One tracing span per unit of work (an order, a request, a reconciliation pass), carrying
  stable fields: ids, scope, state. Stages are child spans.
- One metrics registry with one owner per process. It is extended, never supplemented by ad-hoc
  counters. Latencies come from the injected clock, never a wall-clock read.
- Every metric family, log field and span attribute is classified as secret, sensitive,
  internal or public.
- Secrets are zeroizing types, never `Debug`/`Display`, never in environment variables.
- Redaction is mandatory on every output path: JSON data fields, error chains, tracing fields
  and a panic hook, each covered by a secret-injection test.
- Logs and records never contain keys, tokens, signatures or full account numbers.
- Logs are operational, never authority: no decision is reconstructed from logs when the
  durable records say otherwise.

## 19. Governance

- **ADRs** govern irreversible or cross-cutting decisions: `docs/adr/NNNN-title.md` with
  status, date, context, decision, alternatives, consequences, affected documents and
  approval. An ADR index lists them all.
- **Change classes:**

| Class | Examples | Requirements |
| :--- | :--- | :--- |
| Editorial | Typo, dead link | Review |
| Code | Refactor, feature, bug fix | Full gate, tests, red-before-green for fixes |
| Configuration | Limits, symbols, endpoints | Reviewed file, audit record, restart |
| Architecture | Layer change, new authority, new store | ADR plus owner approval |
| Emergency | Incident mitigation | Fix first, document within one day, never skip the test permanently |

No change is both emergency and permanent: an emergency patch is reverted or promoted through
the full process.

- **Commit discipline:** conventional commits (`type(scope): summary`), one logical change per
  commit, a refactor never mixed with a behavior change, short-lived branches, squash merges.
- **Definition of done:** the workspace compiles; the gate is green; new behavior has a test
  that fails without it; no new allowlist entry, budget increase or ignored warning; docs are
  updated or the change is provably internal; bug fixes reproduce red before green.
- **Cadence:** monthly dependency batch, monthly toolchain bump with a full gate, quarterly
  architecture review, periodic restore drill.

## 20. Review checklist

- Does the test fail if the behavior is removed?
- Is it deterministic?
- Is the module named for its concern, not its shape?
- Is there a single owner for any shared helper?
- Is the public surface minimal?
- Does any fallible value get discarded silently?
- Is the error typed and documented?
- Would a wrong call fail to compile?
- Does every state have exactly one writer, and is every transition tested?
- Is the ambiguous case represented, or is it collapsed into success or failure?
- For a bug: was it red before the fix, and was the class swept?
- Would a new engineer find this file where they expect it?
