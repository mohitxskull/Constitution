# Critical-Systems Rust Codebase Constitution

**[CONSTITUTION.md](./CONSTITUTION.md)** is a single-file architectural, safety, and code-quality law for high-consequence Rust codebases — systems where defects lose capital, damage costly hardware, compromise defense or mission outcomes, endanger safety, or break cryptographic custody.

You copy **one file** (`CONSTITUTION.md`) into a Rust repository. From that point forward, every architectural plan, engineering trade-off, pull-request audit, and autonomous codebase transformation is governed by one deterministic, compiler- and gate-enforced standard.

---

## Target Domains

- **Financial, Custody & Market Infrastructure** — execution engines, ledgers, clearing and settlement kernels, payment rails, custody vaults.
- **Defense, Aerospace & Autonomous Systems** — flight/mission control, tactical C2, guidance, UAV/UGV/marine autonomy, sensor fusion.
- **Robotics & High-Value Hardware Actuation** — industrial robotics, semiconductor/precision tooling, satellite payload and ground control, optical/telecom actuation.
- **Safety-Critical Infrastructure & Control** — energy/grid/SCADA controllers, medical and laboratory instrumentation, transit interlocking.
- **Cryptographic & Security Infrastructure** — HSM/KMS control planes, signing authorities, zero-trust policy kernels, tamper-evident audit logs.

---

## What `CONSTITUTION.md` Enforces

| Pillar | Architectural Law |
| :--- | :--- |
| **Priority Hierarchy** | `Safety > Correctness > Determinism > Performance > Ergonomics` |
| **Crate DAG (§1)** | Diamond sibling hexagonal graph: `L0 core` -> `L1 ports` -> isolated siblings (`L2a adapters` \|\| `L2b engines`) -> `L3 bins/*` |
| **Sans-IO & Replay (§1, §8)** | `L0 core`, `L1 ports`, and `L2b engines` are 100% synchronous and free of unordered `HashMap`/`HashSet`; inbound events journal for bit-exact offline replay |
| **Code & Folder Budgets (§2–§3)** | `src/**/mod.rs` banned (except `tests/mod.rs`), single public path per item, <= 80 lines/fn, <= 500 lines/file, <= 100 lines/root, <= 12 entries/dir |
| **NASA / TigerStyle Safety (§4)** | Zero recursion, explicit upper bounds on every loop/queue/collection, `"push ifs up and fors down"`, operational `Result` vs release-active pair `assert!` |
| **Authority & Interlocks (§5)** | Unforgeable value-consumed capability tokens, typestate lifecycles, monotonic dead-man watchdogs, graded fault containment (`Nominal -> Degraded -> SafeHold -> EmergencyHalt`) |
| **Numerics & Physics (§7)** | Fixed-width integers (no `usize` on models/wire), exact decimal money, SI physical unit newtypes, distinct `Index`/`Count`/`SizeBytes`, sensor freshness & slew-rate checks |
| **Two-Plane Memory (§11)** | Zero per-tick heap allocations on `core`/`engine` hot paths (`assert_zero_alloc`), bounded-capacity adapter buffers, zero `Arc<Mutex<T>>` state soup, paced batch drains |
| **Security & Hardware (§10, §18)** | Unconditional `#![forbid(unsafe_code)]`, explicit wire endianness, RFC 8785 JCS domain-separated hash chains, ARM64-safe atomics, constant-time MAC checks, zeroizing secrets |
| **Hermetic Verification (§12–§13)** | Single `cargo xtask` gate, self-tested `arch-gate`, Deterministic Simulation Testing (DST), `kani` formal proofs, `trybuild` token proofs, Miri, `cargo-mutants`, `kill -9` crash matrix |

---

## 10-Second Adoption (With Automatic AI Agent Binding)

Copy **`CONSTITUTION.md`** into the root of your Rust repository and create a 3-line **`AGENTS.md`** (with `CLAUDE.md` symlinked to it) so every coding agent — Claude Code, OpenCode, Codex, Cursor, Antigravity, Zed, Amp — loads and enforces `CONSTITUTION.md` automatically on every turn without manual `@`-mentions:

```bash
cp /path/to/CONSTITUTION.md ./CONSTITUTION.md

cat > AGENTS.md << 'EOF'
# Repository Law
All architecture, planning, code changes, refactoring, and reviews in this repository are strictly governed by `./CONSTITUTION.md`.
Read `./CONSTITUTION.md` before planning, writing, or reviewing code; resolve every decision by its §0.3 protocols and reject any change that violates §20.
EOF

ln -sf AGENTS.md CLAUDE.md
```

> **Single Source of Truth:** Keep 100% of engineering rules inside `CONSTITUTION.md`. Never duplicate rules into `AGENTS.md` or secondary prompt files.

---

## Operational Prompts

Use these prompts directly with human teams, code-review pipelines, or long-running autonomous agent loops:

### 1. Greenfield System or Subsystem Planning (`§0.3.1` Design-Before-Code)
```text
Read CONSTITUTION.md. Before writing any .rs implementation files for <system/feature>, execute the §0.3.1 Planning & Design-Before-Code Protocol: produce the conservation and safety invariants, trust and fault-containment boundaries, state-machine single-writer and transition tables (§8), network/disk/memory/CPU resource budget (§16), and exact crate/module placement in the §1.1 diamond DAG.
```

### 2. Full-Control Legacy Codebase Transformation (`§0.3.4` Strangler & Ratchet Extinction)
```text
Transform this repository into 100% compliance with CONSTITUTION.md following the §0.3.4 Full-Codebase Transformation & Strangler Ratchet Protocol:
1. Lock existing observable behavior with characterization/golden tests before moving code.
2. Build xtask and executable arch-gate tests (§13.1) with live-needle self-tests and a temporary monotonic ratchet.toml (new_violations == 0, count strictly decreases every commit).
3. Converge bottom-up (L0 core -> L1 ports -> isolated siblings L2a adapters and L2b engines -> L3 bins/*) in small, atomic, compiling, test-green Conventional Commits.
4. Burn ratchet.toml down to zero, delete ratchet.toml, and do not stop until `cargo xtask ci` exits 0 with zero warnings and every question in §20 is provably "yes".
```

### 3. Adversarial PR, Architecture & Security Audit (`§0.3.3` & `§20`)
```text
Conduct an adversarial audit of <PR / crate / repository> strictly against CONSTITUTION.md (§0.3.3 and §20). Do not rubber-stamp. Actively attempt to falsify invariants, verify that tests fail when guarded behavior is removed, and report every violation as `[§X.Y] path:line — failure mode — required fix`. Conclude with a pass/block verdict across all 20 items in §20.
```

### 4. Post-Incident Class-Immunity Hardening (`§19`)
```text
Close defect <issue/incident> under CONSTITUTION.md §19 Post-Incident Class Immunity:
1. Reproduce the failure with a deterministic red-before-green regression test.
2. Fix the defect and sweep the entire workspace for sibling occurrences of the same defect class.
3. Escalate prevention up the §13 enforcement hierarchy by encoding the invariant into a compile-time type/typestate, a lint, or a new self-tested arch-gate rule so this defect class can never compile again.
```
