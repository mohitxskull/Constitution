# Critical-Systems Rust Codebase Constitution

[CONSTITUTION.md](./CONSTITUTION.md) v4.1 is the normative standard for new high-consequence Rust systems. [reference/](./reference/) is its executable foundation.

## What this is

A complete foundation for a critical-systems Rust project: the law, the architecture (diamond DAG, Sans-IO engines, zero-dependency `L0`), an executable architecture gate, and the assurance harness that proves them.

## What you get

- A standalone generated workspace: `cargo xtask new --name <project> --destination <path>`.
- `arch-gate` plus a conformance ledger that reject architecture drift.
- Compiler-checked in-source specifications; no external documentation tree.
- Offline crash, tamper, replay, capacity and clock-fault tests, DST and a zero-alloc proof.
- A keyed audit chain with a verified checkpoint, startup POST checks, bounded telemetry and metrics.
- Reproducible release evidence: manifest, CycloneDX SBOM and OpenSSH signing commands.

## What it is not

- Not a certification. DO-178C, ISO 26262, IEC 62304 and FIPS 140-3 artifacts are external (`[CHAR-02]`).
- Not a retrofit kit. Only new systems authored under the constitution can be certified (`[CHAR-01]`).
- Not a library to add as a dependency. It is a workspace foundation you generate, own and fork.
- Not a substitute for independent §22 review, domain hazard analysis or HSM-backed key custody.

## Start a new system

This standard certifies new systems only; in-place retrofit is not a conforming use. Generate a standalone foundation from this repository:

```bash
git clone https://github.com/mohitxskull/Constitution.git
cd Constitution/reference
cargo xtask new --name <project> --destination <path>
```

The generator renames the workspace, materializes the pinned constitution, regenerates the root and fuzz lockfiles, API snapshots and manifests, and formats the result. Run the generated project's own `cargo xtask quick` (and `verify`) before accepting it. Then `cd <path>`, `git init`, and begin Stage 0 (operating envelope, glossary, hazards and config schema).

## Run the reference checks

[Provision the reference tools](./reference/README.md) before the first offline run.

```bash
cd reference
cargo xtask quick     # fmt, arch-gate, clippy -D warnings, workspace tests
cargo xtask verify    # workspace Clippy, rustdoc, doctests, nextest, DST, deny, machete
cargo xtask ci        # verify, semantic controls, domain lint and release build
```

## Documentation

The law is [CONSTITUTION.md](./CONSTITUTION.md). Everything else lives in crate `//!` headers and compiled CLI `--help` output; [AGENTS.md](./AGENTS.md) binds coding agents to the law.
