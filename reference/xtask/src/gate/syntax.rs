//! Source syntax checks before macro expansion. Type identity remains a compiler concern.

use std::path::Path;

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Expr, Item, Meta, Token, UseTree, Visibility};

use crate::error::Error;

/// Maximum nested AST control-flow depth (`[BUD-01]`, `[SAFE-11]`).
const MAX_CONTROL_FLOW_DEPTH: usize = 3;

/// Environment accessors reserved for `bins/*` configuration (`[MOD-07]`).
const ENVIRONMENT_ACCESSORS: &[&str] = &["var", "var_os", "vars", "vars_os"];

fn environment_accessor(name: &syn::Ident) -> bool {
    ENVIRONMENT_ACCESSORS
        .iter()
        .any(|accessor| name == accessor)
}

/// Whether `path` belongs to a `crates/<folder>` member whose folder satisfies `accepted`.
pub(super) fn in_crate(path: &Path, accepted: fn(&str) -> bool) -> bool {
    path.parent().is_some_and(|dir| {
        dir.ancestors().any(|parent| {
            parent.parent().is_some_and(|p| p.ends_with("crates"))
                && parent
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(accepted)
        })
    })
}

/// `L0 core` and `L2b engine-*`: the deterministic domain layers.
fn domain_crate(name: &str) -> bool {
    name == "core" || name.starts_with("engine-")
}

pub(super) fn check(path: &Path, content: &str) -> Result<(), Error> {
    let file = syn::parse_file(content).map_err(|err| {
        Error::gate(
            "LINT-03",
            format!("{}:{} {err}", path.display(), err.span().start().line),
            "fix Rust syntax or update the pinned parser for this edition",
        )
    })?;
    super::checks::check_layers(path, &file)?;
    super::checks::check_ast_rules(path, &file)?;
    let mut rules = Rules {
        path,
        domain: in_crate(path, domain_crate),
        binary: path.components().any(|part| part.as_os_str() == "bins"),
        depth: 0,
        error: None,
    };
    rules.exports(&file.items);
    rules.visit_file(&file);
    rules.error.map_or(Ok(()), Err)
}

struct Rules<'a> {
    path: &'a Path,
    domain: bool,
    binary: bool,
    /// Current `if`/`match`/`for`/`while`/`loop` AST nesting depth (`[BUD-01]`).
    depth: usize,
    error: Option<Error>,
}

