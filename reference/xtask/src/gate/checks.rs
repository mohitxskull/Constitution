//! Static checks that precede dependency resolution: workspace build configuration
//! (`[BLD-02]`), `L0`/`L1`/`L2b` feature and trait isolation (`[ARCH-09]`, `[SAFE-13]`),
//! and the best-effort named-literal audit (`[NUM-06]`).
//!
//! These were separate modules; the `[MOD-04]` twelve-entry cap on `gate/` keeps them
//! together. Each section keeps its own rule and diagnostics.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{BinOp, Expr, Lit, Meta, Pat, Token, UnOp};
use toml::{Table, Value};

use crate::error::Error;

// ---------------------------------------------------------------------------
// Workspace build profiles and static parallel linker (`[BLD-02]`).
//
// Shell `RUSTFLAGS` cannot be inspected from the tree; the gate instead proves the
// static `.cargo/config.toml` carries the linker flags so CLI and rust-analyzer share
// one `target/`.
// ---------------------------------------------------------------------------

fn build_invalid(path: &Path, detail: impl std::fmt::Display) -> Error {
    Error::gate(
        "BLD-02",
        format!("{}: {detail}", path.display()),
        "apply the §12 tuned profiles and static linker configuration",
    )
}

fn read_table(path: &Path) -> Result<Table, Error> {
    fs::read_to_string(path)
        .map_err(|err| build_invalid(path, err))?
        .parse()
        .map_err(|err| build_invalid(path, err))
}

fn lookup<'a>(table: &'a Table, key: &[&str]) -> Option<&'a Value> {
    let (first, rest) = key.split_first()?;
    let value = table.get(*first)?;
    if rest.is_empty() {
        return Some(value);
    }
    value.as_table().and_then(|inner| lookup(inner, rest))
}

fn require_text(table: &Table, path: &Path, key: &[&str], expected: &str) -> Result<(), Error> {
    match lookup(table, key).and_then(Value::as_str) {
        Some(found) if found == expected => Ok(()),
        found => Err(build_invalid(
            path,
            format!("`{}` is {found:?}, expected `{expected}`", key.join(".")),
        )),
    }
}

fn require_integer(table: &Table, path: &Path, key: &[&str], expected: i64) -> Result<(), Error> {
    match lookup(table, key).and_then(Value::as_integer) {
        Some(found) if found == expected => Ok(()),
        found => Err(build_invalid(
            path,
            format!("`{}` is {found:?}, expected {expected}", key.join(".")),
        )),
    }
}

fn require_flag(table: &Table, path: &Path, key: &[&str], expected: bool) -> Result<(), Error> {
    match lookup(table, key).and_then(Value::as_bool) {
        Some(found) if found == expected => Ok(()),
        found => Err(build_invalid(
            path,
            format!("`{}` is {found:?}, expected {expected}", key.join(".")),
        )),
    }
}

/// Enforce the tuned dev/test profiles and the static linker flags exactly.
pub(super) fn check_build_config(root: &Path) -> Result<(), Error> {
    let manifest = root.join("Cargo.toml");
    let workspace = read_table(&manifest)?;
    let profile = workspace
        .get("profile")
        .and_then(Value::as_table)
        .ok_or_else(|| build_invalid(&manifest, "missing [profile] tables"))?;
    require_text(profile, &manifest, &["dev", "debug"], "line-tables-only")?;
    require_text(profile, &manifest, &["dev", "split-debuginfo"], "unpacked")?;
    require_integer(profile, &manifest, &["dev", "package", "*", "opt-level"], 2)?;
    require_flag(profile, &manifest, &["dev", "package", "*", "debug"], false)?;
    require_text(profile, &manifest, &["release", "panic"], "abort")?;
    require_text(profile, &manifest, &["release", "lto"], "thin")?;
    require_integer(profile, &manifest, &["release", "codegen-units"], 1)?;
    require_flag(profile, &manifest, &["release", "overflow-checks"], true)?;
    let config_path = root.join(".cargo/config.toml");
    let config = read_table(&config_path)?;
    check_linker(&config_path, &config)
}

