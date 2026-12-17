//! Live-needle tests for naming, substitution and materialization (`[NAM-01]`, `[ARCH-06]`).

use std::fs;
use std::path::{Path, PathBuf};

use super::cli;
use super::copy;
use super::naming::{Naming, substitute};

fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("foundation_{label}_{}", std::process::id()));
    let _existed = fs::remove_dir_all(&dir).is_ok();
    fs::create_dir_all(&dir).expect("scratch directory");
    dir
}

#[test]
fn name_validation_accepts_kebab_and_derives_forms() {
    let naming = Naming::parse("flight-control").expect("valid name");
    assert_eq!(naming.kebab, "flight-control");
    assert_eq!(naming.prefix, "flight_control");
    assert_eq!(naming.upper, "FLIGHT_CONTROL");
    assert_eq!(naming.pascal, "FlightControl");
    for good in ["a", "a1", "satellite-ground", "x-1-y"] {
        Naming::parse(good).expect("valid kebab name");
    }
    Naming::parse(&"a".repeat(48)).expect("maximum length");
}

#[test]
fn name_validation_rejects_bad_grammar_and_banned_tokens() {
    for bad in [
        "",
        "Flight",
        "1abc",
        "-abc",
        "abc-",
        "a--b",
        "under_score",
        "data-feed",
        "my-helper",
        "v2-thing",
    ] {
        assert!(Naming::parse(bad).is_err(), "`{bad}` must be rejected");
    }
    assert!(Naming::parse(&"a".repeat(49)).is_err(), "over 48 chars");
}

#[test]
fn substitution_is_ordered_and_word_aware() {
    let naming = Naming::parse("flight-control").expect("valid name");
    let input = "demo-core demo_ports DEMO_THING DemoEngine demo demonstrate demolition";
    let expected = "flight-control-core flight_control_ports FLIGHT_CONTROL_THING \
                    FlightControlEngine flight-control demonstrate demolition";
    assert_eq!(substitute(input, &naming), expected);
    assert_eq!(substitute("demo", &naming), "flight-control");
}

#[test]
fn substitution_never_mangles_words_that_start_with_demo() {
    let naming = Naming::parse("flight-control").expect("valid name");
    for untouched in [
        "Demonstrated",
        "Demolition",
        "democratic",
        "predemo-core",
        "XDemoThing",
    ] {
        assert_eq!(substitute(untouched, &naming), untouched);
    }
    assert_eq!(substitute("DemoEngine", &naming), "FlightControlEngine");
    assert_eq!(
        substitute("my_demo_core", &naming),
        "my_flight_control_core"
    );
    assert_eq!(
        substitute("MY_DEMO_CORE", &naming),
        "MY_FLIGHT_CONTROL_CORE"
    );
}

#[test]
fn readme_rewrite_replaces_reference_identity() {
    let naming = Naming::parse("flight-control").expect("valid name");
    let text = "# Reference Workspace\n\n\
                [CONSTITUTION.md](./CONSTITUTION.md) v4.0 defines the standard. This workspace demonstrates selected controls.\n\n\
                The demonstration trusts the local composition root.\n\n\
                ## Commands\n";
    let rewritten = copy::rewrite_readme_text(text, &naming, "4.0").expect("rewrite");
    assert_eq!(
        rewritten,
        "# flight-control\n\n\
         Generated from the critical-systems Rust reference foundation, pinned to [CONSTITUTION.md](./CONSTITUTION.md) v4.0.\n\n\
         Full §14.2 CI and Stage 3 assurance remain the adopter's responsibility.\n\n\
         ## Commands\n"
    );
    assert!(!rewritten.to_lowercase().contains("reference workspace"));
    assert!(!rewritten.contains("demonstration trusts"));
    assert!(rewritten.lines().count() <= 50);
}

