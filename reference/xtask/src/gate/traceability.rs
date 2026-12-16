//! Hazard and invariant traceability (`[DOC-03]`).
//!
//! Declarations come from inner `//!` docs in production source only. Citations come from
//! the doc comments of `#[test]` and `#[kani::proof]` functions. Positive/fault
//! classification stays review.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use syn::visit::{self, Visit};
use syn::{Attribute, Expr, ItemFn, ItemMod, Lit, Meta};

use crate::error::Error;

#[derive(Default)]
struct Inventory {
    declared: BTreeMap<String, PathBuf>,
    tested: BTreeSet<String>,
    cited: BTreeSet<String>,
    hazard_controls: BTreeSet<String>,
}

/// Every declared hazard/invariant is cited and every citation resolves.
pub fn check(files: &[PathBuf]) -> Result<(), Error> {
    let mut inventory = Inventory::default();
    for path in files {
        let source = fs::read_to_string(path).map_err(|err| error(path, &err.to_string()))?;
        let file = syn::parse_file(&source).map_err(|err| {
            error(
                path,
                &format!("{}:{} {err}", path.display(), err.span().start().line),
            )
        })?;
        let mut collector = Collector {
            path,
            inventory: &mut inventory,
            production: !is_test_source(path),
            test_modules: 0,
        };
        collector.visit_file(&file);
    }
    validate(&inventory)
}

/// Test sources may cite IDs but never declare them: `tests/` trees and `tests.rs` files.
fn is_test_source(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == "tests.rs")
        || path.components().any(|part| part.as_os_str() == "tests")
}

fn validate(inventory: &Inventory) -> Result<(), Error> {
    for (id, path) in &inventory.declared {
        if !inventory.tested.contains(id) {
            return Err(error(
                path,
                &format!("declared [{id}] is not cited by any test or proof"),
            ));
        }
        if id.starts_with("HAZ-") && !inventory.hazard_controls.contains(id) {
            return Err(error(
                path,
                &format!("hazard [{id}] does not cite a controlling [INV-*]"),
            ));
        }
    }
    for id in &inventory.cited {
        if !inventory.declared.contains_key(id) {
            return Err(error(
                Path::new("CONSTITUTION.md"),
                &format!("cited [{id}] is not declared anywhere"),
            ));
        }
    }
    Ok(())
}

fn error(path: &Path, detail: &str) -> Error {
    Error::gate(
        "DOC-03",
        format!("{}: {detail}", path.display()),
        "declare the ID in a //! invariant header and cite it from a test or proof",
    )
}

struct Collector<'a> {
    path: &'a Path,
    inventory: &'a mut Inventory,
    /// Whether this file is production source allowed to declare IDs.
    production: bool,
    /// Nested `#[cfg(test)]` module depth; declarations inside are test-only.
    test_modules: usize,
}

impl Collector<'_> {
    fn record(&mut self, text: &str, inner: bool) {
        let ids: Vec<&str> = identifiers(text).collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.inventory.cited.insert((*id).to_owned());
        }
        if !inner || !self.production || self.test_modules > 0 {
            return;
        }
        for id in &ids {
            self.inventory
                .declared
                .entry((*id).to_owned())
                .or_insert_with(|| self.path.to_path_buf());
        }
        if ids.iter().any(|id| id.starts_with("HAZ-"))
            && ids.iter().any(|id| id.starts_with("INV-"))
        {
            for id in ids.iter().filter(|id| id.starts_with("HAZ-")) {
                self.inventory.hazard_controls.insert((*id).to_owned());
            }
        }
    }

    fn record_tested(&mut self, attrs: &[Attribute]) {
        for attr in attrs {
            let Some(text) = doc_text(attr) else {
                continue;
            };
            for id in identifiers(&text) {
                self.inventory.tested.insert(id.to_owned());
            }
        }
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_attribute(&mut self, node: &'ast Attribute) {
        if let Some(text) = doc_text(node) {
            let inner = matches!(node.style, syn::AttrStyle::Inner(_));
            self.record(&text, inner);
        }
        visit::visit_attribute(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast ItemFn) {
        if node.attrs.iter().any(is_test_or_proof) {
            self.record_tested(&node.attrs);
        }
        visit::visit_item_fn(self, node);
    }

    fn visit_item_mod(&mut self, node: &'ast ItemMod) {
        if !node.attrs.iter().any(cfg_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }
}

fn cfg_test(attr: &Attribute) -> bool {
    attr.path().is_ident("cfg")
        && attr
            .parse_args::<syn::Ident>()
            .is_ok_and(|name| name == "test")
}

fn is_test_or_proof(attr: &Attribute) -> bool {
    if attr.path().is_ident("test") {
        return true;
    }
    let mut segments = attr.path().segments.iter();
    segments.next().is_some_and(|part| part.ident == "kani")
        && segments.next().is_some_and(|part| part.ident == "proof")
}

fn doc_text(attr: &Attribute) -> Option<String> {
    if !attr.path().is_ident("doc") {
        return None;
    }
    let Meta::NameValue(named) = &attr.meta else {
        return None;
    };
    let Expr::Lit(literal) = &named.value else {
        return None;
    };
    let Lit::Str(text) = &literal.lit else {
        return None;
    };
    Some(text.value())
}

fn identifiers(text: &str) -> impl Iterator<Item = &str> {
    text.split('[').skip(1).filter_map(|fragment| {
        let end = fragment.find(']')?;
        let id = fragment.get(..end)?;
        let well_formed = (id.starts_with("INV-") || id.starts_with("HAZ-"))
            && id
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '-')
            && id
                .rsplit('-')
                .next()
                .is_some_and(|tail| tail.len() == 2 && tail.chars().all(|ch| ch.is_ascii_digit()));
        well_formed.then_some(id)
    })
}