fn check_linker(path: &Path, config: &Table) -> Result<(), Error> {
    let targets = config
        .get("target")
        .and_then(Value::as_table)
        .ok_or_else(|| build_invalid(path, "missing [target.<triple>] linker tables"))?;
    let mut configured = false;
    for (triple, value) in targets {
        let target = value
            .as_table()
            .ok_or_else(|| build_invalid(path, format!("target `{triple}` is not a table")))?;
        let linker = target.get("linker");
        let rustflags = target.get("rustflags");
        if linker.is_none() && rustflags.is_none() {
            continue;
        }
        configured = true;
        if linker.and_then(Value::as_str) != Some("cc") {
            return Err(build_invalid(
                path,
                format!("target `{triple}` must set linker = \"cc\""),
            ));
        }
        let flags = rustflags.and_then(flag_text).ok_or_else(|| {
            build_invalid(path, format!("target `{triple}` rustflags must be strings"))
        })?;
        if !static_linker(&flags) {
            return Err(build_invalid(
                path,
                format!(
                    "target `{triple}` rustflags `{flags}` lack `-C link-arg=-fuse-ld=<mold|wild|lld>`"
                ),
            ));
        }
    }
    if !configured {
        return Err(build_invalid(
            path,
            "no target configures a static parallel linker",
        ));
    }
    Ok(())
}

fn flag_text(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Array(items) => {
            let parts: Option<Vec<&str>> = items.iter().map(Value::as_str).collect();
            parts.map(|parts| parts.join(" "))
        }
        _ => None,
    }
}

fn static_linker(flags: &str) -> bool {
    ["mold", "wild", "lld"]
        .iter()
        .any(|linker| flags.contains(&format!("link-arg=-fuse-ld={linker}")))
}

// ---------------------------------------------------------------------------
// Layer isolation (`[ARCH-09]`, `[SAFE-13]`).
//
// `L0`/`L1`/`L2b` are synchronous and feature-free: no `cfg(feature)`, no `async fn`,
// and no silent no-op default trait methods.
// ---------------------------------------------------------------------------

/// `L0 core`, `L1 ports` and `L2b engine-*`: synchronous, feature-free layers.
fn synchronous_crate(name: &str) -> bool {
    name == "core" || name == "ports" || name.starts_with("engine-")
}

/// Enforce the `L0`/`L1`/`L2b` feature, float and trait discipline on a parsed file.
pub(super) fn check_layers(path: &Path, file: &syn::File) -> Result<(), Error> {
    if !super::syntax::in_crate(path, synchronous_crate) {
        return Ok(());
    }
    let mut rules = LayerRules {
        path,
        error: None,
        fp_profile: documents_fp_profile(&file.attrs),
        test_modules: 0,
        test_source: test_source(path),
    };
    rules.visit_file(file);
    rules.error.map_or(Ok(()), Err)
}

/// Whether inner docs declare the deterministic floating-point profile `[NUM-08]` requires.
fn documents_fp_profile(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| {
        attr.path().is_ident("doc")
            && matches!(&attr.meta, Meta::NameValue(named)
                if matches!(&named.value, Expr::Lit(lit)
                    if matches!(&lit.lit, Lit::Str(text) if text.value().contains("Floating-Point Profile"))))
    })
}

struct LayerRules<'a> {
    path: &'a Path,
    error: Option<Error>,
    /// Inner docs declare a deterministic floating-point profile (`[NUM-08]`).
    fp_profile: bool,
    /// Nested `#[cfg(test)]` module depth: test floats are not production code.
    test_modules: usize,
    /// Integration-test source under `tests/`: test floats are not production code.
    test_source: bool,
}

