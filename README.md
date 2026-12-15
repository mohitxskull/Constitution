# Critical-Systems Rust Codebase Constitution

**[CONSTITUTION.md](./CONSTITUTION.md)** is a single-file, uncompromising architecture, safety, compile-speed, extensibility, and code-quality law for mission-critical Rust codebases — systems where defects lose capital, destroy costly hardware, compromise defense or mission outcomes, endanger safety, or break cryptographic custody.

It makes **zero compromises for legacy convenience**: **code and its comments are the sole source of truth** (zero external `docs/` folders, zero standalone ADR files, zero crate `README.md`s), zero `#[deprecated]` shims, zero migration debt ratchets, zero silent error discards, zero flaky-test quarantines, zero `mod.rs` files, and zero vague naming. Drop **one file** (`CONSTITUTION.md`) into a repository, and every architectural plan, engineering trade-off, code review, and clean-slate codebase rewrite converges onto one deterministic, compiler- and gate-enforced standard.

---

## Target Domains

- **Financial, Custody & Market Infrastructure** — execution engines, ledgers, clearing and settlement kernels, payment rails, custody vaults.
- **Defense, Aerospace & Autonomous Systems** — flight/mission control, tactical C2, guidance, UAV/UGV/marine autonomy, sensor-fusion pipelines.
- **Robotics & High-Value Hardware Actuation** — industrial robotics, semiconductor/precision tooling, satellite payload and ground control, optical/telecom actuation.
- **Safety-Critical Infrastructure & Control** — energy/grid/SCADA controllers, medical and laboratory instrumentation, transit interlocking.
- **Cryptographic & Security Infrastructure** — HSM/KMS control planes, signing authorities, zero-trust policy kernels, tamper-evident audit logs.

---

## What `CONSTITUTION.md` Enforces

