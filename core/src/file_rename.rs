//! Renaming a file into place, the one way every rename in the workspace does it (a store's scratch files, `sync.json`, the app's log rotation, the server's blobs).
//!
//! On Windows a rename can be refused for a moment by another handle:
//! - **On the file it replaces.** `MoveFileExW` with `MOVEFILE_REPLACE_EXISTING`, which `tempfile`'s `persist` calls, is reported to refuse with `ERROR_ACCESS_DENIED` while anything holds that file open, even a handle sharing delete as the standard library's do: a plain read of `sync.json` on another thread, as Home's polling does, would be enough (not confirmed here, as nothing here runs Windows; the Windows-only test below checks it). So a replace goes through `std::fs::rename`, which on that refusal renames again with POSIX semantics, replacing the file under any handle that shares delete. A file being deleted under a reader's handle refuses a rename onto its name the same way for as long as the reader holds it.
//! - **On the file being moved.** Something holding it without delete sharing (an antivirus scanner or the indexer, just after it was written) gives `ERROR_SHARING_VIOLATION`.
//!
//! A rename refused with either error is tried again a few times with growing waits, 1.27 s in all, before the error is given: that covers holders for a moment only. One that holds the file for longer (a SQLite connection, which shares no delete) still refuses, now after the waits, and a lasting refusal (a read-only file, a folder's access list) is given only after them too. Elsewhere a rename is tried once: on Unix nothing holds a rename off, and the same numbers mean other errors there. The waits block whatever lock the caller holds; they never shape what is written.

use std::io;
use std::path::Path;
use std::time::Duration;

use tempfile::TempPath;

/// Windows' `ERROR_ACCESS_DENIED`.
const FILE_RENAME_WINDOWS_ACCESS_DENIED: i32 = 5;

/// Windows' `ERROR_SHARING_VIOLATION`.
const FILE_RENAME_WINDOWS_SHARING_VIOLATION: i32 = 32;

/// How many times a refused rename is tried again.
const FILE_RENAME_RETRIES: u32 = 7;

/// The wait before the first retry; each one after waits twice the one before (10, 20, … 640 ms: 1.27 s in all).
const FILE_RENAME_RETRY_FIRST: Duration = Duration::from_millis(10);

/// How long to wait before trying a rename again, after it failed `failures` times and last with the OS error `raw_os_error`, on Windows or not; `None` to give the error.
fn file_rename_retry_delay(
    raw_os_error: Option<i32>,
    windows: bool,
    failures: u32,
) -> Option<Duration> {
    let transient = matches!(
        raw_os_error,
        Some(FILE_RENAME_WINDOWS_ACCESS_DENIED | FILE_RENAME_WINDOWS_SHARING_VIOLATION)
    );
    (windows && transient && failures < FILE_RENAME_RETRIES)
        .then(|| FILE_RENAME_RETRY_FIRST * (1 << failures))
}

/// Runs `attempt` on `state` until it succeeds or fails for good by `file_rename_retry_delay`, waiting with `sleep` in between; a failed attempt gives `state` back for the next one. The last error is the one given.
fn file_rename_retrying<S>(
    mut state: S,
    mut attempt: impl FnMut(S) -> Result<(), (io::Error, S)>,
    windows: bool,
    mut sleep: impl FnMut(Duration),
) -> io::Result<()> {
    let mut failures = 0;
    loop {
        match attempt(state) {
            Ok(()) => return Ok(()),
            Err((error, back)) => {
                let Some(delay) = file_rename_retry_delay(error.raw_os_error(), windows, failures)
                else {
                    return Err(error);
                };
                sleep(delay);
                failures += 1;
                state = back;
            }
        }
    }
}

