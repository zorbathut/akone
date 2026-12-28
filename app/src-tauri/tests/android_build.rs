//! The Android build script (`scripts/android-build.sh`) names each build through a variable it exports for the compiler, which the programs read by `option_env!` into each event's `client.build`. A stale or misspelt name on either side leaves the variable unread without a word, every event then naming no build, so the two names are checked to agree.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The names of the compile-time variables `option_env!` reads in the Rust files under `dir`, by file.
fn option_env_names(dir: &Path, found: &mut Vec<(PathBuf, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            option_env_names(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            let text = std::fs::read_to_string(&path).unwrap();
            for (at, call) in text.match_indices("option_env!(\"") {
                let name = text[at + call.len()..].split_once('"').unwrap().0;
                found.push((path.clone(), name.to_string()));
            }
        }
    }
}

#[test]
fn the_build_script_exports_the_build_id_the_programs_read() {
    let script = std::fs::read_to_string(repo().join("scripts/android-build.sh")).unwrap();
    let exported: Vec<&str> = script
        .lines()
        .filter_map(|line| line.trim().strip_prefix("export "))
        .filter_map(|assignment| assignment.split_once('='))
        .map(|(name, _)| name)
        .filter(|name| name.ends_with("_BUILD_ID"))
        .collect();
    assert_eq!(exported.len(), 1, "{exported:?}");
    let mut found = Vec::new();
    for dir in [
        "core/src",
        "cli/src",
        "sync/src",
        "server/src",
        "app/src-tauri/src",
    ] {
        option_env_names(&repo().join(dir), &mut found);
    }
    let read: BTreeSet<&str> = found
        .iter()
        .map(|(_, name)| name.as_str())
        .filter(|name| name.ends_with("_BUILD_ID"))
        .collect();
    assert_eq!(read, BTreeSet::from([exported[0]]), "{found:?}");
    // Each program that writes events reads it: the core's own client, the command-line tool and the app.
    for file in [
        "core/src/event.rs",
        "cli/src/main.rs",
        "app/src-tauri/src/app_state.rs",
    ] {
        assert!(
            found
                .iter()
                .any(|(path, name)| path.ends_with(file) && name == exported[0]),
            "{file}"
        );
    }
}

/// The toolchain pins (`scripts/android-versions`), as the scripts and the release workflow read them: `key=value` lines and comments, nothing else.
fn android_versions() -> std::collections::BTreeMap<String, String> {
    let text = std::fs::read_to_string(repo().join("scripts/android-versions")).unwrap();
    text.lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            let (key, value) = line
                .split_once('=')
                .unwrap_or_else(|| panic!("not key=value: {line:?}"));
            (key.to_string(), value.to_string())
        })
        .collect()
}

#[test]
fn the_pinned_platform_is_the_one_gradle_compiles_against() {
    let versions = android_versions();
    assert_eq!(
        versions.keys().map(String::as_str).collect::<Vec<_>>(),
        ["build-tools", "ndk", "platform"]
    );
    let level = versions["platform"]
        .strip_prefix("android-")
        .unwrap()
        .split('.')
        .next()
        .unwrap();
    let gradle = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("gen/android/app/build.gradle.kts"),
    )
    .unwrap();
    assert!(
        gradle.contains(&format!("compileSdk = {level}\n")),
        "{gradle}"
    );
}
