# Repository Law

This repository develops the Critical-Systems Rust Constitution and its executable foundation. `reference/` is the proving ground: it must itself conform, and `cargo xtask new` generates standalone systems from it.

Read `./CONSTITUTION.md` before planning, writing or reviewing anything. Every change must keep `cd reference && cargo xtask verify` green. Never weaken a rule to make the reference pass; fix the reference. Reject any change that violates §22.
