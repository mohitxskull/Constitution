# Critical-Systems Rust Codebase Constitution

**[CONSTITUTION.md](./CONSTITUTION.md)** is a single-file, uncompromising architectural, safety, craft, and code-quality law for mission-critical Rust codebases — systems where defects lose capital, destroy costly hardware, compromise defense or mission outcomes, endanger safety, or break cryptographic custody.

It makes **zero compromises for legacy convenience**: zero `#[deprecated]` shims, zero migration debt ratchets, zero silent error discards, zero flaky-test quarantines, and zero vague naming. You drop **one file** (`CONSTITUTION.md`) into a repository, and every plan, decision, review, and full-codebase rewrite converges onto one deterministic, compiler- and gate-enforced standard.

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
| **Zero-Dep `L0` & Sibling DAG (§1.1)** | `L0 core` has **zero external crates** (`core`/`alloc`/`std` only); `L0`/`L1`/`L2b` have zero proc-macros and zero async; `L2a adapters` and `L2b engines` are strictly isolated siblings |
| **Closed-World Anatomy (§1.2)** | Exact root file/folder whitelist + predictable crate skeletons (`error.rs`, adapter `codec.rs`/`driver.rs`, engine `step.rs`/`interlock.rs`, binary `main.rs`/`cli.rs`/`output.rs`) |
| **Formal Naming Grammar (§2)** | Hard ban on weasel/OOP words (`utils`, `common`, `manager`, `handler`, `service`, `data`, `v2`), ubiquitous 1-word glossary, singular/plural law, lexical symmetry, big-endian unit suffixes |
| **Tight Physical Budgets (§3)** | `src/**/mod.rs` banned (except `tests/mod.rs`), single public path per item, `fn <= 80` lines, `main.rs <= 50`, `root <= 100`, `file <= 500`, `100` cols, `dir <= 12` entries |
| **NASA / TigerStyle Safety (§4)** | Zero recursion, explicit upper bounds on every loop/queue/collection, `"push ifs up and fors down"`, unordered `HashMap`/`HashSet` banned in `core`/`engines`, operational `Result` vs release pair `assert!` |
| **Authority & Interlocks (§5)** | Unforgeable value-consumed capability permits, typestate lifecycles, monotonic dead-man watchdogs, graded blast-radius isolation (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`) |
| **Numerics & Physics (§7)** | Fixed-width integers (no `usize` on models/wire), checked arithmetic everywhere, exact decimal money, SI physical unit newtypes, `Index`/`Count`/`SizeBytes`, sensor freshness & slew-rate checks |
| **Flight-Recorder Replay (§8–§9)** | Single-writer persisted transition tables, first-class `Ambiguous` reconciliation, sequenced inbound event journaling for bit-exact offline incident replay in `<project>-replay` |
| **Two-Plane Memory (§11)** | Zero per-tick heap allocations on `core`/`engine` hot paths (`assert_zero_alloc`), pre-sized adapter buffers, zero `Arc<Mutex<T>>` state soup, paced batch drains, ARM64-safe atomics |
| **Clean-Cut Evolution (§15, §17)** | `#![forbid(unsafe_code)]`, `multiple-versions = "deny"`, zero `#[deprecated]` shims or V1/V2 runtime branches (state upgrades run offline via `bins/<project>-migrate`) |
| **DX & Operator CLI (§19)** | Offline `cargo xtask quick` <= 10s (<= 2s kernel rebuilds), 3-part compiler-grade diagnostics, 1-command seed replay, `<bin> <noun> <verb>`, `--output text\|json`, unit flags, `--dry-run`, < 50ms `--help` |
| **Hermetic Verification (§12–§13)** | Self-tested `arch-gate`, Deterministic Simulation Testing (DST), `kani` formal proofs, `trybuild` token proofs, Miri, `cargo-mutants`, fuzzing, `kill -9` crash matrix |

---

## 10-Second Adoption (With Automatic AI Agent Binding)

Copy **`CONSTITUTION.md`** into the root of your Rust repository and create a 3-line **`AGENTS.md`** (with `CLAUDE.md` symlinked to it) so every coding agent — Claude Code, OpenCode, Codex, Cursor, Antigravity, Zed, Amp — loads and enforces `CONSTITUTION.md` automatically on every prompt:

```bash
cp /path/to/CONSTITUTION.md ./CONSTITUTION.md

cat > AGENTS.md << 'EOF'
# Repository Law
All architecture, planning, code changes, refactoring, and reviews in this repository are strictly governed by `./CONSTITUTION.md`.
Read `./CONSTITUTION.md` before planning, writing, or reviewing code; resolve every decision by its §0.3 protocols and reject any change that violates §21.
EOF

ln -sf AGENTS.md CLAUDE.md
```

> **Single Source of Truth:** Keep 100% of engineering law inside `CONSTITUTION.md`. Never duplicate rules into `AGENTS.md` or secondary prompt files.

---

## Operational Prompts

### 1. Greenfield System or Subsystem Design (`§0.3.1` Design-Before-Code)
```text
Read CONSTITUTION.md. Before writing any .rs implementation files for <system/feature>, execute the §0.3.1 Planning & Design-Before-Code Protocol: produce the ubiquitous glossary entries (docs/glossary.md), conservation and safety invariants (docs/invariants.md), trust and fault-containment boundaries, state-machine single-writer and transition tables (§8), network/disk/memory/CPU resource sketches (§16), and exact crate and file placement in the §1.2 closed-world anatomy.
```

### 2. Full-Control Clean-Slate Codebase Convergence (`§0.3.4` Zero-Compromise Rewrite)
```text
Bring this repository into 100% uncompromising compliance with CONSTITUTION.md following the §0.3.4 Clean-Slate Codebase Convergence Protocol:
1. Extract the domain glossary (docs/glossary.md), conservation/safety invariants (docs/invariants.md), state-machine transition matrices, and black-box golden test vectors from the existing codebase.
2. Establish xtask and the self-tested arch-gate suite (§13.1) so every structural, naming, DAG, and ceiling rule is mechanically enforced.
3. Rebuild cleanly bottom-up (zero-dependency L0 core -> L1 ports -> isolated siblings L2a adapters and L2b engines -> L3 bins/*) in the exact §1.2 file anatomy, replacing non-compliant legacy code outright without compatibility shims, deprecations, or allowlists.
4. Do not stop until `cargo xtask ci` exits 0 offline with zero warnings and all 22 items in §21 are provably "yes".
```

### 3. Adversarial PR, Architecture & Security Audit (`§0.3.3` & `§21`)
```text
Conduct an adversarial audit of <PR / crate / repository> strictly against CONSTITUTION.md (§0.3.3 and §21). Do not rubber-stamp. Actively attempt to falsify invariants, check for banned weasel words, verify closed-world file placement, confirm tests fail when guarded behavior is removed, and report every violation as `[§X.Y] path:line — failure mode — required fix`. Conclude with an evidence-backed pass/block table across all 22 items in §21.
```

### 4. Post-Incident Class-Immunity Hardening (`§20`)
```text
Close defect <issue/incident> under CONSTITUTION.md §20 Post-Incident Class Immunity:
1. Reproduce the failure with a deterministic red-before-green regression test.
2. Fix the defect and sweep the entire workspace for sibling occurrences of the same defect class.
3. Escalate prevention up the §13 enforcement hierarchy by encoding the invariant into a compile-time type/typestate, a lint, or a new self-tested arch-gate rule so this defect class can never compile again.
```