#[cfg(unix)]
fn synthetic_source() -> (PathBuf, PathBuf, Naming) {
    let source = scratch("copy_source");
    let destination = scratch("copy_destination");
    fs::create_dir_all(source.join("target")).expect("target");
    fs::create_dir_all(source.join("src/target")).expect("nested target");
    fs::write(source.join("target/junk.rs"), "demo-core").expect("target file");
    fs::write(source.join("src/target/junk.rs"), "demo-core").expect("nested target file");
    fs::create_dir_all(source.join(".git")).expect("git");
    fs::write(source.join(".git/config"), "demo").expect("git file");
    fs::write(source.join("Cargo.lock"), "demo").expect("lock");
    fs::create_dir_all(source.join("assurance/probe")).expect("assurance");
    fs::write(source.join("assurance/probe/Cargo.lock"), "demo").expect("nested lock");
    fs::create_dir_all(source.join("xtask/src/foundation")).expect("generator");
    fs::write(
        source.join("xtask/src/foundation/naming.rs"),
        "// demo- demo_ DEMO_ Demo demo\n",
    )
    .expect("generator source");
    fs::create_dir_all(source.join("src")).expect("src");
    fs::write(source.join("src/demo_core.rs"), "// demo-core\n").expect("source");
    fs::write(
        source.join("README.md"),
        "# Reference Heading\n\n\
         [CONSTITUTION.md](./CONSTITUTION.md) v9.9 defines the standard. This workspace demonstrates selected controls.\n\n\
         The demonstration trusts the local composition root.\n\n\
         Repository: https://github.com/example/critical-systems-rust-reference\n\n\
         ## Commands\n\n```bash\ncargo xtask quick\n```\n",
    )
    .expect("readme");
    fs::write(
        source.join("law.md"),
        "> **Status:** NORMATIVE · **Version:** 9.9 · **Governance:** owners\n",
    )
    .expect("law");
    std::os::unix::fs::symlink("law.md", source.join("CONSTITUTION.md")).expect("law link");
    fs::write(source.join("asset.bin"), [0xff, 0x00, 0xfe]).expect("binary");
    let naming = Naming::parse("flight-control").expect("valid name");
    (source, destination, naming)
}

#[cfg(unix)]
#[test]
fn materialize_renames_text_and_materializes_symlinks() {
    let (source, destination, naming) = synthetic_source();
    copy::materialize(&source, &destination, &naming).expect("materialize");
    assert_excluded(&destination);
    assert_renamed_files(&destination);
    assert_preserved_files(&destination);
    assert_foundation_identity(&destination);
    fs::remove_dir_all(&source).expect("cleanup source");
    fs::remove_dir_all(&destination).expect("cleanup destination");
}

#[cfg(unix)]
fn assert_excluded(destination: &Path) {
    for absent in ["target", "src/target", ".git", "Cargo.lock"] {
        assert!(
            !destination.join(absent).exists(),
            "`{absent}` must be excluded"
        );
    }
}

#[cfg(unix)]
fn assert_preserved_files(destination: &Path) {
    assert_eq!(
        fs::read_to_string(destination.join("assurance/probe/Cargo.lock")).expect("nested lock"),
        "demo",
        "nested lockfiles are preserved verbatim"
    );
    assert_eq!(
        fs::read_to_string(destination.join("xtask/src/foundation/naming.rs"))
            .expect("generator source"),
        "// demo- demo_ DEMO_ Demo demo\n",
        "the generator never rewrites its own substitution grammar"
    );
}

