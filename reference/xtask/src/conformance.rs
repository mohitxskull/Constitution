//! Conformance ledger mapping every constitutional rule to owners and evidence (`[GOV-07]`).
//!
//! Each rule definition carries its enforcement owners in the first backticked tag
//! group. The ledger derives evidence status from those owners plus a manually
//! reviewed demonstration table. Every demonstrated entry must name an existing
//! workspace-relative file or a lane `xtask` implements; the ledger fails on
//! unknown owners, duplicate IDs, stale entries, missing proof paths, or
//! unregistered lanes.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;

use crate::error::{Error, ErrorKind};

/// Recognised enforcement-owner tags.
const OWNERS: &[&str] = &[
    "rustc",
    "clippy",
    "rustdoc",
    "arch-gate",
    "deny",
    "test",
    "review",
];

/// Manually reviewed rules the reference workspace demonstrates, with the proving file or lane.
pub(crate) const DEMONSTRATED: &[(&str, &str)] = &[
    ("ARCH-01", "xtask/src/gate/manifest.rs"),
    ("BLD-05", "cargo xtask reproducible"),
    ("BLD-06", "xtask/src/native.rs"),
    ("BUD-01", "xtask/src/gate/budget.rs"),
    ("CHAR-03", "xtask/src/gate/root.rs"),
    ("DEP-04", "xtask/src/gate/compile_time.rs"),
    ("DOC-03", "xtask/src/gate/traceability.rs"),
    ("GOV-04", "cargo xtask release-manifest"),
    ("GOV-06", "xtask/src/gate/root.rs"),
    ("MEM-01", "crates/engine-control/tests/it.rs"),
    ("MEM-02", "crates/core/src/arena.rs"),
    ("MEM-09", "crates/ports/src/outbox.rs"),
    ("MEM-10", "crates/test-support/src/telemetry/tests.rs"),
    ("MEM-11", "crates/adapter-sqlite/src/driver/tests.rs"),
    ("MOD-01", "xtask/src/gate/source.rs"),
    ("MOD-07", "xtask/src/gate/fixtures.rs"),
    ("MOD-08", "xtask/src/gate/artifacts.rs"),
    ("NAM-01", "xtask/src/gate/source.rs"),
    ("NUM-01", "cargo xtask semantic"),
    ("NUM-07", "crates/core/tests/it/clock_domains.rs"),
    ("SEC-06", "crates/test-support/src/telemetry/tests.rs"),
    ("SEC-07", "crates/test-support/src/metric/tests.rs"),
    ("STOR-05", "bins/migrate/tests/it/migrate.rs"),
    ("STOR-06", "crates/adapter-sqlite/src/driver/tests.rs"),
    ("STOR-07", "crates/adapter-sqlite/src/schema.rs"),
    ("VER-04", "crates/engine-control/tests/it/model.rs"),
];

/// Lanes `xtask` actually implements, accepted verbatim as demonstrated evidence.
///
/// Keep in sync with the subcommand dispatch in `main.rs`; a lane that is only
/// planned or documented must never appear here.
pub(crate) const REGISTERED_LANES: &[&str] = &[
    "cargo xtask arch-gate",
    "cargo xtask ci",
    "cargo xtask conformance",
    "cargo xtask coverage",
    "cargo xtask fuzz",
    "cargo xtask fuzz-long",
    "cargo xtask mutants",
    "cargo xtask new",
    "cargo xtask nightly",
    "cargo xtask proofs",
    "cargo xtask public-api",
    "cargo xtask quick",
    "cargo xtask release-manifest",
    "cargo xtask release-sign",
    "cargo xtask release-verify",
    "cargo xtask reproducible",
    "cargo xtask semantic",
    "cargo xtask verify",
];

/// Reference-evidence status derived for one rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Evidence {
    /// A named proof path exists or a registered lane command runs.
    Demonstrated,
    /// An owner is named but the reference has no verified proof.
    Declared,
    /// Semantic judgment is the only owner.
    ReviewOnly,
}

impl Evidence {
    /// Stable lowercase label used by the ledger output.
    const fn label(self) -> &'static str {
        match self {
            Self::Demonstrated => "demonstrated",
            Self::Declared => "declared",
            Self::ReviewOnly => "review-only",
        }
    }
}