impl LayerRules<'_> {
    fn reject(&mut self, span: Span, rule: &'static str, detail: &str, fix: &str) {
        if self.error.is_none() {
            self.error = Some(Error::gate(
                rule,
                format!("{}:{} {detail}", self.path.display(), span.start().line),
                fix,
            ));
        }
    }

    /// Whether float syntax is production code that `[NUM-08]` governs.
    fn floats_governed(&self) -> bool {
        !self.fp_profile && !self.test_source && self.test_modules == 0
    }

    /// `L0`/`L1`/`L2b` stay synchronous: async belongs to `L2a` adapters (`[SAFE-13]`).
    fn check_signature(&mut self, signature: &syn::Signature) {
        if signature.asyncness.is_some() {
            self.reject(
                signature.fn_token.span,
                "SAFE-13",
                "async fn inside an L0/L1/L2b crate",
                "keep async in L2a adapters; steps take values synchronously",
            );
        }
    }
}

impl<'ast> Visit<'ast> for LayerRules<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !node.attrs.iter().any(super::source::enables_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }

    fn visit_path_segment(&mut self, node: &'ast syn::PathSegment) {
        if self.floats_governed() {
            let name = node.ident.to_string();
            if name == "f32" || name == "f64" {
                self.reject(
                    node.ident.span(),
                    "NUM-08",
                    "floating-point type in a deterministic layer without a documented profile",
                    "declare `//! # Floating-Point Profile` or use fixed-point integer units ([NUM-03])",
                );
            }
        }
        visit::visit_path_segment(self, node);
    }

    fn visit_lit_float(&mut self, node: &'ast syn::LitFloat) {
        if self.floats_governed() {
            self.reject(
                node.span(),
                "NUM-08",
                "floating-point literal in a deterministic layer without a documented profile",
                "declare `//! # Floating-Point Profile` or use fixed-point integer units ([NUM-03])",
            );
        }
        visit::visit_lit_float(self, node);
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        let meta = &node.meta;
        let path = meta.path();
        if (path.is_ident("cfg") || path.is_ident("cfg_attr"))
            && let Meta::List(list) = meta
            && let Ok(args) = list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            && args.iter().any(mentions_feature)
        {
            self.reject(
                path.span(),
                "ARCH-09",
                "feature gate inside an L0/L1/L2b crate",
                "keep features in bins/* and adapter selection",
            );
        }
        visit::visit_attribute(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.check_signature(&node.sig);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        if let syn::ImplItem::Fn(item) = node {
            self.check_signature(&item.sig);
        }
        visit::visit_impl_item(self, node);
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        if let syn::TraitItem::Fn(item) = node {
            self.check_signature(&item.sig);
            if let Some(body) = &item.default
                && body.stmts.is_empty()
            {
                self.reject(
                    item.sig.ident.span(),
                    "SAFE-13",
                    "no-op default trait method",
                    "make the method required or implement real behavior",
                );
            }
        }
        visit::visit_trait_item(self, node);
    }
}

/// Whether a `cfg`/`cfg_attr` predicate mentions a Cargo feature at any nesting depth.
fn mentions_feature(meta: &Meta) -> bool {
    if meta.path().is_ident("feature") {
        return true;
    }
    match meta {
        Meta::List(list) => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|items| items.iter().any(mentions_feature)),
        Meta::NameValue(_) | Meta::Path(_) => false,
    }
}

/// Run the per-file AST rules beyond layer isolation: `[SAFE-01]`, `[NUM-04]`, `[WIRE-03]`, `[NAM-03]`.
pub(super) fn check_ast_rules(path: &Path, file: &syn::File) -> Result<(), Error> {
    check_recursion(path, file)?;
    check_ingress(path, file)?;
    check_peer_authority(path, file)?;
    super::source::check_type_naming(path, file)
}

