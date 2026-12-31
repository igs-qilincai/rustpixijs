//! Tells the tests whether Esoteric Software's example exports are available. They may not be redistributed, so the
//! tests that need them are reported as ignored when they are missing.

use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(spine_examples)");
    println!("cargo::rerun-if-env-changed=SPINE_EXAMPLES_DIR");
    println!("cargo::rerun-if-changed=build.rs");
    let dir = std::env::var("SPINE_EXAMPLES_DIR")
        .unwrap_or_else(|_| "../../reference/spine-examples/examples".into());
    // Also when it is missing, so that adding the examples later is noticed. Cargo then runs this script every time.
    println!("cargo::rerun-if-changed={dir}");
    if let Ok(dir) = Path::new(&dir).canonicalize() {
        println!("cargo::rustc-cfg=spine_examples");
        println!("cargo::rustc-env=SPINE_EXAMPLES_DIR={}", dir.display());
    }
}