/// Renames the finished scratch file `temp` to `target`, replacing what is there when `replace` is set and refusing (`AlreadyExists`) otherwise. On failure the scratch file is removed.
pub fn file_temp_persist(temp: TempPath, target: &Path, replace: bool) -> io::Result<()> {
    if !replace {
        return file_rename_retrying(
            temp,
            |temp| {
                temp.persist_noclobber(target)
                    .map_err(|error| (error.error, error.path))
            },
            cfg!(windows),
            std::thread::sleep,
        );
    }
    // Kept first, which on Windows also clears the temporary attribute `tempfile` gives it, then moved by `std::fs::rename` for its POSIX-semantics replace; until it is moved, `scratch` removes it if dropped.
    let path = temp.keep().map_err(|error| error.error)?;
    let mut scratch = TempPath::try_from_path(path)?;
    file_rename(&scratch, target)?;
    scratch.disable_cleanup(true);
    Ok(())
}

/// `std::fs::rename`, tried again as the module says.
pub fn file_rename(from: &Path, to: &Path) -> io::Result<()> {
    file_rename_retrying(
        (),
        |()| std::fs::rename(from, to).map_err(|error| (error, ())),
        cfg!(windows),
        std::thread::sleep,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCESS_DENIED: Option<i32> = Some(FILE_RENAME_WINDOWS_ACCESS_DENIED);
    const SHARING_VIOLATION: Option<i32> = Some(FILE_RENAME_WINDOWS_SHARING_VIOLATION);

    #[test]
    fn only_a_refusal_on_windows_is_tried_again_with_growing_waits_under_two_seconds() {
        for code in [ACCESS_DENIED, SHARING_VIOLATION] {
            let delays: Vec<Duration> = (0..)
                .map_while(|failures| file_rename_retry_delay(code, true, failures))
                .collect();
            assert_eq!(delays.len(), FILE_RENAME_RETRIES as usize);
            assert_eq!(delays[0], Duration::from_millis(10));
            assert!(delays.windows(2).all(|pair| pair[1] == pair[0] * 2));
            assert!(delays.iter().sum::<Duration>() < Duration::from_secs(2));
            // Unix's EIO and EPIPE have the same numbers.
            assert_eq!(file_rename_retry_delay(code, false, 0), None);
        }
        // Not found, already exists (ERROR_FILE_EXISTS, ERROR_ALREADY_EXISTS), no OS error at all.
        for code in [Some(2), Some(80), Some(183), None] {
            assert_eq!(file_rename_retry_delay(code, true, 0), None, "{code:?}");
        }
    }

    /// Runs `file_rename_retrying` over attempts failing with `errors` in turn, then succeeding; the attempts made and the waits slept.
    fn run(errors: &[io::Error], windows: bool) -> (io::Result<()>, usize, Vec<Duration>) {
        let mut slept = Vec::new();
        let mut attempts = 0;
        let result = file_rename_retrying(
            "state",
            |state| {
                assert_eq!(state, "state", "given back after each failure");
                attempts += 1;
                match errors.get(attempts - 1) {
                    Some(error) => Err((clone(error), state)),
                    None => Ok(()),
                }
            },
            windows,
            |delay| slept.push(delay),
        );
        (result, attempts, slept)
    }

    fn clone(error: &io::Error) -> io::Error {
        match error.raw_os_error() {
            Some(code) => io::Error::from_raw_os_error(code),
            None => io::Error::new(error.kind(), error.to_string()),
        }
    }

    fn os(code: Option<i32>) -> io::Error {
        io::Error::from_raw_os_error(code.unwrap())
    }

    #[test]
    fn a_rename_refused_for_a_moment_on_windows_succeeds_once_it_is_let_through() {
        let errors = [os(ACCESS_DENIED), os(SHARING_VIOLATION), os(ACCESS_DENIED)];
        let (result, attempts, slept) = run(&errors, true);
        result.unwrap();
        assert_eq!(attempts, 4);
        assert_eq!(
            slept,
            [10, 20, 40].map(Duration::from_millis).to_vec(),
            "waits grow"
        );
    }

    #[test]
    fn a_rename_refused_past_the_retries_gives_the_last_error() {
        let errors: Vec<io::Error> = (0..=FILE_RENAME_RETRIES)
            .map(|_| os(ACCESS_DENIED))
            .collect();
        let (result, attempts, slept) = run(&errors, true);
        assert_eq!(result.unwrap_err().raw_os_error(), ACCESS_DENIED);
        assert_eq!(attempts, FILE_RENAME_RETRIES as usize + 1);
        assert_eq!(slept.len(), FILE_RENAME_RETRIES as usize);
    }

    #[test]
    fn any_other_error_and_any_error_off_windows_is_given_at_once() {
        let exists = io::Error::new(io::ErrorKind::AlreadyExists, "exists");
        let (result, attempts, slept) = run(&[exists], true);
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!((attempts, slept.len()), (1, 0));
        let (result, attempts, slept) = run(&[os(ACCESS_DENIED)], false);
        assert_eq!(result.unwrap_err().raw_os_error(), ACCESS_DENIED);
        assert_eq!((attempts, slept.len()), (1, 0));
    }

    #[test]
    fn a_scratch_file_is_renamed_into_place_replacing_or_refusing_and_removed_on_failure() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let scratch = |text: &str| {
            let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            std::fs::write(temp.path(), text).unwrap();
            temp.into_temp_path()
        };
        file_temp_persist(scratch("one"), &target, false).unwrap();
        file_temp_persist(scratch("two"), &target, true).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "two");
        let refused = scratch("three");
        let refused_path = refused.to_path_buf();
        let error = file_temp_persist(refused, &target, false).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert!(!refused_path.exists(), "the scratch file is removed");
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "two");
        // A replace that fails for good (onto a folder holding a file) removes the scratch file too.
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("inside"), "").unwrap();
        let refused = scratch("four");
        let refused_path = refused.to_path_buf();
        file_temp_persist(refused, &folder, true).unwrap_err();
        assert!(!refused_path.exists(), "the scratch file is removed");
        let moved = dir.path().join("moved");
        file_rename(&target, &moved).unwrap();
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "two");
        assert_eq!(
            file_rename(&target, &moved).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    /// Checks on Windows what the module says of it: a replace by `MoveFileExW` alone (`tempfile`'s `persist`) is refused while a reader holds the file it replaces, and ours replaces it at once. Should the first assertion fail, the cause the module names for the failure it was written for is wrong.
    #[cfg(windows)]
    #[test]
    fn on_windows_a_reader_refuses_a_plain_replace_but_not_ours() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        std::fs::write(&target, "old").unwrap();
        let scratch = |text: &str| {
            let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            std::fs::write(temp.path(), text).unwrap();
            temp.into_temp_path()
        };
        let held = std::fs::File::open(&target).unwrap();
        let refused = scratch("plain").persist(&target).unwrap_err();
        assert_eq!(
            refused.error.raw_os_error(),
            Some(FILE_RENAME_WINDOWS_ACCESS_DENIED),
            "{}",
            refused.error
        );
        // The reader holds on throughout, so no wait would let a plain replace through.
        file_temp_persist(scratch("new"), &target, true).unwrap();
        drop(held);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");
    }

    /// On Windows, a scratch file held for a moment without delete sharing, as a scanner may hold a file just written, is moved once it is let go.
    #[cfg(windows)]
    #[test]
    fn on_windows_a_scratch_file_held_for_a_moment_is_moved_once_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        for replace in [false, true] {
            let temp = tempfile::NamedTempFile::new_in(dir.path()).unwrap();
            std::fs::write(temp.path(), "held").unwrap();
            let temp = temp.into_temp_path();
            let held = std::fs::OpenOptions::new()
                .read(true)
                .share_mode(0)
                .open(&temp)
                .unwrap();
            let scanner = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                drop(held);
            });
            file_temp_persist(temp, &target, replace).unwrap();
            scanner.join().unwrap();
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "held");
            std::fs::remove_file(&target).unwrap();
        }
    }
}