// ---------------------------------------------------------------------------
// Zero recursion (`[SAFE-01]`).
//
// The gate builds a per-file call graph from syntactic calls only: bare
// `f(...)`, `self.m(...)` inside an impl, and `Type::m(...)` paths. A cycle in
// that graph is direct or mutual recursion. Uncovered by construction
// ([LINT-05]): calls through function pointers, trait objects, generic bounds,
// macros, and cross-file or cross-crate cycles, because each needs resolution.
// `xtask` is isolated build tooling ([ARCH-06]) and `test-support` is a
// dev-only harness, so neither is production code under this rule; `tests/`
// trees and `#[cfg(test)]` modules are test code.
// ---------------------------------------------------------------------------

/// Product source governed by `[SAFE-01]`: not tests, `xtask` tooling or the dev harness.
fn product_source(path: &Path) -> bool {
    !test_source(path)
        && !path
            .components()
            .any(|part| matches!(part.as_os_str().to_str(), Some("xtask" | "test-support")))
}

pub(super) fn check_recursion(path: &Path, file: &syn::File) -> Result<(), Error> {
    if !product_source(path) {
        return Ok(());
    }
    let mut graph = CallGraph {
        path,
        owners: Vec::new(),
        self_types: Vec::new(),
        current: Vec::new(),
        test_modules: 0,
        defined: BTreeMap::new(),
        edges: BTreeMap::new(),
    };
    graph.visit_file(file);
    graph.cycle()
}

struct CallGraph<'a> {
    path: &'a Path,
    /// Enclosing `impl`/`trait` names, innermost last.
    owners: Vec<String>,
    /// Enclosing impl self types, used to resolve `Self::method` paths.
    self_types: Vec<String>,
    /// Enclosing function names, innermost last.
    current: Vec<String>,
    test_modules: usize,
    defined: BTreeMap<String, usize>,
    edges: BTreeMap<String, BTreeSet<String>>,
}

impl CallGraph<'_> {
    fn qualify(&self, name: &str) -> String {
        self.owners
            .last()
            .map_or_else(|| name.to_owned(), |owner| format!("{owner}::{name}"))
    }

    fn enter(&mut self, ident: &syn::Ident) {
        let name = self.qualify(&ident.to_string());
        if self.test_modules == 0 {
            self.defined
                .entry(name.clone())
                .or_insert_with(|| ident.span().start().line);
        }
        self.current.push(name);
    }

    fn record(&mut self, target: String) {
        if self.test_modules > 0 {
            return;
        }
        if let Some(current) = self.current.last() {
            self.edges
                .entry(current.clone())
                .or_default()
                .insert(target);
        }
    }

    fn called_path(&mut self, path: &syn::Path) {
        let names: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        match names.as_slice() {
            [only] => self.record(only.clone()),
            [.., owner, method] => {
                let owner = if owner == "Self" {
                    self.self_types
                        .last()
                        .cloned()
                        .unwrap_or_else(|| owner.clone())
                } else {
                    owner.clone()
                };
                self.record(format!("{owner}::{method}"));
            }
            [] => {}
        }
    }

    /// Kahn's algorithm: any node left after peeling acyclic roots is in a cycle.
    fn cycle(&self) -> Result<(), Error> {
        let mut indegree: BTreeMap<&str, usize> = self
            .defined
            .keys()
            .map(String::as_str)
            .map(|name| (name, 0))
            .collect();
        for (from, targets) in &self.edges {
            if !self.defined.contains_key(from) {
                continue;
            }
            for target in targets {
                if let Some(count) = indegree.get_mut(target.as_str()) {
                    *count = count.saturating_add(1);
                }
            }
        }
        let mut ready: Vec<&str> = indegree
            .iter()
            .filter(|(_, count)| **count == 0)
            .map(|(name, _)| *name)
            .collect();
        let mut removed = 0_usize;
        while let Some(name) = ready.pop() {
            removed = removed.saturating_add(1);
            if let Some(targets) = self.edges.get(name) {
                for target in targets {
                    if let Some(count) = indegree.get_mut(target.as_str()) {
                        *count = count.saturating_sub(1);
                        if *count == 0 {
                            ready.push(target.as_str());
                        }
                    }
                }
            }
        }
        if removed == self.defined.len() {
            return Ok(());
        }
        if let Some((name, line)) = self
            .defined
            .iter()
            .find(|(name, _)| indegree.get(name.as_str()).is_some_and(|count| *count > 0))
        {
            return Err(Error::gate(
                "SAFE-01",
                format!(
                    "{}:{line} recursive call cycle through `{name}`",
                    self.path.display()
                ),
                "replace recursion with an iterative loop and a fixed-capacity explicit stack",
            ));
        }
        Ok(())
    }
}

