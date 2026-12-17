//! Live needles for the semantic source rules: `[NAM-03]`, `[NUM-04]`, `[NUM-08]`,
//! `[SAFE-01]`, `[MEM-12]`, `[WIRE-03]`.

use std::fs;
use std::path::Path;

use super::scratch_dir;
use crate::gate::source;

#[test]
fn needle_float_in_deterministic_layer_rejected() {
    let path = Path::new("crates/core/src/a.rs");
    for code in [
        "fn f(x: f32) {}",
        "fn f() -> f64 { 1.0 }",
        "const GAIN: f32 = 0.5;",
    ] {
        let err = source::check_rust_source(path, code).expect_err("undocumented float");
        assert_eq!(err.rule_id(), "NUM-08", "{code}");
    }
    source::check_rust_source(
        path,
        "//! # Floating-Point Profile\n//! Round-to-nearest, no implicit contraction.\nfn f(x: f32) {}",
    )
    .expect("a documented deterministic profile admits the float domain");
    source::check_rust_source(path, "#[cfg(test)] mod tests { fn f(x: f32) {} }")
        .expect("test floats are not production code");
    source::check_rust_source(
        Path::new("crates/adapter-memory/src/a.rs"),
        "fn f(x: f32) {}",
    )
    .expect("L2a adapters may implement permitted float domains");
}

#[test]
fn needle_recursion_rejected() {
    let path = Path::new("crates/core/src/a.rs");
    for code in [
        "fn f(n: u32) { if n > 0 { f(n - 1); } }",
        "fn f() { g(); } fn g() { f(); }",
        "struct S; impl S { fn f(&self) { self.f(); } }",
        "struct S; impl S { fn f(&self) { self.g(); } fn g(&self) { self.f(); } }",
    ] {
        let err = source::check_rust_source(path, code).expect_err("recursion in production");
        assert_eq!(err.rule_id(), "SAFE-01", "{code}");
    }
    for code in [
        "fn f() { g(); } fn g() {}",
        "fn f(g: fn()) { g(); }",
        "#[cfg(test)] mod tests { fn f() { f(); } }",
    ] {
        source::check_rust_source(path, code).expect("no production recursion");
    }
}

#[test]
fn needle_ingress_without_freshness_and_slew_rejected() {
    let path = Path::new("crates/adapter-memory/src/driver.rs");
    let err = source::check_rust_source(
        path,
        "fn ingest(sample: SensorSample, engine: &mut Engine) { engine.step(sample); }",
    )
    .expect_err("unvalidated ingress");
    assert_eq!(err.rule_id(), "NUM-04");
    for code in [
        "fn ingest(sample: SensorSample, engine: &mut Engine) { if fresh(sample) && plausible(sample) { engine.step(sample); } }",
        "fn relay(event: InboundEvent, engine: &mut Engine) { engine.step(event); }",
        "fn ingest(sample: SensorSample) { record(sample); }",
        "#[cfg(test)] mod tests { fn ingest(sample: SensorSample, engine: &mut Engine) { engine.step(sample); } }",
    ] {
        source::check_rust_source(path, code).expect("not an unvalidated production ingress");
    }
}

#[test]
fn needle_payload_actor_without_peer_identity_rejected() {
    let path = Path::new("bins/ctl/src/run.rs");
    let err = source::check_rust_source(
        path,
        "struct Request { actor: Role }\n\
         fn authorize(request: Request) -> Decision { Decision::from(request.actor) }",
    )
    .expect_err("payload actor authority");
    assert_eq!(err.rule_id(), "WIRE-03");
    for code in [
        "struct Request { actor: Role }\n\
         fn authorize(request: Request, peer: PeerIdentity) -> Decision { Decision::from(peer.role()) }",
        "struct Request { command: CommandId }\n\
         fn authorize(request: Request) -> Decision { Decision::from(request.command) }",
        "#[cfg(test)] mod tests { struct Request { actor: Role } }",
    ] {
        source::check_rust_source(path, code).expect("no unauthenticated actor authority");
    }
}

#[test]
fn needle_module_root_plural_rejected() {
    let dir = scratch_dir("module_root");
    fs::create_dir_all(dir.join("crates/core/src/events")).expect("events dir");
    fs::write(dir.join("crates/core/src/events/child.rs"), "// child\n").expect("child");
    let plural = dir.join("crates/core/src/events.rs");
    fs::write(&plural, "//! events\n").expect("plural root");
    let err = source::check_module_root_name(&plural).expect_err("plural module root");
    assert_eq!(err.rule_id(), "NAM-03");

    let singular = dir.join("crates/core/src/event.rs");
    fs::write(&singular, "//! event\n").expect("singular root");
    source::check_module_root_name(&singular).expect("no sibling directory yet");
    fs::create_dir_all(dir.join("crates/core/src/event")).expect("event dir");
    source::check_module_root_name(&singular).expect("singular module root");

    let tests = dir.join("crates/core/src/tests.rs");
    fs::write(&tests, "//! tests\n").expect("test roster");
    fs::create_dir_all(dir.join("crates/core/src/tests")).expect("tests dir");
    source::check_module_root_name(&tests).expect("the test roster is plural by [MOD-01]");
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_type_naming_rejected() {
    let path = Path::new("crates/core/src/a.rs");
    for code in [
        "struct HSMKey;",
        "struct CommandID;",
        "struct Command; struct Commands;",
    ] {
        let err = source::check_rust_source(path, code).expect_err("bad type name");
        assert_eq!(err.rule_id(), "NAM-03", "{code}");
    }
    for code in [
        "struct HsmKeyId;",
        "struct CanFrame;",
        "struct Command;",
        "struct PostInputs;",
    ] {
        source::check_rust_source(path, code).expect("singular UpperCamelCase type");
    }
}

#[test]
fn needle_multiple_locks_without_order_rejected() {
    let dir = scratch_dir("locks");
    let lib = dir.join("crates/adapter-demo/src/lib.rs");
    fs::create_dir_all(lib.parent().expect("src")).expect("dirs");
    fs::write(
        &lib,
        "struct S { first: std::sync::Mutex<u8>, second: std::sync::Mutex<u8> }\n",
    )
    .expect("lib");
    let files = vec![lib.clone()];
    let err = source::check_lock_hierarchy(&files).expect_err("two locks without an order");
    assert_eq!(err.rule_id(), "MEM-12");

    fs::write(
        &lib,
        "//! # Invariants\n//! Lock acquisition order: `first` before `second`.\n\
         struct S { first: std::sync::Mutex<u8>, second: std::sync::Mutex<u8> }\n",
    )
    .expect("documented order");
    source::check_lock_hierarchy(&files).expect("documented total order");

    fs::write(&lib, "struct S { only: std::sync::Mutex<u8> }\n").expect("one lock");
    source::check_lock_hierarchy(&files).expect("one lock needs no hierarchy");
    fs::remove_dir_all(dir).expect("cleanup");
}
