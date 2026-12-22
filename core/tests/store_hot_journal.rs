//! The hot-journal case of opening a store whose log is under its earlier name, in a test binary of its own: its child process holds a copy of every descriptor the parent has open until it execs, so that a store lock another test of the same process dropped and took again in that moment would be refused as held elsewhere.

mod support;

use std::path::Path;

use akone_core::store::{AnkiImportReplace, StoreOpenMode, StorePaths};
use rusqlite::Connection;
use support::{Scene, store_open, store_open_mode};

/// Set for the child process of `store_log_named_before_the_rename_with_a_hot_journal_is_rolled_back_at_open`: the store's directory.
const HOT_JOURNAL_CHILD_ENV: &str = "SHUHARI_TEST_HOT_JOURNAL_CHILD";

/// A writer of the old build killed mid-transaction leaves a rollback journal beside `ezber.db` and half its changes in it; opening the store renames both, and SQLite rolls the change back under the new name.
#[test]
fn store_log_named_before_the_rename_with_a_hot_journal_is_rolled_back_at_open() {
    if let Some(data) = std::env::var_os(HOT_JOURNAL_CHILD_ENV) {
        // The child: a change to every page of a table, too large for its page cache, so that SQLite writes part of it over the database's pages before the commit, then a crash.
        let connection = Connection::open(Path::new(&data).join("ezber.db")).unwrap();
        connection
            .execute_batch(
                "PRAGMA cache_size = 1; BEGIN; UPDATE test_bulk SET value = zeroblob(500);",
            )
            .unwrap();
        std::process::abort();
    }
    let bulk = |log: &Path| -> String {
        Connection::open(log)
            .unwrap()
            .query_row(
                "SELECT group_concat(hex(value), ',') FROM (SELECT value FROM test_bulk ORDER BY n)",
                [],
                |row| row.get(0),
            )
            .unwrap()
    };
    let scene = Scene::new();
    let paths = StorePaths::new(&scene.data);
    let mut store = store_open(&scene.data);
    store
        .anki_import(&scene.collection, AnkiImportReplace::IfNoDeckImport)
        .unwrap();
    drop(store);
    Connection::open(&paths.log)
        .unwrap()
        .execute_batch(
            "CREATE TABLE test_bulk (n INTEGER PRIMARY KEY, value BLOB NOT NULL); WITH RECURSIVE k(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM k WHERE n < 400) INSERT INTO test_bulk SELECT n, randomblob(500) FROM k;",
        )
        .unwrap();
    std::fs::rename(&paths.log, &paths.log_legacy).unwrap();
    let bulk_before = bulk(&paths.log_legacy);
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "store_log_named_before_the_rename_with_a_hot_journal_is_rolled_back_at_open",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(HOT_JOURNAL_CHILD_ENV, &scene.data)
        .output()
        .unwrap();
    assert!(!output.status.success(), "the child crashed");
    let journal_legacy = scene.data.join("ezber.db-journal");
    assert!(std::fs::metadata(&journal_legacy).unwrap().len() > 0);
    let store = store_open_mode(&scene.data, StoreOpenMode::Existing).unwrap();
    assert_eq!(store.events().unwrap().len(), 1);
    drop(store);
    assert!(!paths.log_legacy.exists() && !journal_legacy.exists());
    assert!(
        !scene.data.join("shuhari.db-journal").exists(),
        "rolled back"
    );
    let connection = Connection::open(&paths.log).unwrap();
    let integrity: String = connection
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(integrity, "ok");
    drop(connection);
    assert_eq!(bulk(&paths.log), bulk_before, "the change was rolled back");
}
