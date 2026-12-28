//! What the release packages are built from, checked where it can be without building them: the one version `scripts/version-set.sh` keeps and the release workflow checks a tag against. On Unix only, where the scripts run.
#![cfg(unix)]

use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The script's check reads the version from the files themselves (Cargo.toml, Cargo.lock and the front end's manifests); Cargo's reading of the same is this crate's version.
#[test]
fn the_version_check_passes_on_the_tree_with_cargo_s_version() {
    let output = std::process::Command::new(repo().join("scripts/version-set.sh"))
        .arg("--check")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        env!("CARGO_PKG_VERSION"),
        "{stderr}"
    );
}
