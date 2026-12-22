//! The hot-journal case of opening a store whose log is under its earlier name, in a test binary of its own: its child process holds a copy of every descriptor the parent has open until it execs, so that a store lock another test of the same process dropped and took again in that moment would be refused as held elsewhere.

mod support;

use std::path::Path;

use akone_core::store::{AnkiImportReplace, StoreOpenMode, StorePaths};
use rusqlite::Connection;
use support::{Scene, store_open, store_open_mode};

/// Set for the child process of `store_log_under_an_earlier_name_with_a_hot_journal_is_rolled_back_at_open`: the log it writes to.
const HOT_JOURNAL_CHILD_ENV: &str = "SHUHARI_TEST_HOT_JOURNAL_CHILD";

/// A writer of an old build killed mid-transaction leaves a rollback journal beside its log, `shuhari.db` or `ezber.db`, and half its changes in it; a rename of the log a crash then cut short may have moved the journal ahead of the log, to a newer name (a Shuhari build's from Ezber's, or this build's own). Opening the store renames both, and SQLite rolls the change back under the new name.
#[test]
fn store_log_under_an_earlier_name_with_a_hot_journal_is_rolled_back_at_open() {
    if let Some(log) = std::env::var_os(HOT_JOURNAL_CHILD_ENV) {
        // The child: a change to every page of a table, too large for its page cache, so that SQLite writes part of it over the database's pages before the commit, then a crash.
        let connection = Connection::open(Path::new(&log)).unwrap();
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
    for (log_name, journal_name) in [
        ("shuhari.db", "shuhari.db-journal"),
        ("shuhari.db", "log.db-journal"),
        ("ezber.db", "ezber.db-journal"),
        ("ezber.db", "shuhari.db-journal"),
        ("ezber.db", "log.db-journal"),
    ] {
        let case = format!("{log_name} with {journal_name}");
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
        let retired = scene.data.join(log_name);
        std::fs::rename(&paths.log, &retired).unwrap();
        let bulk_before = bulk(&retired);
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "store_log_under_an_earlier_name_with_a_hot_journal_is_rolled_back_at_open",
                "--exact",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HOT_JOURNAL_CHILD_ENV, &retired)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{case}: the child crashed");
        let journal = scene.data.join(format!("{log_name}-journal"));
        assert!(std::fs::metadata(&journal).unwrap().len() > 0, "{case}");
        std::fs::rename(&journal, scene.data.join(journal_name)).unwrap();
        let store = store_open_mode(&scene.data, StoreOpenMode::Existing)
            .unwrap_or_else(|error| panic!("{case}: {error}"));
        assert_eq!(store.events().unwrap().len(), 1, "{case}");
        drop(store);
        for name in [
            "shuhari.db",
            "ezber.db",
            "shuhari.db-journal",
            "ezber.db-journal",
        ] {
            assert!(!scene.data.join(name).exists(), "{case}: {name}");
        }
        assert!(
            !scene.data.join("log.db-journal").exists(),
            "{case}: rolled back"
        );
        let connection = Connection::open(&paths.log).unwrap();
        let integrity: String = connection
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        assert_eq!(integrity, "ok", "{case}");
        drop(connection);
        assert_eq!(
            bulk(&paths.log),
            bulk_before,
            "{case}: the change was rolled back"
        );
    }
}
