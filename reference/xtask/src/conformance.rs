//! Conformance ledger mapping every constitutional rule to owners and evidence (`[GOV-07]`).
//!
//! Each rule definition carries its enforcement owners in the first backticked tag
//! group. The ledger derives evidence status from those owners plus a manually
//! reviewed demonstration table, and fails on unknown owners, duplicate IDs, or
//! stale evidence entries.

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
    ("CHAR-03", "xtask/src/gate/root.rs"),
    ("MOD-01", "xtask/src/gate/source.rs"),
    ("MOD-07", "xtask/src/gate/fixtures.rs"),
    ("MOD-08", "xtask/src/gate/artifacts.rs"),
    ("MEM-01", "crates/engine-control/tests/it.rs"),
    ("MEM-02", "crates/core/src/arena.rs"),
    ("MEM-10", "crates/test-support/src/telemetry/tests.rs"),
    ("DOC-03", "xtask/src/gate/traceability.rs"),
    ("BLD-05", "cargo xtask reproducible"),
    ("GOV-06", "xtask/src/gate/root.rs"),
];

/// Reference-evidence status derived for one rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Evidence {
    /// A named file or lane proves the rule.
    Demonstrated,
    /// At least one executable owner enforces the rule.
    Enforced,
    /// Semantic judgment is the only owner.
    ReviewOnly,
}

impl Evidence {
    /// Stable lowercase label used by the ledger output.
    const fn label(self) -> &'static str {
        match self {
            Self::Demonstrated => "demonstrated",
            Self::Enforced => "enforced",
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
/// unknown owner tag, a duplicate rule ID, or a stale demonstrated-evidence entry.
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
/// Returns a `[GOV-07]` diagnostic for a malformed rule line or stale evidence entry.
pub(crate) fn validate(
    root: &Path,
    demonstrated: &[(&str, &str)],
) -> Result<BTreeMap<String, Entry>, Error> {
    let content = read_constitution(root)?;
    let rules = parse(&content)?;
    check_demonstrated(&rules, demonstrated)?;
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
    rules: &BTreeMap<String, Vec<&'static str>>,
    demonstrated: &[(&str, &str)],
) -> Result<(), Error> {
    for (id, proof) in demonstrated {
        if !rules.contains_key(*id) {
            return Err(Error::gate(
                "GOV-07",
                format!("stale demonstrated entry [{id}] -> `{proof}`: rule is not defined"),
                "remove the stale entry or restore the rule in CONSTITUTION.md",
            ));
        }
    }
    Ok(())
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
                Evidence::Enforced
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
    for status in ["demonstrated", "enforced", "review-only"] {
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
    fn valid_rules_derive_owners_and_evidence() {
        let body = "- **[ABC-01] `[rustc][arch-gate]` enforced\n\
                    - **[ABC-02] `[review]` reviewed\n\
                    - **[ABC-03] `[arch-gate][review]` demonstrated\n";
        let ledger = ledger_for("valid", body, &[("ABC-03", "xtask/src/conformance.rs")])
            .expect("valid constitution");
        let enforced = ledger.get("ABC-01").expect("ABC-01 entry");
        assert_eq!(enforced.owners, ["rustc", "arch-gate"]);
        assert_eq!(enforced.evidence, Evidence::Enforced);
        assert_eq!(
            ledger.get("ABC-02").map(|entry| entry.evidence),
            Some(Evidence::ReviewOnly)
        );
        assert_eq!(
            ledger.get("ABC-03").map(|entry| entry.evidence),
            Some(Evidence::Demonstrated)
        );
    }
}