fn type_owner(ty: &syn::Type) -> Option<String> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    path.path
        .segments
        .last()
        .map(|segment| segment.ident.to_string())
}

impl<'ast> Visit<'ast> for CallGraph<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !node.attrs.iter().any(super::source::enables_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }

    fn visit_item_impl(&mut self, node: &'ast syn::ItemImpl) {
        let self_owner = type_owner(&node.self_ty);
        // A trait impl forwards to inherent methods of the same name, so its methods are
        // qualified by the trait and never share an identity with the inherent method.
        let owner = match (&node.trait_, &self_owner) {
            (Some((path, _)), Some(self_owner)) => path
                .segments
                .last()
                .map(|segment| format!("{self_owner} as {}", segment.ident)),
            _ => self_owner.clone(),
        };
        let has_owner = owner.is_some();
        let has_self = self_owner.is_some();
        if let Some(owner) = owner {
            self.owners.push(owner);
        }
        if let Some(self_owner) = self_owner {
            self.self_types.push(self_owner);
        }
        visit::visit_item_impl(self, node);
        if has_owner {
            self.owners.pop();
        }
        if has_self {
            self.self_types.pop();
        }
    }

    fn visit_item_trait(&mut self, node: &'ast syn::ItemTrait) {
        self.owners.push(node.ident.to_string());
        visit::visit_item_trait(self, node);
        self.owners.pop();
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.enter(&node.sig.ident);
        visit::visit_item_fn(self, node);
        self.current.pop();
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.enter(&node.sig.ident);
        visit::visit_impl_item_fn(self, node);
        self.current.pop();
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        self.enter(&node.sig.ident);
        visit::visit_trait_item_fn(self, node);
        self.current.pop();
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        if let Expr::Path(callee) = node.func.as_ref() {
            self.called_path(&callee.path);
        }
        visit::visit_expr_call(self, node);
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if let Expr::Path(receiver) = node.receiver.as_ref()
            && receiver.path.is_ident("self")
            && let Some(owner) = self.owners.last()
        {
            self.record(format!("{owner}::{}", node.method));
        }
        visit::visit_expr_method_call(self, node);
    }
}

// ---------------------------------------------------------------------------
// Ingress freshness and slew plausibility (`[NUM-04]`).
//
// A function is treated as a numeric ingress when a parameter names a sample,
// telemetry, tick, quote, price, reading or measurement and its body advances a
// state machine (`step`/`transition`). Such a function must mention freshness
// (or staleness) and slew (or plausibility) checks. This is a name-level
// detector: type resolution is absent, so a feed that validates in a helper or
// names its bounds differently is a false positive, and a check that only logs
// is a false negative. Review owns semantic sufficiency ([LINT-05]). The
// reference contains no ingress feed, so this check passes vacuously today;
// its needles prove it still fires.
// ---------------------------------------------------------------------------

/// Lowercase fragments marking an external numeric feed in a parameter.
const INGRESS_WORDS: &[&str] = &[
    "sample",
    "telemetry",
    "tick",
    "quote",
    "price",
    "reading",
    "measurement",
];

