# Critical-Systems Rust Reference Workspace

[CONSTITUTION.md](./CONSTITUTION.md) v4.0 defines the critical-systems Rust standard. This workspace demonstrates selected controls. Its local `ci` runs `verify`, Dylint domain checks, Miri on `L0`/`L2b` and a release build. Full §14.2 CI and Stage 3 assurance remain unimplemented here.

The demonstration trusts the local composition root to supply the initial lease and sample monotonic time. Storage defaults to memory. There is no external watchdog or authenticated renewal.

## Commands

```bash
cargo xtask quick    # Fast inner loop: fmt, arch-gate, clippy, unit tests
cargo xtask conformance # Per-rule owner and reference-evidence ledger (GOV-07)
cargo xtask verify   # Pre-commit gate: clippy, rustdoc, doctests, nextest, DST, deny, machete
cargo xtask semantic # Dylint controls and domain lint
cargo xtask proofs   # Kani proofs of L0 bounds, handles, leases and terminals
cargo xtask mutants  # Mutation-test L0 (nightly lane)
cargo xtask fuzz     # Seeded wire-decoder fuzz smoke (fuzz-long is sustained)
cargo xtask public-api # Compare library surfaces with manifested snapshots
cargo xtask coverage # Production-crate line-coverage floor (85%)
cargo xtask reproducible # Dual-directory release digest check (BLD-05)
cargo xtask release-manifest # GOV-04 evidence manifest + CycloneDX SBOM
cargo xtask release-sign|release-verify # OpenSSH manifest signing and verification (GOV-04)
cargo xtask nightly  # careful/ASan UB hardening, sustained fuzz, powerset, audit, mutants
cargo xtask ci       # verify + semantic + Miri + API + coverage + fuzz + release build
```

Record a session with `--flight-path <new.db>` on `demo-ctl actuator step`; verify it with `demo-replay flight verify --journal-path <new.db>`.

## One-time provisioning from this directory

Use Linux with Rustup, a C toolchain, mold, sha256sum, curl, tar, cargo-nextest, cargo-deny, cargo-machete, cargo-fuzz, cargo-mutants, cargo-public-api and cargo-llvm-cov with an `llvm-tools-preview` component.
Keep the sibling `assurance/` directory with this checkout. The tools build with Rust 1.99.1. The product uses 1.100.1. The isolated lint uses a dated nightly; Miri, careful, ASan and fuzzing use the `nightly` toolchain.

```bash
set -e
rustup toolchain install 1.99.1 --profile minimal
rustup toolchain install nightly-2026-08-21 --profile minimal --component rustc-dev,llvm-tools-preview,rust-src
cargo +1.99.1 install --locked cargo-dylint@6.6.0 dylint-link@6.6.0
work=$(mktemp -d)
curl -fsSL https://static.crates.io/crates/tokei/tokei-15.0.0.crate -o "$work/tokei.crate"
echo "cee2d8d958bbbe166867f95c85eb95ce0c67cdf6377ef8cd3186ce843c3f752c  $work/tokei.crate" | sha256sum -c -
tar -xzf "$work/tokei.crate" -C "$work"
cp ../assurance/tokei/Cargo.lock "$work/tokei-15.0.0/Cargo.lock"
cargo +1.99.1 install --locked --path "$work/tokei-15.0.0"
cargo fetch --locked
cargo fetch --locked --manifest-path ../assurance/domain_arithmetic/Cargo.toml
cargo dylint --path ../assurance/domain_arithmetic --fail-on-no-libraries --no-deps -p demo-core -p 'demo-engine-*' -- --locked --offline
cargo xtask ci
```

The supplied Tokei lock replaces the published dependency set containing yanked `crossbeam-channel` 0.5.13. Provision the driver once with network access. CI runs offline.
