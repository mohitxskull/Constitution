//! Root inventory and policy binding.
use crate::error::Error;
use std::{fs, path::Path};
/// Allowed root entries under the closed-world anatomy (`[ARCH-06]`).
const ALLOWED_ROOT_ENTRIES: &[&str] = &[
    ".cargo",
    ".git",
    ".gitignore",
    "AGENTS.md",
    "CHANGELOG.md",
    "CONSTITUTION.md",
    "Cargo.lock",
    "Cargo.toml",
    "README.md",
    "assurance",
    "benches",
    "bins",
    "clippy.toml",
    "crates",
    "deny.toml",
    "deploy",
    "fixtures",
    "fuzz",
    "rust-toolchain.toml",
    "rustfmt.toml",
    "supply-chain",
    "target",
    "vendor",
    "xtask",
];

/// Verify root contains only whitelisted entries and zero `docs/` directory (`[ARCH-06]`).
pub fn check_closed_root(root: &Path) -> Result<(), Error> {
    let entries = fs::read_dir(root).map_err(|err| {
        Error::gate(
            "ARCH-06",
            format!("read root failed: {err}"),
            "check root path",
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| {
            Error::gate(
                "ARCH-06",
                format!("dir entry error: {err}"),
                "check root permissions",
            )
        })?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !ALLOWED_ROOT_ENTRIES.contains(&name_str.as_ref()) {
            return Err(Error::gate(
                "ARCH-06",
                format!("unlisted root entry `{name_str}`"),
                "remove stray file/folder or move under an approved §1.2 directory",
            ));
        }
    }
    Ok(())
}

/// Verify `CONSTITUTION.md` header version matches `xtask`'s pinned version (`[CHAR-03]`).
pub fn check_constitution_version(root: &Path, pinned_version: &str) -> Result<(), Error> {
    let path = root.join("CONSTITUTION.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "CHAR-03",
            format!("missing CONSTITUTION.md: {err}"),
            "copy CONSTITUTION.md to repository root",
        )
    })?;
    let expected = format!("**Version:** {pinned_version} ");
    if !content
        .lines()
        .take(10)
        .any(|line| line.contains(&expected))
    {
        return Err(Error::gate(
            "CHAR-03",
            format!("CONSTITUTION.md version does not match xtask pin `{pinned_version}`"),
            "update CONSTITUTION_VERSION in xtask/src/main.rs to match CONSTITUTION.md",
        ));
    }
    Ok(())
}

/// Verify `AGENTS.md` stays minimal (`<= 5` lines) and points to `CONSTITUTION.md` (`[ARCH-08]`).
pub fn check_agents_pointer(root: &Path) -> Result<(), Error> {
    let path = root.join("AGENTS.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "ARCH-08",
            format!("missing AGENTS.md: {err}"),
            "create a 3-line AGENTS.md pointing to CONSTITUTION.md",
        )
    })?;
    let line_count = content.lines().count();
    if line_count > 5 || !content.contains("CONSTITUTION.md") {
        return Err(Error::gate(
            "ARCH-08",
            format!(
                "AGENTS.md must be <= 5 lines and reference CONSTITUTION.md (found {line_count} lines)"
            ),
            "keep AGENTS.md as a 3-line binding pointer to CONSTITUTION.md",
        ));
    }
    Ok(())
}

/// Verify root `README.md` stays within 50 lines (`[BUD-01]`).
pub fn check_readme_budget(root: &Path) -> Result<(), Error> {
    let path = root.join("README.md");
    let content = fs::read_to_string(&path).map_err(|err| {
        Error::gate(
            "ARCH-08",
            format!("missing README.md: {err}"),
            "create concise root README.md",
        )
    })?;
    let line_count = content.lines().count();
    if line_count > 50 {
        return Err(Error::gate(
            "BUD-01",
            format!("README.md has {line_count} lines (> 50 ceiling)"),
            "move prose into Rust `//!` headers",
        ));
    }
    Ok(())
}

/// Verify every rule and section reference in `CONSTITUTION.md` resolves (`[CHAR-03]`).
///
/// Invariant and hazard IDs (`INV-*`, `HAZ-*`) are defined per adopting repository.
pub fn check_constitution_integrity(root: &Path) -> Result<(), Error> {
    let content = fs::read_to_string(root.join("CONSTITUTION.md")).map_err(|err| {
        Error::gate(
            "CHAR-03",
            format!("read CONSTITUTION.md failed: {err}"),
            "copy CONSTITUTION.md to repository root",
        )
    })?;
    let inventory = inventory(&content)?;
    check_toc(&content, &inventory)?;
    check_rule_references(&content, &inventory.defined)?;
    check_section_references(&content, &inventory.sections)
}