pub(super) fn check_ingress(path: &Path, file: &syn::File) -> Result<(), Error> {
    if !product_source(path) {
        return Ok(());
    }
    let mut ingress = Ingress {
        path,
        test_modules: 0,
        error: None,
    };
    ingress.visit_file(file);
    ingress.error.map_or(Ok(()), Err)
}

struct Ingress<'a> {
    path: &'a Path,
    test_modules: usize,
    error: Option<Error>,
}

impl Ingress<'_> {
    fn inspect(&mut self, ident: &syn::Ident, sig: &syn::Signature, block: &syn::Block) {
        if self.error.is_some() || self.test_modules > 0 || !ingress_parameters(sig) {
            return;
        }
        let mut scan = IdentScan::default();
        scan.visit_block(block);
        if !scan.calls_state_machine()
            || (scan.mentions(&["fresh", "stale"]) && scan.mentions(&["slew", "plausib"]))
        {
            return;
        }
        self.error = Some(Error::gate(
            "NUM-04",
            format!(
                "{}:{} ingress advances a state machine without freshness and slew-rate validation",
                self.path.display(),
                ident.span().start().line
            ),
            "reject stale samples (`now_mono - sample_mono <= staleness_ms_max`) and implausible deltas (`|delta| / dt <= slew_rate_max`) before `step`",
        ));
    }
}

/// Whether a signature looks like an external numeric feed.
fn ingress_parameters(sig: &syn::Signature) -> bool {
    sig.inputs.iter().any(|argument| {
        let syn::FnArg::Typed(typed) = argument else {
            return false;
        };
        let mut scan = IdentScan::default();
        scan.visit_type(&typed.ty);
        scan.visit_pat(&typed.pat);
        scan.mentions(INGRESS_WORDS)
    })
}

#[derive(Default)]
struct IdentScan {
    names: Vec<String>,
}

impl IdentScan {
    fn mentions(&self, words: &[&str]) -> bool {
        self.names.iter().any(|name| {
            let name = name.to_lowercase();
            words.iter().any(|word| name.contains(word))
        })
    }

    fn calls_state_machine(&self) -> bool {
        self.names
            .iter()
            .any(|name| name == "step" || name == "transition")
    }
}

impl<'ast> Visit<'ast> for IdentScan {
    fn visit_ident(&mut self, node: &'ast proc_macro2::Ident) {
        self.names.push(node.to_string());
        visit::visit_ident(self, node);
    }
}

impl<'ast> Visit<'ast> for Ingress<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !node.attrs.iter().any(super::source::enables_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.inspect(&node.sig.ident, &node.sig, &node.block);
        visit::visit_item_fn(self, node);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.inspect(&node.sig.ident, &node.sig, &node.block);
        visit::visit_impl_item_fn(self, node);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(block) = &node.default {
            self.inspect(&node.sig.ident, &node.sig, block);
        }
        visit::visit_trait_item_fn(self, node);
    }
}

// ---------------------------------------------------------------------------
// Authenticated peer authority (`[WIRE-03]`).
//
// A payload `actor` field is the anti-pattern the rule names. Whenever
// production source declares one, the same file must also name authenticated
// transport identity (`peer`, `mtls`, `certificate`, `credential`); otherwise
// the file fails. Peer identity presence is necessary, not sufficient: this
// detector cannot prove the actor field is never consulted, that deadlines are
// relative `ttl_ms`, or that a `Role x MessageType` table is exhaustive. Those
// remain review-owned ([LINT-05]). The reference has no actor field, so this
// check passes vacuously today; its needles prove it still fires.
// ---------------------------------------------------------------------------

pub(super) fn check_peer_authority(path: &Path, file: &syn::File) -> Result<(), Error> {
    if !product_source(path) {
        return Ok(());
    }
    let mut authority = PeerAuthority {
        test_modules: 0,
        actor: None,
        peer: false,
    };
    authority.visit_file(file);
    match (&authority.actor, authority.peer) {
        (Some((line, field)), false) => Err(Error::gate(
            "WIRE-03",
            format!(
                "{}:{line} payload `{field}` field without authenticated peer identity",
                path.display()
            ),
            "derive authority from authenticated transport identity (mTLS, SO_PEERCRED, HSM), never payload actor fields",
        )),
        _ => Ok(()),
    }
}