impl Rules<'_> {
    fn reject(&mut self, span: Span, rule: &'static str, detail: &str, fix: &str) {
        if self.error.is_none() {
            self.error = Some(Error::gate(
                rule,
                format!("{}:{} {detail}", self.path.display(), span.start().line),
                fix,
            ));
        }
    }

    fn enter_control_flow(&mut self, span: Span) {
        self.depth = self.depth.saturating_add(1);
        if self.depth > MAX_CONTROL_FLOW_DEPTH {
            self.reject(
                span,
                "BUD-01",
                "control-flow nesting deeper than 3",
                "extract a helper function or flatten with guard clauses ([SAFE-11])",
            );
        }
    }

    fn exit_control_flow(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn print_sink_allowed(&self) -> bool {
        // Build scripts emit Cargo protocol directives (`cargo::rustc-env=...`) on stdout;
        // `println!` is the only supported API for that channel.
        self.path.file_name().is_some_and(|name| name == "build.rs")
            || (self.binary && self.path.ends_with("src/output.rs"))
    }

    fn exports(&mut self, items: &[Item]) {
        let mut public = Vec::new();
        for item in items {
            if let Item::Mod(module) = item
                && matches!(module.vis, Visibility::Public(_))
            {
                if module.ident == "prelude" {
                    self.reject(
                        module.ident.span(),
                        "MOD-06",
                        "public prelude",
                        "export items explicitly",
                    );
                }
                public.push(&module.ident);
            }
        }
        for item in items {
            if let Item::Use(import) = item
                && matches!(import.vis, Visibility::Public(_))
            {
                self.export_tree(&import.tree, &public);
            }
        }
    }

    fn export_tree(&mut self, tree: &UseTree, modules: &[&syn::Ident]) {
        match tree {
            UseTree::Group(group) => {
                for entry in &group.items {
                    self.export_tree(entry, modules);
                }
            }
            UseTree::Glob(glob) => self.reject(
                glob.span(),
                "MOD-06",
                "glob re-export",
                "export explicit names",
            ),
            UseTree::Path(path) => {
                if modules.contains(&&path.ident) {
                    self.reject(
                        path.ident.span(),
                        "MOD-06",
                        "duplicate public module path",
                        "make the backing module pub(crate)",
                    );
                }
                self.export_tree(&path.tree, if path.ident == "self" { modules } else { &[] });
            }
            UseTree::Name(_) | UseTree::Rename(_) => {}
        }
    }

    fn imported(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.imported(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.imported(item, prefix);
                }
            }
            UseTree::Name(name) => self.import_name(prefix, &name.ident),
            UseTree::Rename(rename) => self.import_name(prefix, &rename.ident),
            UseTree::Glob(_) => {}
        }
    }

    fn import_name(&mut self, prefix: &[String], name: &syn::Ident) {
        if !self.binary && prefix == ["std", "env"] && environment_accessor(name) {
            self.reject(
                name.span(),
                "MOD-07",
                "environment import outside binary",
                "read configuration in bins",
            );
        }
        if prefix.last().is_some_and(|part| part == "Ordering") && name == "Relaxed" {
            self.reject(
                name.span(),
                "MEM-07",
                "relaxed ordering import",
                "use documented synchronization",
            );
        }
        if self.domain {
            self.domain_name(name);
        }
    }

    fn domain_name(&mut self, name: &syn::Ident) {
        if name == "HashMap" || name == "HashSet" {
            self.reject(
                name.span(),
                "SAFE-04",
                "unordered collection",
                "use ordered or fixed storage",
            );
        }
        if name == "unbounded_channel" {
            self.reject(
                name.span(),
                "MEM-04",
                "unbounded channel",
                "use bounded queues",
            );
        }
    }

    fn check_name(&mut self, ident: &syn::Ident) {
        if let Some(token) = super::source::banned_token(&ident.to_string()) {
            self.reject(
                ident.span(),
                "NAM-01",
                &format!("identifier `{ident}` contains banned token `{token}`"),
                "rename for exact domain invariant or physical role",
            );
        }
    }

    fn attribute(&mut self, meta: &Meta) {
        let path = meta.path();
        if path.is_ident("deprecated") {
            self.reject(
                path.span(),
                "EXT-02",
                "deprecated attribute",
                "cut over atomically",
            );
            return;
        }
        if path.is_ident("non_exhaustive") {
            self.reject(
                path.span(),
                "SAFE-09",
                "open workspace type",
                "keep domain types closed",
            );
            return;
        }
        if path.is_ident("allow") {
            self.reject(
                path.span(),
                "LINT-02",
                "allow attribute",
                "fix the lint or use a permitted reasoned expectation",
            );
            return;
        }
        let Meta::List(list) = meta else {
            return;
        };
        if !(path.is_ident("cfg_attr") || path.is_ident("expect")) {
            return;
        }
        match list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) {
            Ok(args) if path.is_ident("cfg_attr") => {
                for nested in args.iter().skip(1) {
                    self.attribute(nested);
                }
            }
            Ok(args) => {
                if args.iter().any(|arg| arg.path().is_ident("dead_code")) {
                    self.reject(
                        path.span(),
                        "LINT-02",
                        "dead_code expectation",
                        "delete unused code",
                    );
                }
            }
            Err(err) => self.reject(
                err.span(),
                "LINT-03",
                "unreadable lint attribute",
                "use explicit lint names",
            ),
        }
    }
}