/// Owners and evidence status for one rule.
#[derive(Debug)]
pub(crate) struct Entry {
    pub(crate) owners: Vec<&'static str>,
    pub(crate) evidence: Evidence,
}

/// Validate the conformance ledger of `CONSTITUTION.md` under `root`.
///
/// # Errors
///
/// Returns a `[GOV-07]` diagnostic for a rule without a recognised owner tag, an
/// unknown owner tag, a duplicate rule ID, a stale demonstrated-evidence entry,
/// a missing proof path, or an unregistered lane.
pub fn check(root: &Path) -> Result<(), Error> {
    validate(root, DEMONSTRATED).map(|_ledger| ())
}

/// Print the sorted conformance ledger followed by per-status summary counts.
///
/// # Errors
///
/// Returns a `[GOV-07]` diagnostic when validation fails or stdout is unwritable.
pub fn run(root: &Path) -> Result<(), Error> {
    let ledger = validate(root, DEMONSTRATED)?;
    let mut rendered = render(&ledger);
    rendered.push('\n');
    io::stdout()
        .lock()
        .write_all(rendered.as_bytes())
        .map_err(|err| {
            Error::new(
                ErrorKind::CommandFailed,
                "GOV-07",
                format!("writing the conformance ledger failed: {err}"),
                "ensure stdout is open and writable",
            )
        })
}

/// Validate `CONSTITUTION.md` under `root` against `demonstrated` and return the ledger.
///
/// # Errors
///
/// Returns a `[GOV-07]` diagnostic for a malformed rule line, a stale evidence
/// entry, a missing proof path, or an unregistered lane.
pub(crate) fn validate(
    root: &Path,
    demonstrated: &[(&str, &str)],
) -> Result<BTreeMap<String, Entry>, Error> {
    let content = read_constitution(root)?;
    let rules = parse(&content)?;
    check_demonstrated(root, &rules, demonstrated)?;
    Ok(ledger(rules, demonstrated))
}

fn read_constitution(root: &Path) -> Result<String, Error> {
    let path = root.join("CONSTITUTION.md");
    fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "GOV-07",
            format!("cannot read {}: {err}", path.display()),
            "copy CONSTITUTION.md to the repository root",
        )
    })
}

fn parse(content: &str) -> Result<BTreeMap<String, Vec<&'static str>>, Error> {
    let mut rules = BTreeMap::new();
    for line in content.lines() {
        let Some((id, group)) = rule_line(line) else {
            continue;
        };
        let owners = match group {
            Some(group) => parse_owners(id, group)?,
            None => return Err(missing_owner(id)),
        };
        if rules.insert(id.to_owned(), owners).is_some() {
            return Err(duplicate(id));
        }
    }
    Ok(rules)
}

/// Split a rule definition line into its ID and first backticked tag group.
fn rule_line(line: &str) -> Option<(&str, Option<&str>)> {
    let rest = line.strip_prefix("- **[")?;
    let (id, after) = rest.split_once(']')?;
    let group = after
        .trim_start()
        .strip_prefix('`')
        .and_then(|quoted| quoted.split_once('`'))
        .map(|(group, _tail)| group);
    Some((id, group))
}

fn parse_owners(id: &str, group: &str) -> Result<Vec<&'static str>, Error> {
    let mut owners = Vec::new();
    let mut rest = group;
    while let Some(fragment) = rest.strip_prefix('[') {
        let Some((tag, tail)) = fragment.split_once(']') else {
            return Err(malformed_owner(id, group));
        };
        let Some(owner) = OWNERS.iter().find(|owner| **owner == tag) else {
            return Err(unknown_owner(id, tag));
        };
        if !owners.contains(owner) {
            owners.push(*owner);
        }
        rest = tail;
    }
    if !rest.is_empty() {
        return Err(malformed_owner(id, group));
    }
    if owners.is_empty() {
        return Err(missing_owner(id));
    }
    Ok(owners)
}

fn check_demonstrated(
    root: &Path,
    rules: &BTreeMap<String, Vec<&'static str>>,
    demonstrated: &[(&str, &str)],
) -> Result<(), Error> {
    for (id, proof) in demonstrated {
        if !rules.contains_key(*id) {
            return Err(stale_entry(id, proof));
        }
        check_proof(root, id, proof)?;
    }
    Ok(())
}

