//! Resolve arithmetic traits by language item, including aliases and macro expansions.
#![feature(rustc_private)]

extern crate rustc_errors;
extern crate rustc_hir;
extern crate rustc_macros;

#[derive(rustc_macros::Diagnostic)]
#[diag("[NUM-01] use a named checked method instead of an arithmetic trait")]
struct ArithmeticDiagnostic;

use rustc_hir::{Item, ItemKind};
use rustc_lint::{LateContext, LateLintPass, LintContext};

dylint_linting::declare_late_lint! {
    /// Domain operations must expose a named method with explicit failure behavior.
    pub DOMAIN_ARITHMETIC,
    Deny,
    "arithmetic trait implementation in a domain crate"
}

impl<'tcx> LateLintPass<'tcx> for DomainArithmetic {
    fn check_item(&mut self, cx: &LateContext<'tcx>, item: &'tcx Item<'tcx>) {
        let ItemKind::Impl(implementation) = item.kind else {
            return;
        };
        let Some(header) = implementation.of_trait else {
            return;
        };
        let Some(id) = header.trait_ref.trait_def_id() else {
            return;
        };
        let lang = cx.tcx.lang_items();
        if [
            lang.add_trait(),
            lang.sub_trait(),
            lang.mul_trait(),
            lang.div_trait(),
            lang.rem_trait(),
        ]
        .contains(&Some(id))
        {
            cx.emit_span_lint(DOMAIN_ARITHMETIC, item.span, ArithmeticDiagnostic);
        }
    }
}
