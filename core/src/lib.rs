//! The Akone core: the event log, the Anki snapshot store and the index derived from it.
//!
//! Nothing here reads the wall clock, draws its own randomness or knows a default path: the clock and random source are passed in (`env`), and the data directory is always given by the caller.

pub mod anki_index;
pub mod anki_package;
pub mod anki_read;
pub mod anki_render;
pub mod anki_snapshot;
pub mod answer_time;
pub mod card_browse;
pub mod card_history;
pub mod deck_cost;
pub mod deck_handover;
pub mod deck_import;
pub mod efficiency;
pub mod env;
pub mod error;
pub mod event;
pub mod event_ledger;
pub mod file_rename;
pub mod guessable;
pub mod history;
pub mod indicator;
pub mod media;
pub mod model;
pub mod model_fingerprint;
pub mod model_source;
pub mod scheduler;
pub mod session;
pub mod settings;
pub mod stats;
pub mod store;
pub mod store_event;
pub mod store_file;
pub mod study;
pub mod template;

pub use error::{Error, ErrorUser};

/// The program's earlier names, lowercase, the latest first: Shuhari (until 2026-12-21), then Ezber (until 2026-12-01). The one list of them: the environment prefixes the programs refuse (`env::env_retired_check`) and the app's data folders it guards are made from it, and the test that keeps them out of everything else reads it. A later rename puts the name it retires first. The store's and the server's own earlier file names are closed lists of their own: those names no longer follow the program's.
pub const NAMES_RETIRED: [&str; 2] = ["shuhari", "ezber"];

// The test support is also compiled into this crate's own integration tests, where it names the crate `akone_core`; this lets it do so here too.
#[cfg(feature = "test-support")]
extern crate self as akone_core;

#[cfg(feature = "test-support")]
// Compiled as library code here, where clippy asks for a `Default` beside each fixture's `new`; the tests build fixtures with `new` only.
#[allow(clippy::new_without_default)]
#[path = "../tests/support/mod.rs"]
pub mod test_support;