/// A proof is a registered lane command or an existing regular file under `root`.
fn check_proof(root: &Path, id: &str, proof: &str) -> Result<(), Error> {
    if proof.starts_with("cargo ") {
        return if REGISTERED_LANES.contains(&proof) {
            Ok(())
        } else {
            Err(unregistered_lane(id, proof))
        };
    }
    let relative = Path::new(proof);
    if relative.is_absolute() {
        return Err(missing_proof(id, proof));
    }
    match fs::metadata(root.join(relative)) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        _ => Err(missing_proof(id, proof)),
    }
}

fn ledger(
    rules: BTreeMap<String, Vec<&'static str>>,
    demonstrated: &[(&str, &str)],
) -> BTreeMap<String, Entry> {
    rules
        .into_iter()
        .map(|(id, owners)| {
            let evidence = if demonstrated
                .iter()
                .any(|(proof_id, _)| *proof_id == id.as_str())
            {
                Evidence::Demonstrated
            } else if owners.len() == 1 && owners.first() == Some(&"review") {
                Evidence::ReviewOnly
            } else {
                Evidence::Declared
            };
            (id, Entry { owners, evidence })
        })
        .collect()
}

fn render(ledger: &BTreeMap<String, Entry>) -> String {
    let mut lines: Vec<String> = ledger
        .iter()
        .map(|(id, entry)| {
            format!(
                "{id} owners={} evidence={}",
                entry.owners.join(","),
                entry.evidence.label()
            )
        })
        .collect();
    lines.push(summary(ledger));
    lines.join("\n")
}

fn summary(ledger: &BTreeMap<String, Entry>) -> String {
    let mut parts = Vec::new();
    for status in ["demonstrated", "declared", "review-only"] {
        let count = ledger
            .values()
            .filter(|entry| entry.evidence.label() == status)
            .count();
        parts.push(format!("{status}={count}"));
    }
    format!("summary {} total={}", parts.join(" "), ledger.len())
}

fn missing_owner(id: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("rule [{id}] declares no enforcement owner tag"),
        "append a backticked group such as `[arch-gate]` or `[review]` after the rule ID",
    )
}

fn unknown_owner(id: &str, tag: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("rule [{id}] declares unknown enforcement owner [{tag}]"),
        format!("use one of {}", OWNERS.join(", ")),
    )
}

fn malformed_owner(id: &str, group: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("rule [{id}] has malformed owner group `{group}`"),
        "write each owner as a bracketed tag, e.g. `[rustc][arch-gate]`",
    )
}

fn duplicate(id: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("duplicate conformance rule ID [{id}]"),
        "keep each rule ID defined exactly once ([GOV-06], [GOV-07])",
    )
}

fn stale_entry(id: &str, proof: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("stale demonstrated entry [{id}] -> `{proof}`: rule is not defined"),
        "remove the stale entry or restore the rule in CONSTITUTION.md",
    )
}

fn missing_proof(id: &str, proof: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!(
            "demonstrated entry [{id}] -> `{proof}`: proof path is not an existing regular file \
             relative to the workspace root"
        ),
        "point the entry at a file under the reference workspace root or remove it",
    )
}