fn literal(expr: &Expr, expected: &str) -> bool {
    matches!(expr, Expr::Lit(value) if matches!(&value.lit, syn::Lit::Str(text) if text.value() == expected))
}

impl<'ast> Visit<'ast> for Rules<'_> {
    fn visit_item(&mut self, node: &'ast Item) {
        match node {
            Item::Mod(item) => self.check_name(&item.ident),
            Item::Struct(item) => self.check_name(&item.ident),
            Item::Enum(item) => self.check_name(&item.ident),
            Item::Trait(item) => self.check_name(&item.ident),
            Item::Fn(item) => self.check_name(&item.sig.ident),
            Item::Static(item) => self.check_name(&item.ident),
            Item::Const(item) => self.check_name(&item.ident),
            Item::Type(item) => self.check_name(&item.ident),
            _ => {}
        }
        visit::visit_item(self, node);
    }

    fn visit_impl_item(&mut self, node: &'ast syn::ImplItem) {
        match node {
            syn::ImplItem::Fn(item) => self.check_name(&item.sig.ident),
            syn::ImplItem::Const(item) => self.check_name(&item.ident),
            syn::ImplItem::Type(item) => self.check_name(&item.ident),
            _ => {}
        }
        visit::visit_impl_item(self, node);
    }

    fn visit_trait_item(&mut self, node: &'ast syn::TraitItem) {
        match node {
            syn::TraitItem::Fn(item) => self.check_name(&item.sig.ident),
            syn::TraitItem::Const(item) => self.check_name(&item.ident),
            syn::TraitItem::Type(item) => self.check_name(&item.ident),
            _ => {}
        }
        visit::visit_trait_item(self, node);
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        self.check_name(&node.ident);
        visit::visit_pat_ident(self, node);
    }

    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.imported(&node.tree, &mut Vec::new());
        visit::visit_item_use(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let name = node.path.segments.last().map(|segment| &segment.ident);
        if name.is_some_and(|name| matches!(name.to_string().as_str(), "println" | "eprintln"))
            && !self.print_sink_allowed()
        {
            self.reject(
                node.path.span(),
                "LINT-03",
                "print macro outside an allowed output sink",
                "route operator output through bins/<role>/src/output.rs; build scripts keep Cargo directives",
            );
        }
        // Expression lists cover assertions and formatting calls. Other macro grammars
        // require expansion-aware verification, not a guess from their source text.
        if let Ok(args) = node.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            for expr in &args {
                self.visit_expr(expr);
            }
        }
    }

    fn visit_item_mod(&mut self, node: &'ast syn::ItemMod) {
        if let Some((braces, items)) = &node.content {
            if node.attrs.iter().any(super::source::enables_test) {
                match super::budget::inline_lines(braces) {
                    Ok(count) if count <= 150 => {}
                    Err(err) => self.reject(
                        node.ident.span(),
                        "BUD-01",
                        &err.to_string(),
                        "verify module spans",
                    ),
                    Ok(_) => self.reject(
                        node.ident.span(),
                        "BUD-01",
                        "inline test block exceeds 150 lines",
                        "move tests to a dedicated test module",
                    ),
                }
            }
            self.exports(items);
        }
        visit::visit_item_mod(self, node);
    }

    fn visit_attribute(&mut self, node: &'ast syn::Attribute) {
        self.attribute(&node.meta);
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        let pattern = match &node.pat {
            syn::Pat::Type(typed) => typed.pat.as_ref(),
            pat => pat,
        };
        if matches!(pattern, syn::Pat::Wild(_)) && node.init.is_some() {
            self.reject(
                pattern.span(),
                "ERR-03",
                "wildcard discard",
                "handle the outcome explicitly",
            );
        }
        visit::visit_local(self, node);
    }

    fn visit_expr_if(&mut self, node: &'ast syn::ExprIf) {
        self.enter_control_flow(node.if_token.span);
        if let Expr::MethodCall(call) = node.cond.as_ref()
            && call.method == "is_err"
            && node.then_branch.stmts.is_empty()
        {
            self.reject(
                call.method.span(),
                "ERR-03",
                "silent is_err discard",
                "handle the error or propagate it with ?",
            );
        }
        visit::visit_expr_if(self, node);
        self.exit_control_flow();
    }

    fn visit_expr_match(&mut self, node: &'ast syn::ExprMatch) {
        self.enter_control_flow(node.match_token.span);
        visit::visit_expr_match(self, node);
        self.exit_control_flow();
    }

    fn visit_expr_for_loop(&mut self, node: &'ast syn::ExprForLoop) {
        self.enter_control_flow(node.for_token.span);
        visit::visit_expr_for_loop(self, node);
        self.exit_control_flow();
    }

    fn visit_expr_while(&mut self, node: &'ast syn::ExprWhile) {
        self.enter_control_flow(node.while_token.span);
        visit::visit_expr_while(self, node);
        self.exit_control_flow();
    }

    fn visit_expr_loop(&mut self, node: &'ast syn::ExprLoop) {
        self.enter_control_flow(node.loop_token.span);
        visit::visit_expr_loop(self, node);
        self.exit_control_flow();
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        let depth = core::mem::replace(&mut self.depth, 0);
        visit::visit_item_fn(self, node);
        self.depth = depth;
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "arg"
            && node.args.first().is_some_and(|arg| literal(arg, "-c"))
            && let Expr::Call(call) = node.receiver.as_ref()
            && call
                .args
                .first()
                .is_some_and(|arg| literal(arg, "sh") || literal(arg, "/bin/sh"))
        {
            self.reject(
                node.method.span(),
                "SEC-04",
                "shell command",
                "spawn a binary directly",
            );
        }
        visit::visit_expr_method_call(self, node);
    }

    fn visit_expr_array(&mut self, node: &'ast syn::ExprArray) {
        let mut args = node.elems.iter();
        if args.next().is_some_and(|arg| literal(arg, "sh"))
            && args.next().is_some_and(|arg| literal(arg, "-c"))
        {
            self.reject(
                node.span(),
                "SEC-04",
                "shell argument vector",
                "pass explicit binary arguments",
            );
        }
        visit::visit_expr_array(self, node);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let names: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        let environment = names.get(..3).is_some_and(|prefix| {
            matches!(prefix, [std, env, accessor]
                if std == "std"
                    && env == "env"
                    && matches!(accessor.as_str(), "var" | "var_os" | "vars" | "vars_os"))
        });
        let mut parts = names.iter().map(String::as_str);
        if !self.binary && environment {
            self.reject(
                path.span(),
                "MOD-07",
                "environment read outside binary",
                "read configuration in bins",
            );
        }
        if parts.any(|name| name == "Ordering")
            && names.last().is_some_and(|name| name == "Relaxed")
        {
            self.reject(
                path.span(),
                "MEM-07",
                "relaxed ordering",
                "use documented synchronization",
            );
        }
        visit::visit_path(self, path);
    }

    fn visit_path_segment(&mut self, part: &'ast syn::PathSegment) {
        if self.domain {
            let name = &part.ident;
            self.domain_name(name);
            if name == "Arc" && arc_lock(part) {
                self.reject(
                    name.span(),
                    "MEM-04",
                    "unbounded channel or shared lock",
                    "use bounded queues and single ownership",
                );
            }
        }
        visit::visit_path_segment(self, part);
    }
}

fn arc_lock(part: &syn::PathSegment) -> bool {
    matches!(&part.arguments, syn::PathArguments::AngleBracketed(args)
        if matches!(args.args.first(), Some(syn::GenericArgument::Type(syn::Type::Path(inner)))
            if inner.path.segments.last().is_some_and(|seg| seg.ident == "Mutex" || seg.ident == "RwLock")))
}
