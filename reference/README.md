# Critical-Systems Rust Reference Workspace

Reference vertical slice proving every rule in `CONSTITUTION.md` v1.5 compiles and passes its own gate.

## Commands

```bash
cargo xtask quick    # Fast inner loop: fmt, clippy, arch-gate, unit tests
cargo xtask verify   # Full pre-commit gate: clippy, rustdoc, doctests, nextest, DST, deny, machete
```
