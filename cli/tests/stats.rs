//! `shuhari-cli stats`, driven as a user would: the collection's statistics and one deck's, an unknown deck refused, and nothing written.

use std::process::Command;

use shuhari_core::test_support::{SessionScene, tree_state};

const CLI: &str = env!("CARGO_BIN_EXE_shuhari-cli");

/// Runs `shuhari-cli` with `args`; its standard output, or a failure with everything it printed.
fn cli(args: &[&str]) -> Result<String, String> {
    let output = Command::new(CLI).args(args).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    if output.status.success() {
        Ok(stdout)
    } else {
        assert!(!stderr.contains("panicked"), "{stderr}");
        Err(format!("{stdout}{stderr}"))
    }
}

#[test]
fn stats_shows_the_collection_and_a_deck_and_writes_nothing() {
    // The review deck imported, its Turkish deck handed over and a model loaded, with no session left open.
    let scene = SessionScene::new();
    drop(scene.session());
    let data = scene.scene.data.to_str().unwrap();
    let before: Vec<_> = tree_state(&scene.scene.data)
        .into_iter()
        .filter(|(path, _)| !path.starts_with("index"))
        .collect();
    let collection = cli(&["stats", "--data-dir", data]).unwrap();
    let deck = cli(&["stats", "--data-dir", data, "--deck", "a languages::Türkçe"]).unwrap();
    assert!(!collection.is_empty() && !deck.is_empty());
    assert_ne!(collection, deck);
    let unknown = cli(&["stats", "--data-dir", data, "--deck", "a languages::Türk"]).unwrap_err();
    assert!(unknown.contains("a languages::Türk"), "{unknown}");
    let after: Vec<_> = tree_state(&scene.scene.data)
        .into_iter()
        .filter(|(path, _)| !path.starts_with("index"))
        .collect();
    assert_eq!(after, before);
}
