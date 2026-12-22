//! The program's earlier names are kept only where old data, old setups or history still meet them (`CLAUDE.md`, the paragraph on the earlier names), so every occurrence in what is checked in, in a file's path or its text and in any case, is pinned here: a folder whose whole content is frozen, or a file with the exact number of occurrences it holds. A new occurrence fails, and so does one removed, so the reason beside each entry stays true; when one is added on purpose, bump the count and say why in the reason.

use std::collections::BTreeMap;
use std::path::Path;

use akone_core::NAMES_RETIRED;

/// Folders (with their trailing `/`) whose every file is frozen or historical, and is not read.
const FOLDERS_FROZEN: [(&str, &str); 3] = [
    (
        "core/tests/fixtures/",
        "frozen test stores, written by the builds of then, logs and client names included",
    ),
    (
        "research/frozen/",
        "pre-registered model files; DESIGN.md section 11 records each edit to them",
    ),
    (
        "research/tests/data/",
        "test copies of the frozen files of each format, as written then",
    ),
];

/// Every other file holding an earlier name: its path, the number of occurrences, and why they belong.
const FILES_ALLOWED: [(&str, usize, &str); 16] = [
    (
        "CLAUDE.md",
        29,
        "the paragraph on the earlier names, the switch of the owner's devices, and the Android section's line on the old phone app",
    ),
    (
        "DESIGN.md",
        60,
        "the opening line, section 11's records of the edits to the frozen files, and sections 23 and 26 on the renames",
    ),
    (
        "README.md",
        5,
        "the release build's refusal while a store is in a folder of an earlier name",
    ),
    (
        "server/README.md",
        3,
        "replacing a server that ran under an earlier name",
    ),
    (
        "app/src-tauri/src/data_dir.rs",
        29,
        "the data folders of the earlier names, and their tests",
    ),
    (
        "cli/tests/browse.rs",
        2,
        "the environment variables of the earlier names stop the command-line tool",
    ),
    (
        "core/src/env.rs",
        19,
        "the environment variables of the earlier names, refused, and their tests",
    ),
    (
        "core/src/store.rs",
        53,
        "the log names and the backup and scratch prefixes of the earlier names, and their tests, renames a crash cut short among them",
    ),
    (
        "core/src/lib.rs",
        4,
        "NAMES_RETIRED, the one list of the earlier names",
    ),
    (
        "core/tests/store.rs",
        4,
        "backups and scratch files under the prefixes of the earlier names",
    ),
    (
        "core/tests/store_fixture_session.rs",
        2,
        "the client name a frozen store was written with",
    ),
    (
        "core/tests/store_hot_journal.rs",
        16,
        "logs and journals left under the earlier names by a crash",
    ),
    (
        "server/src/lib.rs",
        4,
        "the server's scratch prefixes of the earlier names",
    ),
    (
        "server/tests/server.rs",
        2,
        "scratch files a server of an earlier name left",
    ),
    (
        "sync/src/config.rs",
        5,
        "the sync settings formats of the earlier names, refused",
    ),
    ("sync/tests/config.rs", 4, "the refusal of those formats"),
];

/// The occurrences of the earlier names in `bytes`, matched without regard to case.
fn occurrences(bytes: &[u8]) -> usize {
    let lower = bytes.to_ascii_lowercase();
    NAMES_RETIRED
        .iter()
        .map(|name| {
            lower
                .windows(name.len())
                .filter(|window| *window == name.as_bytes())
                .count()
        })
        .sum()
}

/// No earlier name in any file or path of the repository but where `FOLDERS_FROZEN` and `FILES_ALLOWED` say. Only what is checked in (`git ls-files`, as the working tree holds it): builds and scratch files are not.
#[test]
fn earlier_names_appear_only_where_allowed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let output = std::process::Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("git ls-files could not run: {error}"));
    assert!(output.status.success(), "{output:?}");
    let listing = String::from_utf8(output.stdout).unwrap();
    let files: Vec<&str> = listing
        .split('\0')
        .filter(|file| !file.is_empty())
        .collect();
    assert!(files.contains(&"CLAUDE.md"), "{files:?}");
    for (folder, _) in FOLDERS_FROZEN {
        assert!(folder.ends_with('/'), "{folder}");
    }

    let mut found: BTreeMap<&str, usize> = BTreeMap::new();
    let mut lines: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for file in files {
        if FOLDERS_FROZEN
            .iter()
            .any(|(folder, _)| file.starts_with(folder))
        {
            continue;
        }
        let path = root.join(file);
        let bytes =
            std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let count = occurrences(file.as_bytes()) + occurrences(&bytes);
        if count > 0 {
            found.insert(file, count);
            lines.insert(
                file,
                bytes
                    .split(|byte| *byte == b'\n')
                    .enumerate()
                    .filter(|(_, line)| occurrences(line) > 0)
                    .map(|(index, _)| index + 1)
                    .collect(),
            );
        }
    }

    let allowed: BTreeMap<&str, usize> = FILES_ALLOWED
        .iter()
        .map(|(file, count, _)| (*file, *count))
        .collect();
    assert_eq!(allowed.len(), FILES_ALLOWED.len(), "a file listed twice");
    assert!(!allowed.values().any(|count| *count == 0), "{allowed:?}");
    let wrong: Vec<String> = allowed
        .keys()
        .chain(found.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter(|file| allowed.get(*file) != found.get(*file))
        .map(|file| {
            format!(
                "{file}: allowed {}, found {} (lines {:?})",
                allowed.get(file).unwrap_or(&0),
                found.get(file).unwrap_or(&0),
                lines.get(file).cloned().unwrap_or_default(),
            )
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "an earlier name where it is not allowed, or an allowance that no longer holds (CLAUDE.md: \"Don't bring an earlier name back anywhere else\"):\n{}",
        wrong.join("\n")
    );
}
