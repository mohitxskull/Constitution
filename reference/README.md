# Critical-Systems Rust Reference Workspace

Reference vertical slice proving every rule in `CONSTITUTION.md` v1.6 compiles and passes its own gate.

## Commands

```bash
cargo xtask quick    # Fast inner loop: fmt, arch-gate, clippy, unit tests
cargo xtask verify   # Pre-commit gate: clippy, rustdoc, doctests, nextest, DST, deny, machete
cargo xtask ci       # Full local hermetic merge gate
```
