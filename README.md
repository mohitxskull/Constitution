# Critical-Systems Rust Codebase Constitution

**[CONSTITUTION.md](./CONSTITUTION.md)** (v6.0) is a single-file, high-assurance Rust architecture, safety, compile-speed, and code-quality law for mission-critical systems, backed by a compiling **[reference/](./reference/)** workspace proving every rule passes its own gate.

## 10-Second Adoption

Copy `CONSTITUTION.md` into your repository root and bind coding agents automatically via `AGENTS.md`:

```bash
cp /path/to/CONSTITUTION.md ./CONSTITUTION.md

cat > AGENTS.md << 'EOF'
# Repository Law
All architecture, planning, code changes, refactoring, and reviews in this repository are strictly governed by `./CONSTITUTION.md`.
Read `./CONSTITUTION.md` before planning, writing, or reviewing code; resolve every decision by its §0.3 protocols and reject any change that violates §22.
EOF

ln -sf AGENTS.md CLAUDE.md
```

## Verify the Reference Court

```bash
cd reference
cargo xtask quick     # fmt, arch-gate, clippy -D warnings, workspace tests
cargo xtask verify    # per-binary clippy, rustdoc --document-private-items, doctests, nextest, DST, deny, machete
```

## Operational Prompts

- **Plan (`§0.3` / `[CHAR-07]`):** `Read CONSTITUTION.md. Author the compiling .rs specification skeleton (L0 //! # Glossary, //! # Threat Model, //! # Resource Budget, state transition matrices, [INV-*] IDs, documented signatures) passing cargo doc --workspace --no-deps --document-private-items before writing function bodies.`
- **Converge (`§0.3` / `[CHAR-08]`):** `Bring this repo to Stage 3 compliance with CONSTITUTION.md bottom-up (L0 -> L1 -> L2a || L2b -> L3 + xtask/arch-gate) until cargo xtask ci exits 0 offline with zero warnings and all 25 §22 checks pass.`
- **Audit (`§22`):** `Act as an independent adversarial reviewer against CONSTITUTION.md. Cite every defect as [RULE-ID] path:line — failure mode — required fix and certify all 25 items in §22.`