#[test]
fn reference_tree_materialization_preserves_lockfiles_and_identifiers() {
    let reference = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives inside the reference root")
        .to_path_buf();
    let destination = scratch("reference_tree");
    let naming = Naming::parse("flight-control").expect("valid name");
    copy::materialize(&reference, &destination, &naming).expect("materialize reference tree");
    for relative in [
        "assurance/domain_arithmetic/Cargo.lock",
        "assurance/probe/Cargo.lock",
        "assurance/tokei/Cargo.lock",
        "fuzz/Cargo.lock",
    ] {
        assert_eq!(
            fs::read(destination.join(relative)).expect("materialized lockfile"),
            fs::read(reference.join(relative)).expect("reference lockfile"),
            "`{relative}` must survive materialization verbatim"
        );
    }
    for relative in [
        "xtask/src/foundation.rs",
        "xtask/src/foundation/copy.rs",
        "xtask/src/foundation/derive.rs",
        "xtask/src/foundation/naming.rs",
    ] {
        assert_eq!(
            fs::read(destination.join(relative)).expect("materialized generator source"),
            fs::read(reference.join(relative)).expect("reference generator source"),
            "`{relative}` must not rewrite itself"
        );
    }
    let conformance = fs::read_to_string(destination.join("xtask/src/conformance.rs"))
        .expect("materialized conformance source");
    assert!(
        conformance.contains("Evidence::Demonstrated"),
        "the English word `Demonstrated` must survive substitution"
    );
    fs::remove_dir_all(&destination).expect("cleanup reference tree");
}

#[cfg(unix)]
fn assert_renamed_files(destination: &Path) {
    assert_eq!(
        fs::read_to_string(destination.join("src/flight_control_core.rs")).expect("renamed"),
        "// flight-control-core\n"
    );
    assert_eq!(
        fs::read(destination.join("asset.bin")).expect("binary"),
        [0xff, 0x00, 0xfe]
    );
}

#[cfg(unix)]
fn assert_foundation_identity(destination: &Path) {
    let law = destination.join("CONSTITUTION.md");
    assert!(
        law.symlink_metadata()
            .expect("law metadata")
            .file_type()
            .is_file(),
        "law must be a regular file, never a symlink"
    );
    assert!(
        fs::read_to_string(&law)
            .expect("law text")
            .contains("Version:"),
        "resolved law content"
    );
    let readme = fs::read_to_string(destination.join("README.md")).expect("readme");
    assert!(readme.starts_with("# flight-control\n"), "{readme}");
    assert!(
        readme.contains("Generated from the critical-systems Rust reference foundation")
            && readme.contains("v9.9"),
        "{readme}"
    );
    assert!(readme.contains("adopter's responsibility"), "{readme}");
    assert!(
        readme.contains("https://github.com/CHANGE-ME/flight-control"),
        "{readme}"
    );
    assert!(readme.contains("cargo xtask quick"), "{readme}");
    assert!(
        !readme.to_lowercase().contains("reference workspace")
            && !readme.contains("demonstration trusts"),
        "reference identity must be gone: {readme}"
    );
    assert!(readme.lines().count() <= 50, "README cap: {readme}");
    let changelog = fs::read_to_string(destination.join("CHANGELOG.md")).expect("changelog");
    assert!(changelog.contains("v9.9"), "{changelog}");
}

#[test]
fn destination_policy_rejects_roots_workspace_paths_and_occupied_dirs() {
    let workspace = scratch("destination_workspace");
    let inside = workspace.join("generated");
    assert!(
        cli::destination(&workspace, inside.to_str().expect("utf8")).is_err(),
        "workspace-internal destination"
    );
    assert!(
        cli::destination(&workspace, "/").is_err(),
        "filesystem root"
    );
    let occupied = scratch("destination_occupied");
    fs::write(occupied.join("file"), "x").expect("file");
    assert!(
        cli::destination(&workspace, occupied.to_str().expect("utf8")).is_err(),
        "non-empty destination"
    );
    let empty = scratch("destination_empty");
    cli::destination(&workspace, empty.to_str().expect("utf8")).expect("empty destination");
    let fresh = std::env::temp_dir().join(format!("foundation_fresh_{}", std::process::id()));
    let _existed = fs::remove_dir_all(&fresh).is_ok();
    cli::destination(&workspace, fresh.to_str().expect("utf8")).expect("fresh destination");
    fs::remove_dir_all(&workspace).expect("cleanup workspace");
    fs::remove_dir_all(&occupied).expect("cleanup occupied");
    fs::remove_dir_all(&empty).expect("cleanup empty");
}
