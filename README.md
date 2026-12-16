# Critical-Systems Rust Codebase Constitution

[CONSTITUTION.md](./CONSTITUTION.md) v4.0 defines the critical-systems Rust standard. The [reference workspace](./reference/) demonstrates selected controls. Its local `ci` runs `verify`, Dylint domain checks, Miri, public-API and coverage checks, a fuzz smoke run and a release build. Full §14.2 CI and Stage 3 assurance remain unimplemented here.

## Start a new system

This standard certifies new systems only; in-place retrofit is not a conforming use. Generate a standalone foundation from this repository:

```bash
git clone https://github.com/mohitxskull/Constitution.git
cd Constitution/reference
cargo xtask new --name <project> --destination <path>
```

The generator renames the workspace, materializes the pinned constitution, regenerates the lockfile, API snapshots and manifests, and runs the generated project's own `quick` and `verify` before accepting it. Then `cd <path>`, `git init`, and begin Stage 0 (operating envelope, glossary, hazards and config schema).

## Run the reference checks

[Provision the reference tools](./reference/README.md) before the first offline run.

```bash
cd reference
cargo xtask quick     # fmt, arch-gate, clippy -D warnings, workspace tests
cargo xtask verify    # workspace Clippy, rustdoc, doctests, nextest, DST, deny, machete
cargo xtask ci        # verify, semantic controls, domain lint and release build
```

## Durable local simulation

From `reference/` after `cargo xtask ci`, run the second command twice with the same database in a trusted directory.

```bash
journal_dir=$(mktemp -d) # once per demonstration
target/release/demo-ctl actuator step --step-mm 10 --journal-path "$journal_dir/demo.db" --command-id 51 --output json
```

The SQLite row is the simulated effect. The first call reports one new effect and replay
reports zero. After interruption retry the original ID and step before new work.
Keep the database and its WAL together. A missing file creates a fresh journal.
Unix tests cover process death at four commit boundaries. External delivery and power loss
require separate evidence.

## Operational Prompts

- **Plan (`§0.3` / `[CHAR-07]`):** `Read CONSTITUTION.md. Author the compiling .rs specification skeleton (L0 //! # Glossary, //! # Threat Model, //! # Resource Budget, state transition matrices, [INV-*] IDs, documented signatures) passing cargo doc --workspace --no-deps --document-private-items before writing function bodies.`
- **Converge (`§0.3` / `[CHAR-08]`):** `Bring this repo to Stage 3 compliance with CONSTITUTION.md bottom-up (L0 -> L1 -> L2a || L2b -> L3 + xtask/arch-gate) with §0.4 hazard evidence, a verified §14.2 release and independent §22 approval.`
- **Audit (`§22`):** `Act as an independent adversarial reviewer against CONSTITUTION.md. Cite every defect as [RULE-ID] path:line — failure mode — required fix and certify every §22 check in scope.`