| Pillar | Architectural Law |
| :--- | :--- |
| **Priority Hierarchy** | `Safety > Correctness > Determinism > Performance > Developer & Operator Experience` |
| **In-Code Single Truth (§0.2, §16)** | **Zero `docs/` folder, zero external ADRs, zero subcrate `.md` files**; glossaries, invariants, transition tables, resource budgets, and design decisions live in `.rs` `//!`/`///` headers compile-checked by `rustdoc --document-private-items` and `cargo test --doc` |
| **`#![no_std]` Zero-Dep `L0` & Concrete Sans-IO (§1.1)** | `L0 core` enforces `#![no_std]` (+ `alloc`) with **zero external crates**; `L2b` engines are **concrete non-generic structs** (`step(now, event, &mut outbox)`) with zero proc-macros, zero async, and strict sibling isolation from `L2a adapters` |
| **Closed-World Anatomy & Zero `mod.rs` (§1.2, §2.1)** | Exact root file/folder whitelist (`README.md <= 50` lines, static `.cargo/config.toml`), **zero `mod.rs` anywhere in the repo**, zero `build.rs` in libraries, zero-dep `xtask`, and fixed layer skeletons (`error.rs`, `codec.rs`, `step.rs`, `interlock.rs`, `main.rs`/`cli.rs`/`output.rs`) |
| **Sub-Second Compile Speed (§1.4, §4.4, §12)** | Wide/shallow DAG (`depth <= 4`), max **1** `tests/it.rs` binary per crate, de-monomorphized inner functions, `line-tables-only` + `opt-level = 2` on `"*"` deps, static `mold`/`wild`/`lld` linker, 3-tier `quick` (<= 3s) / `verify` (<= 30s) / `ci` loops |
| **Formal Naming Grammar (§2.4)** | Hard ban on 20 weasel/OOP words (`utils`, `common`, `manager`, `handler`, `service`, `data`, `v2`), ubiquitous 1-word glossary in `core/src/lib.rs`, singular/plural grammar, lexical character symmetry, big-endian unit suffixes |
| **Executable-SLOC Budgets (§3)** | Comments excluded from size caps so specs are never penalized: `fn <= 80` SLOC, `main.rs <= 50`, `root <= 100`, `file <= 500`, `crate <= 12,000`, `100` cols, `dir <= 12` entries, `params <= 5`, `complexity <= 15` |
| **NASA / TigerStyle Safety (§4, §6)** | Zero recursion, explicit bounds on every loop/queue/collection, `"push ifs up and fors down"`, unordered `HashMap`/`HashSet` banned in `core`/`engines`, zero-macro `Error` blueprint, operational `Result` vs release pair `assert!` |
| **Authority & Graded Interlocks (§5)** | Unforgeable value-consumed capability permits, typestate lifecycles, monotonic dead-man watchdogs, blast-radius isolation (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`) |
| **Checked Math & Physics (§7)** | Fixed-width integers, no `core::ops::Add` on domain quantities (`try_add` + slice iterator combinators), exact decimal money, SI physical unit newtypes, `Index`/`Count`/`SizeBytes`, sensor freshness & slew-rate checks |
| **Flight-Recorder Replay (§8–§9)** | Single-writer persisted transition matrices, first-class `Ambiguous` reconciliation, sequenced inbound event journaling for bit-exact offline incident replay in `<project>-replay` |
| **Generational Arenas & Memory (§11)** | Zero per-tick heap allocations on hot paths (`assert_zero_alloc`) over contiguous pre-allocated `FixedArena<T>` + 64-bit ABA-safe `SlotId` handles, zero `Arc<Mutex<T>>` state soup, ARM64-safe atomics |
| **10-Year Extensibility (§15, §17)** | `#![forbid(unsafe_code)]`, `multiple-versions = "deny"`, closed exhaustive `enum` safety algebra + open adapter edge seams, zero `#[deprecated]` shims (offline state upgrades via `bins/<project>-migrate`) |
| **DX & Operator CLI (§20)** | 3-part compiler-grade diagnostics, 1-command seed/journal replay, `<bin> <noun> <verb>`, `--output text\|json` on pure `stdout`, unit-suffixed long flags, mandatory `--dry-run`, < 50ms zero-I/O `--help` |
| **Hermetic Verification (§13–§14)** | `< 100ms` self-tested `arch-gate`, Deterministic Simulation Testing (DST), `kani` formal proofs, `trybuild` token proofs, Miri, `cargo-mutants`, `cargo llvm-lines`, fuzzing, `kill -9` crash matrix |

---

## 10-Second Adoption (With Automatic AI Agent Binding)

Copy **`CONSTITUTION.md`** into the root of your Rust repository and create a 3-line **`AGENTS.md`** (with `CLAUDE.md` symlinked to it) so every coding agent — Claude Code, OpenCode, Codex, Cursor, Antigravity, Zed, Amp — loads and enforces `CONSTITUTION.md` automatically on every prompt:

```bash
cp /path/to/CONSTITUTION.md ./CONSTITUTION.md

cat > AGENTS.md << 'EOF'
# Repository Law
All architecture, planning, code changes, refactoring, and reviews in this repository are strictly governed by `./CONSTITUTION.md`.
Read `./CONSTITUTION.md` before planning, writing, or reviewing code; resolve every decision by its §0.3 protocols and reject any change that violates §22.
EOF

ln -sf AGENTS.md CLAUDE.md
```

> **Single Source of Truth:** Keep 100% of engineering law inside `CONSTITUTION.md`. Never duplicate rules into `AGENTS.md` or secondary prompt files.

---

## Operational Prompts

### 1. Greenfield System or Subsystem Specification (`§0.3.1` `.rs` Specification-Before-Bodies)
```text
Read CONSTITUTION.md. Before writing any function bodies or runtime wiring for <system/feature>, execute the §0.3.1 .rs Specification-Before-Bodies Protocol: author a compiling .rs specification skeleton placed in the §1.2 closed-world anatomy (zero docs/ folder) containing the intra-doc-linked glossary in crates/<project>-core/src/lib.rs (//! # Glossary, §16), crate //! # Resource Budget headers (§18), module //! # Invariants and //! # Design Decisions headers, state-machine single-writer and transition tables (§8), const { assert!(...) } checks, and documented type/function signatures passing `cargo doc --workspace --no-deps --document-private-items`.
```

### 2. Full-Control Clean-Slate Codebase Convergence (`§0.3.4` Zero-Compromise Rewrite)
```text
Bring this repository into 100% uncompromising compliance with CONSTITUTION.md following the §0.3.4 Clean-Slate Codebase Convergence Protocol:
1. Extract the domain glossary, conservation/safety invariants, and state-machine transition matrices directly into compiling L0 //! headers (§16) and black-box golden test vectors under fixtures/, and delete any external docs/ or subcrate .md files.
2. Establish zero-dependency xtask and the self-tested arch-gate suite (§14.1) alongside static .cargo/config.toml and §12.2 profiles so compile speed, rustdoc intra-doc link truth, and every structural, naming, DAG, and SLOC ceiling rule are mechanically enforced.
3. Rebuild cleanly bottom-up (#![no_std] zero-dependency L0 core -> L1 ports -> isolated siblings L2a adapters and concrete value-boundary L2b engines -> L3 bins/*) in the exact §1.2 file anatomy (zero mod.rs, single tests/it.rs per crate), replacing non-compliant legacy code outright without compatibility shims, deprecations, or allowlists.
4. Do not stop until `cargo xtask ci` exits 0 offline with zero warnings and all 25 items in §22 are provably "yes".
```

### 3. Adversarial PR, Architecture & Security Audit (`§0.3.3` & `§22`)
```text
Conduct an adversarial audit of <PR / crate / repository> strictly against CONSTITUTION.md (§0.3.3 and §22). Do not rubber-stamp. Actively attempt to falsify invariants, check for banned weasel words and monomorphization bloat, verify closed-world file placement and zero mod.rs, confirm tests fail when guarded behavior is removed, and report every violation as `[§X.Y] path:line — failure mode — required fix`. Conclude with an evidence-backed pass/block table across all 25 items in §22.
```

### 4. Post-Incident Class-Immunity Hardening (`§21`)
```text
Close defect <issue/incident> under CONSTITUTION.md §21 Post-Incident Class Immunity:
1. Reproduce the failure with a deterministic red-before-green regression test.
2. Fix the defect and sweep the entire workspace for sibling occurrences of the same defect class.
3. Escalate prevention up the §14 enforcement hierarchy by encoding the invariant into a compile-time type/typestate, a lint, or a new self-tested arch-gate rule so this defect class can never compile again.
```