struct Inventory {
    defined: std::collections::BTreeSet<String>,
    sections: std::collections::BTreeSet<String>,
    anchors: std::collections::BTreeSet<String>,
    toc: Vec<String>,
}

fn inventory(content: &str) -> Result<Inventory, Error> {
    let mut inventory = Inventory {
        defined: std::collections::BTreeSet::new(),
        sections: std::collections::BTreeSet::new(),
        anchors: std::collections::BTreeSet::new(),
        toc: Vec::new(),
    };
    for line in content.lines() {
        for fragment in line.split("**[").skip(1) {
            let Some(end) = fragment.find(']') else {
                continue;
            };
            let rule = fragment.get(..end).unwrap_or("").to_owned();
            if !inventory.defined.insert(rule.clone()) {
                return Err(Error::gate(
                    "CHAR-03",
                    format!("duplicate rule definition [{rule}]"),
                    "keep each rule ID defined exactly once ([GOV-06])",
                ));
            }
        }
        if line.starts_with('#') {
            let heading = line.trim_start_matches('#').trim();
            let token = heading
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches('.');
            if !token.is_empty() && token.chars().all(|ch| ch.is_ascii_digit() || ch == '.') {
                inventory.sections.insert(token.to_owned());
            }
            inventory.anchors.insert(anchor(heading));
        } else if line.starts_with("- [")
            && let Some(start) = line.find("](#")
        {
            let rest = line.get(start.saturating_add(3)..).unwrap_or("");
            inventory
                .toc
                .push(rest.split(')').next().unwrap_or("").to_owned());
        }
    }
    Ok(inventory)
}

fn check_toc(content: &str, inventory: &Inventory) -> Result<(), Error> {
    for target in &inventory.toc {
        if !inventory.anchors.contains(target) {
            return Err(Error::gate(
                "CHAR-03",
                format!("table-of-contents anchor `#{target}` has no heading"),
                "fix the anchor or heading ([GOV-06])",
            ));
        }
    }
    if inventory.toc.is_empty() {
        return Ok(());
    }
    for line in content.lines() {
        if let Some(heading) = line.strip_prefix("## ")
            && heading.trim() != "Table of Contents"
            && !inventory.toc.contains(&anchor(heading))
        {
            return Err(Error::gate(
                "CHAR-03",
                format!("heading `{heading}` is missing from the table of contents"),
                "add the section link ([GOV-06])",
            ));
        }
    }
    Ok(())
}

fn check_rule_references(
    content: &str,
    defined: &std::collections::BTreeSet<String>,
) -> Result<(), Error> {
    for word in content.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')) {
        if let Some((prefix, number)) = word.rsplit_once('-')
            && prefix.len() >= 2
            && prefix
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch == '-')
            && !prefix.starts_with("INV")
            && !prefix.starts_with("HAZ")
            && number.len() == 2
            && number.chars().all(|ch| ch.is_ascii_digit())
            && !defined.contains(word)
        {
            return Err(Error::gate(
                "CHAR-03",
                format!("undefined rule reference [{word}]"),
                "define the rule or correct the reference",
            ));
        }
    }
    Ok(())
}

fn check_section_references(
    content: &str,
    sections: &std::collections::BTreeSet<String>,
) -> Result<(), Error> {
    for fragment in content.split('§').skip(1) {
        let reference: String = fragment
            .chars()
            .take_while(|ch| ch.is_ascii_digit() || *ch == '.')
            .collect();
        let reference = reference.trim_end_matches('.');
        if reference.is_empty() || !sections.contains(reference) {
            return Err(Error::gate(
                "CHAR-03",
                format!("undefined section reference §{reference}"),
                "correct the cross-reference",
            ));
        }
    }
    Ok(())
}

/// GitHub-style heading anchor: lowercase, punctuation dropped, spaces and hyphens kept.
fn anchor(heading: &str) -> String {
    let mut anchor = String::new();
    for ch in heading.chars().flat_map(char::to_lowercase) {
        if ch.is_ascii_alphanumeric() {
            anchor.push(ch);
        } else if (ch == ' ' || ch == '-') && !anchor.ends_with('-') {
            anchor.push('-');
        }
    }
    while anchor.contains("--") {
        anchor = anchor.replace("--", "-");
    }
    anchor.trim_matches('-').to_owned()
}
