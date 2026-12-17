//! Build-profile and static-linker needles (`[BLD-02]`).

use std::fs;

use super::scratch_dir;
use crate::gate::checks;

const TUNED_MANIFEST: &str = r#"
[profile.dev]
debug = "line-tables-only"
split-debuginfo = "unpacked"

[profile.dev.package."*"]
opt-level = 2
debug = false

[profile.release]
panic = "abort"
lto = "thin"
codegen-units = 1
overflow-checks = true
"#;

const STATIC_CONFIG: &str = r#"
[target.x86_64-unknown-linux-gnu]
linker = "cc"
rustflags = ["-C", "link-arg=-fuse-ld=mold"]
"#;

#[test]
fn needle_profile_drift_rejected() {
    let dir = scratch_dir("build_profiles");
    fs::create_dir_all(dir.join(".cargo")).expect("cargo dir");
    fs::write(dir.join(".cargo/config.toml"), STATIC_CONFIG).expect("config");
    for drifted in [
        TUNED_MANIFEST.replace("line-tables-only", "full"),
        TUNED_MANIFEST.replace("unpacked", "packed"),
        TUNED_MANIFEST.replace("opt-level = 2", "opt-level = 0"),
        TUNED_MANIFEST.replace("debug = false", "debug = true"),
        TUNED_MANIFEST.replace("panic = \"abort\"", "panic = \"unwind\""),
        TUNED_MANIFEST.replace("lto = \"thin\"", "lto = \"fat\""),
        TUNED_MANIFEST.replace("codegen-units = 1", "codegen-units = 16"),
        TUNED_MANIFEST.replace("overflow-checks = true", "overflow-checks = false"),
        TUNED_MANIFEST.replace("[profile.release]", "[profile.bench]"),
    ] {
        fs::write(dir.join("Cargo.toml"), &drifted).expect("manifest");
        let err = checks::check_build_config(&dir).expect_err("profile drift must fail");
        assert_eq!(err.rule_id(), "BLD-02", "{drifted}");
    }
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn needle_linker_drift_rejected() {
    let dir = scratch_dir("build_linker");
    fs::create_dir_all(dir.join(".cargo")).expect("cargo dir");
    fs::write(dir.join("Cargo.toml"), TUNED_MANIFEST).expect("manifest");
    for drifted in [
        STATIC_CONFIG.replace("linker = \"cc\"", "linker = \"ld\""),
        STATIC_CONFIG.replace("mold", "gold"),
        STATIC_CONFIG.replace("[\"-C\", \"link-arg=-fuse-ld=mold\"]", "[\"-C\"]"),
        STATIC_CONFIG.replace("rustflags", "unrelated"),
        String::new(),
    ] {
        fs::write(dir.join(".cargo/config.toml"), &drifted).expect("config");
        let err = checks::check_build_config(&dir).expect_err("linker drift must fail");
        assert_eq!(err.rule_id(), "BLD-02", "{drifted}");
    }
    fs::write(
        dir.join(".cargo/config.toml"),
        STATIC_CONFIG.replace("mold", "lld"),
    )
    .expect("config");
    checks::check_build_config(&dir).expect("lld is an accepted parallel linker");
    fs::remove_dir_all(dir).expect("cleanup");
}