fn unregistered_lane(id: &str, proof: &str) -> Error {
    Error::gate(
        "GOV-07",
        format!("demonstrated entry [{id}] -> `{proof}`: lane is not registered"),
        format!("use one of {}", REGISTERED_LANES.join(", ")),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn fixture(label: &str, body: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("conformance_ledger_{label}_{}", std::process::id()));
        let _existed = fs::remove_dir_all(&dir).is_ok();
        fs::create_dir_all(&dir).expect("create fixture directory");
        fs::write(dir.join("CONSTITUTION.md"), body).expect("write fixture constitution");
        dir
    }

    fn ledger_for(
        label: &str,
        body: &str,
        demonstrated: &[(&str, &str)],
    ) -> Result<BTreeMap<String, Entry>, Error> {
        let dir = fixture(label, body);
        let result = validate(&dir, demonstrated);
        fs::remove_dir_all(&dir).expect("remove fixture directory");
        result
    }

    #[test]
    fn needle_missing_owner_tag_rejected() {
        let err = ledger_for("missing", "- **[ABC-01]** no owner\n", &[])
            .expect_err("missing owner must fail");
        assert!(
            err.to_string().contains("no enforcement owner tag"),
            "{err}"
        );
    }

    #[test]
    fn needle_unknown_owner_tag_rejected() {
        let err = ledger_for("unknown", "- **[ABC-01] `[wat]` unknown\n", &[])
            .expect_err("unknown owner must fail");
        assert!(
            err.to_string().contains("unknown enforcement owner [wat]"),
            "{err}"
        );
    }

    #[test]
    fn needle_stale_demonstrated_entry_rejected() {
        let err = ledger_for(
            "stale",
            "- **[ABC-01] `[review]` rule\n",
            &[("ZZZ-99", "gone.rs")],
        )
        .expect_err("stale evidence must fail");
        assert!(
            err.to_string()
                .contains("stale demonstrated entry [ZZZ-99]"),
            "{err}"
        );
    }

    #[test]
    fn needle_missing_proof_path_rejected() {
        let err = ledger_for(
            "missing_proof",
            "- **[ABC-01] `[test]` proven\n",
            &[("ABC-01", "crates/gone/src/lib.rs")],
        )
        .expect_err("missing proof path must fail");
        assert!(err.to_string().contains("proof path"), "{err}");
    }

    #[test]
    fn needle_unregistered_lane_rejected() {
        let err = ledger_for(
            "unknown_lane",
            "- **[ABC-01] `[test]` proven\n",
            &[("ABC-01", "cargo xtask imaginary")],
        )
        .expect_err("unregistered lane must fail");
        assert!(err.to_string().contains("lane is not registered"), "{err}");
    }

    #[test]
    fn needle_duplicate_rule_id_rejected() {
        let body = "- **[ABC-01] `[test]` one\n- **[ABC-01] `[test]` two\n";
        let err = ledger_for("duplicate", body, &[]).expect_err("duplicate ID must fail");
        assert!(
            err.to_string()
                .contains("duplicate conformance rule ID [ABC-01]"),
            "{err}"
        );
    }

    #[test]
    fn review_only_rule_is_review_only() {
        let ledger = ledger_for("review_only", "- **[ABC-01] `[review]` reviewed\n", &[])
            .expect("valid constitution");
        assert_eq!(
            ledger.get("ABC-01").map(|entry| entry.evidence),
            Some(Evidence::ReviewOnly)
        );
    }

    #[test]
    fn arch_gate_only_rule_is_declared() {
        let ledger = ledger_for("arch_gate", "- **[ABC-01] `[arch-gate]` gated\n", &[])
            .expect("valid constitution");
        assert_eq!(
            ledger.get("ABC-01").map(|entry| entry.evidence),
            Some(Evidence::Declared)
        );
    }

    #[test]
    fn valid_rules_derive_owners_and_evidence() {
        let body = "- **[ABC-01] `[rustc][arch-gate]` declared\n\
                    - **[ABC-02] `[review]` reviewed\n\
                    - **[ABC-03] `[arch-gate][review]` demonstrated by path\n\
                    - **[ABC-04] `[test]` demonstrated by lane\n";
        let dir = fixture("valid", body);
        fs::create_dir_all(dir.join("proof")).expect("create proof directory");
        fs::write(dir.join("proof/evidence.rs"), "// proof\n").expect("write proof file");
        let ledger = validate(
            &dir,
            &[
                ("ABC-03", "proof/evidence.rs"),
                ("ABC-04", "cargo xtask conformance"),
            ],
        )
        .expect("valid constitution");
        fs::remove_dir_all(&dir).expect("remove fixture directory");
        let declared = ledger.get("ABC-01").expect("ABC-01 entry");
        assert_eq!(declared.owners, ["rustc", "arch-gate"]);
        assert_eq!(declared.evidence, Evidence::Declared);
        assert_eq!(
            ledger.get("ABC-02").map(|entry| entry.evidence),
            Some(Evidence::ReviewOnly)
        );
        assert_eq!(
            ledger.get("ABC-03").map(|entry| entry.evidence),
            Some(Evidence::Demonstrated)
        );
        assert_eq!(
            ledger.get("ABC-04").map(|entry| entry.evidence),
            Some(Evidence::Demonstrated)
        );
    }
}