struct PeerAuthority {
    test_modules: usize,
    actor: Option<(usize, String)>,
    peer: bool,
}

impl<'ast> Visit<'ast> for PeerAuthority {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !node.attrs.iter().any(super::source::enables_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }

    fn visit_field(&mut self, node: &'ast syn::Field) {
        if self.test_modules == 0
            && self.actor.is_none()
            && let Some(ident) = &node.ident
        {
            let name = ident.to_string();
            if name == "actor" || name.ends_with("_actor") {
                self.actor = Some((ident.span().start().line, name));
            }
        }
        visit::visit_field(self, node);
    }

    fn visit_ident(&mut self, node: &'ast proc_macro2::Ident) {
        let name = node.to_string().to_lowercase();
        if ["peer", "mtls", "certificate", "credential"]
            .iter()
            .any(|word| name.contains(word))
        {
            self.peer = true;
        }
        visit::visit_ident(self, node);
    }
}

// ---------------------------------------------------------------------------
// One named constant per semantic value (`[NUM-06]`) best-effort audit.
//
// The gate runs before macro expansion and type resolution, so it cannot prove that two
// equal literal texts denote one semantic value. It therefore audits the precise case
// the rule names: a `const`/`static` definition is the write position where a semantic
// value receives its name, and repeating that raw literal in a comparison inside the
// same module bypasses the name. Producer-call and assignment positions, and repeats
// across modules, remain open; they match unrelated test fixtures and same-text
// literals of other types that only resolution could separate ([LINT-05]). Test code
// (`tests/`, `tests.rs`, `#[cfg(test)]` modules) is left to review, and `xtask` is
// exempt because its rule-ID strings are repeated diagnostics by design.
// ---------------------------------------------------------------------------

/// Normalized literal identity: numeric text or decoded string contents.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Constant {
    Number(String),
    Text(String),
}

impl Constant {
    fn render(&self) -> String {
        match self {
            Self::Number(text) => text.clone(),
            Self::Text(text) => format!("{text:?}"),
        }
    }
}

struct Occurrence {
    line: usize,
}

fn member(path: &Path) -> Option<&Path> {
    path.ancestors()
        .find(|dir| dir.join("Cargo.toml").is_file())
}

fn test_source(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == "tests.rs")
        || path.components().any(|part| part.as_os_str() == "tests")
}

/// Report the first named value repeated raw in a comparison.
pub(super) fn check_constants(root: &Path, files: &[PathBuf]) -> Result<(), Error> {
    for path in files {
        let Some(member) = member(path) else {
            continue;
        };
        if member == root.join("xtask") || test_source(path) {
            continue;
        }
        let source =
            fs::read_to_string(path).map_err(|err| literal_invalid(path, &err.to_string()))?;
        let file = syn::parse_file(&source).map_err(|err| {
            literal_invalid(
                path,
                &format!("{}:{} {err}", path.display(), err.span().start().line),
            )
        })?;
        let mut writes = BTreeMap::new();
        let mut compares = BTreeMap::new();
        let mut collector = Collector {
            writes: &mut writes,
            compares: &mut compares,
            test_modules: 0,
        };
        collector.visit_file(&file);
        for (constant, compared) in &compares {
            if let Some(written) = writes.get(constant) {
                return Err(Error::gate(
                    "NUM-06",
                    format!(
                        "{}:{} literal `{}` repeats the constant written at line {}",
                        path.display(),
                        compared.line,
                        constant.render(),
                        written.line
                    ),
                    "reference the named const from producers, validators and tests",
                ));
            }
        }
    }
    Ok(())
}

fn literal_invalid(path: &Path, detail: &str) -> Error {
    Error::gate(
        "LINT-03",
        format!("{}: {detail}", path.display()),
        "fix Rust syntax before the literal audit",
    )
}

struct Collector<'a> {
    writes: &'a mut BTreeMap<Constant, Occurrence>,
    compares: &'a mut BTreeMap<Constant, Occurrence>,
    /// Nested `#[cfg(test)]` module depth: test-only values are not production constants.
    test_modules: usize,
}

impl Collector<'_> {
    fn record(&mut self, expr: &Expr, compare: bool) {
        if let Some(constant) = constant(expr) {
            self.record_at(constant, expr.span(), compare);
        }
    }

    fn record_lit(&mut self, lit: &Lit, span: Span) {
        if let Some(constant) = from_lit(lit) {
            self.record_at(constant, span, true);
        }
    }

    fn record_at(&mut self, constant: Constant, span: Span, compare: bool) {
        if self.test_modules > 0 {
            return;
        }
        let target = if compare {
            &mut *self.compares
        } else {
            &mut *self.writes
        };
        target.entry(constant).or_insert_with(|| Occurrence {
            line: span.start().line,
        });
    }
}

impl<'ast> Visit<'ast> for Collector<'_> {
    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if !node.attrs.iter().any(super::source::enables_test) {
            visit::visit_item_mod(self, node);
            return;
        }
        self.test_modules = self.test_modules.saturating_add(1);
        visit::visit_item_mod(self, node);
        self.test_modules = self.test_modules.saturating_sub(1);
    }

    fn visit_item_const(&mut self, node: &'ast syn::ItemConst) {
        self.record(&node.expr, false);
        visit::visit_item_const(self, node);
    }

    fn visit_item_static(&mut self, node: &'ast syn::ItemStatic) {
        self.record(&node.expr, false);
        visit::visit_item_static(self, node);
    }

    fn visit_impl_item_const(&mut self, node: &'ast syn::ImplItemConst) {
        self.record(&node.expr, false);
        visit::visit_impl_item_const(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        if comparison(&node.op) {
            self.record(&node.left, true);
            self.record(&node.right, true);
        }
        visit::visit_expr_binary(self, node);
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        for arm in &node.arms {
            if let Pat::Lit(pattern) = &arm.pat {
                self.record_lit(&pattern.lit, arm.pat.span());
            }
        }
        visit::visit_expr_match(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let name = node
            .path
            .segments
            .last()
            .map(|segment| segment.ident.to_string());
        if name.as_deref().is_some_and(|name| {
            matches!(
                name,
                "assert"
                    | "assert_eq"
                    | "assert_ne"
                    | "debug_assert"
                    | "debug_assert_eq"
                    | "debug_assert_ne"
            )
        }) && let Ok(args) =
            node.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        {
            for expr in &args {
                self.record(expr, true);
            }
        }
        visit::visit_macro(self, node);
    }
}

fn comparison(op: &BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq(_) | BinOp::Ne(_) | BinOp::Lt(_) | BinOp::Le(_) | BinOp::Gt(_) | BinOp::Ge(_)
    )
}

fn constant(expr: &Expr) -> Option<Constant> {
    match expr {
        Expr::Lit(literal) => from_lit(&literal.lit),
        Expr::Group(group) => constant(&group.expr),
        Expr::Paren(paren) => constant(&paren.expr),
        Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => match constant(&unary.expr)? {
            Constant::Number(text) => Some(Constant::Number(format!("-{text}"))),
            Constant::Text(_) => None,
        },
        _ => None,
    }
}

fn from_lit(lit: &Lit) -> Option<Constant> {
    match lit {
        Lit::Int(value) => Some(Constant::Number(value.base10_digits().to_owned())),
        Lit::Float(value) => Some(Constant::Number(value.base10_digits().to_owned())),
        Lit::Str(value) => Some(Constant::Text(value.value())),
        _ => None,
    }
}
