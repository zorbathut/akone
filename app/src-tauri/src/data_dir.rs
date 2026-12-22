//! Where the app keeps its data. A development build never touches the real data directory: it refuses to start unless `SHUHARI_DATA_DIR` names one, and refuses one that is the real directory under another name. A release build uses `SHUHARI_DATA_DIR` if it is set and otherwise the real directory, where the store creates itself by its own rules on first start:
//!
//! - On Linux (and any Unix but Android) the XDG data directory, `$XDG_DATA_HOME/akone` (by default `~/.local/share/akone`).
//! - On Windows `<Local AppData>\akone-store`, the folder found by asking the system for the user's Local AppData (`win32::known_folder`), not by `%LOCALAPPDATA%`. Not `%LOCALAPPDATA%\Akone`, which is where the per-user installer puts the app itself (and where its updates and uninstaller work), nor Tauri's app data folder named by the identifier, which the uninstaller offers to delete; and not under the roaming `%APPDATA%`, which a domain may copy to other machines, where the copy would carry this device's id and sync credentials and sync as this device. Windows compares names without regard to case, and so does the development build's check.
//!
//! Under the program's earlier names the real directory was `shuhari` (on Windows `shuhari-store`) and before that `ezber` (`ezber-store`), in the same place, each named by `DataDirNames::of` from its name in `NAMES_RETIRED`. A store in one of them is moved by hand, once, with the app closed; until it is, a release build refuses to start, as it does while more than one of the three folders holds a store, rather than start a store of its own beside the real one (`data_dir_moved_check`). A file left at an old path in place of the folder, saying where it went, counts as moved; it also stops an old build from making an empty store there. A development build refuses all three folders.
//!
//! On Android the store is in the app's private directory instead (`run_android` in `lib.rs`).

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use akone_core::NAMES_RETIRED;
use akone_core::error::names_text;
use akone_core::store::StorePaths;

use crate::dto::{ErrorKind, ErrorReport};

pub const DATA_DIR_ENV: &str = "SHUHARI_DATA_DIR";

/// The program's name, as the real data directory's folder is named after it (`DataDirNames::of`).
const DATA_DIR_NAME: &str = "akone";

/// The names of the real data directory's folder (`data_dir_default`).
struct DataDirNames {
    /// In the XDG data directory, on Unix.
    #[cfg_attr(windows, allow(dead_code))]
    xdg: String,
    /// Under the user's Local AppData, on Windows.
    #[cfg_attr(not(windows), allow(dead_code))]
    windows: String,
}

impl DataDirNames {
    /// The folder's names under the program's name `name` (`DATA_DIR_NAME`, or one of `NAMES_RETIRED`).
    fn of(name: &str) -> DataDirNames {
        DataDirNames {
            xdg: name.to_string(),
            windows: format!("{name}-store"),
        }
    }
}

/// The environment the data directory (and the Anki collection the import suggests) is resolved from: the variables everywhere, and on Windows the user's known folders.
#[derive(Clone, Debug, Default)]
pub struct DataDirEnv {
    pub shuhari_data_dir: Option<OsString>,
    pub xdg_data_home: Option<OsString>,
    pub home: Option<OsString>,
    /// The user's Local AppData (Windows only); None elsewhere, or when the system does not say.
    pub local_app_data: Option<PathBuf>,
    /// The user's roaming AppData (Windows only), where Anki keeps its profiles there; None elsewhere, or when the system does not say.
    pub roaming_app_data: Option<PathBuf>,
}

impl DataDirEnv {
    pub fn current() -> DataDirEnv {
        #[cfg(windows)]
        let (local_app_data, roaming_app_data) = {
            use crate::win32::{KnownFolder, known_folder};
            let known = |folder| match known_folder(folder) {
                Ok(path) => Some(path),
                Err(error) => {
                    eprintln!("akone: the system does not say where {folder:?} is: {error}");
                    None
                }
            };
            (
                known(KnownFolder::LocalAppData),
                known(KnownFolder::RoamingAppData),
            )
        };
        #[cfg(not(windows))]
        let (local_app_data, roaming_app_data) = (None, None);
        DataDirEnv {
            shuhari_data_dir: std::env::var_os(DATA_DIR_ENV),
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
            home: std::env::var_os("HOME"),
            local_app_data,
            roaming_app_data,
        }
    }
}

/// An absolute path from a variable; None when unset or empty. A relative value is refused for `SHUHARI_DATA_DIR` by the caller; XDG says to ignore one.
#[cfg(not(windows))]
fn path_absolute(value: &Option<OsString>) -> Option<PathBuf> {
    value
        .as_ref()
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
}

/// The data directory for a development (`debug`) or release build.
pub fn data_dir_resolve(env: &DataDirEnv, debug: bool) -> Result<PathBuf, ErrorReport> {
    let given = env
        .shuhari_data_dir
        .as_ref()
        .filter(|value| !value.is_empty());
    match given {
        Some(value) if PathBuf::from(value).is_absolute() => {
            let given = PathBuf::from(value);
            if debug {
                data_dir_not_real(env, &given)?;
            }
            Ok(given)
        }
        Some(value) => Err(ErrorReport::app(
            ErrorKind::User,
            "data-dir-not-absolute",
            format!(
                "{DATA_DIR_ENV} must be an absolute path, got {}",
                PathBuf::from(value).display()
            ),
        )),
        None if debug => Err(ErrorReport::app(
            ErrorKind::User,
            "data-dir-required",
            format!(
                "this is a development build: set {DATA_DIR_ENV} to the absolute path of a scratch data directory. A development build never uses the real one."
            ),
        )),
        None => {
            let real = data_dir_real(env)?;
            data_dir_moved_check(env, &real)?;
            Ok(real)
        }
    }
}

/// The directory a release build uses when `SHUHARI_DATA_DIR` is not set.
fn data_dir_real(env: &DataDirEnv) -> Result<PathBuf, ErrorReport> {
    data_dir_default(env, &DataDirNames::of(DATA_DIR_NAME))
}

/// Where the real directory was under the program's earlier names, in the order of `NAMES_RETIRED`.
fn data_dirs_retired(env: &DataDirEnv) -> Result<Vec<PathBuf>, ErrorReport> {
    NAMES_RETIRED
        .iter()
        .map(|name| data_dir_default(env, &DataDirNames::of(name)))
        .collect()
}

/// Refuses, for a release build, to use the real directory while a store is still in one of its folders under the program's earlier names, or while more than one of the three folders holds a store: either way, the store the user has used may not be the one the app would open.
fn data_dir_moved_check(env: &DataDirEnv, real: &Path) -> Result<(), ErrorReport> {
    let retired = data_dirs_retired(env)?;
    let mut holding = Vec::new();
    for dir in std::iter::once(real).chain(retired.iter().map(PathBuf::as_path)) {
        if dir_holds_store(dir)? {
            holding.push(dir);
        }
    }
    match holding.as_slice() {
        [] => Ok(()),
        [only] if *only == real => Ok(()),
        [only] => Err(ErrorReport::app(
            ErrorKind::User,
            "data-dir-not-moved",
            format!(
                "the store is still in {}, its folder under an earlier name of the program: with the app closed, move that folder to {} (rename it), and leave a file at {} in its place",
                only.display(),
                real.display(),
                only.display()
            ),
        )),
        several => Err(ErrorReport::app(
            ErrorKind::User,
            "data-dir-several",
            format!(
                "{} each hold a store, and this version uses {}, the others being its folders under earlier names of the program. With the app closed, keep the store you have been using, in {} (move it there if it is in another), and move the rest out of the way, leaving a file at each old folder in its place",
                names_text(
                    &several
                        .iter()
                        .map(|dir| dir.display().to_string())
                        .collect::<Vec<_>>()
                ),
                real.display(),
                real.display()
            ),
        )),
    }
}

/// Whether `dir` is a directory with a store in it. A file at `dir` (left in place of a folder moved away) is no store.
fn dir_holds_store(dir: &Path) -> Result<bool, ErrorReport> {
    match std::fs::metadata(dir) {
        Ok(metadata) if metadata.is_dir() => Ok(StorePaths::new(dir).log_present()?),
        Ok(_) => Ok(false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(ErrorReport::internal(format!("{}: {error}", dir.display()))),
    }
}

/// The directory a release build uses when `SHUHARI_DATA_DIR` is not set, under the folder names `names`.
#[cfg(windows)]
fn data_dir_default(env: &DataDirEnv, names: &DataDirNames) -> Result<PathBuf, ErrorReport> {
    env.local_app_data
        .as_ref()
        .filter(|local| local.is_absolute())
        .map(|local| local.join(&names.windows))
        .ok_or_else(|| {
            ErrorReport::app(
                ErrorKind::User,
                "data-dir-unknown",
                format!("cannot tell where the data directory is: the system does not say where the user's Local AppData folder is; set {DATA_DIR_ENV}"),
            )
        })
}

/// The directory a release build uses when `SHUHARI_DATA_DIR` is not set, under the folder names `names`.
#[cfg(not(windows))]
fn data_dir_default(env: &DataDirEnv, names: &DataDirNames) -> Result<PathBuf, ErrorReport> {
    if let Some(xdg) = path_absolute(&env.xdg_data_home) {
        return Ok(xdg.join(&names.xdg));
    }
    path_absolute(&env.home).map(|home| home.join(".local/share").join(&names.xdg)).ok_or_else(|| {
        ErrorReport::app(
            ErrorKind::User,
            "data-dir-unknown",
            format!("cannot tell where the data directory is: neither XDG_DATA_HOME nor HOME is an absolute path; set {DATA_DIR_ENV}"),
        )
    })
}

/// A path made absolute as the system would read it (`std::path::absolute`: on Windows that drops trailing dots and spaces from names, which Windows ignores), with its longest existing part then resolved (symbolic links, `.` and `..`) and the rest appended as given.
fn path_resolved(path: &Path) -> PathBuf {
    // Fails only for an empty path; both paths compared are absolute.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    for ancestor in path.ancestors() {
        if let Ok(resolved) = std::fs::canonicalize(ancestor) {
            let rest = path.strip_prefix(ancestor).unwrap_or(Path::new(""));
            return rest
                .components()
                .filter(|part| *part != Component::CurDir)
                .fold(resolved, |path, part| path.join(part));
        }
    }
    path
}

/// Whether two resolved paths name the same place: on Windows without regard to case, as its filesystems compare names (the part of a path that does not exist yet is kept as given, in whatever case).
fn path_same(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

/// Refuses, for a development build, a directory that is the real one under another name, or one of the real one's under the program's earlier names.
fn data_dir_not_real(env: &DataDirEnv, given: &Path) -> Result<(), ErrorReport> {
    let given = path_resolved(given);
    // Without HOME or XDG_DATA_HOME (on Windows, the known folder) there is no real directory to collide with.
    let reals = std::iter::once(data_dir_real(env))
        .chain(
            NAMES_RETIRED
                .iter()
                .map(|name| data_dir_default(env, &DataDirNames::of(name))),
        )
        .flatten();
    for real in reals {
        if path_same(&given, &path_resolved(&real)) {
            return Err(ErrorReport::app(
                ErrorKind::User,
                "data-dir-real",
                format!(
                    "{DATA_DIR_ENV} names the real data directory ({}); a development build needs a scratch directory",
                    real.display()
                ),
            ));
        }
    }
    Ok(())
}

/// The data directory for this build.
pub fn data_dir_current(env: &DataDirEnv) -> Result<PathBuf, ErrorReport> {
    data_dir_resolve(env, cfg!(debug_assertions))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    fn env(shuhari: Option<&str>, xdg: Option<&str>, home: Option<&str>) -> DataDirEnv {
        DataDirEnv {
            shuhari_data_dir: shuhari.map(OsString::from),
            xdg_data_home: xdg.map(OsString::from),
            home: home.map(OsString::from),
            ..DataDirEnv::default()
        }
    }

    #[cfg(windows)]
    fn env_windows(shuhari: Option<&str>, local: Option<&Path>) -> DataDirEnv {
        DataDirEnv {
            shuhari_data_dir: shuhari.map(OsString::from),
            // Read on Unix only: never the real directory on Windows.
            xdg_data_home: Some(OsString::from(r"C:\xdg")),
            home: Some(OsString::from(r"C:\home")),
            local_app_data: local.map(Path::to_path_buf),
            roaming_app_data: None,
        }
    }

    fn refused(result: Result<PathBuf, ErrorReport>) -> ErrorReport {
        let error = result.expect_err("refused");
        assert_eq!(error.kind, ErrorKind::User, "{error:?}");
        assert!(error.message.contains(DATA_DIR_ENV), "{error:?}");
        error
    }

    #[cfg(not(windows))]
    #[test]
    fn a_development_build_needs_an_absolute_data_dir_and_never_uses_the_real_one() {
        let real = env(None, Some("/home/u/.local/share"), Some("/home/u"));
        assert_eq!(
            refused(data_dir_resolve(&real, true)).code,
            "data-dir-required"
        );
        assert_eq!(
            refused(data_dir_resolve(
                &env(Some(""), None, Some("/home/u")),
                true
            ))
            .code,
            "data-dir-required"
        );
        assert_eq!(
            refused(data_dir_resolve(
                &env(Some("scratch/data"), None, Some("/home/u")),
                true
            ))
            .code,
            "data-dir-not-absolute"
        );
        assert_eq!(
            data_dir_resolve(
                &env(
                    Some("/tmp/x/data"),
                    Some("/home/u/.local/share"),
                    Some("/home/u")
                ),
                true
            )
            .unwrap(),
            PathBuf::from("/tmp/x/data")
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_development_build_refuses_the_real_data_dir_however_it_is_named() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let real = home.join(".local/share/akone");
        std::fs::create_dir_all(&real).unwrap();
        let link = root.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let home_text = home.to_str().unwrap();
        for given in [
            real.clone(),
            link.clone(),
            home.join(".local/share/./akone"),
            home.join(".local/share/akone/"),
        ] {
            let error = refused(data_dir_resolve(
                &env(Some(given.to_str().unwrap()), None, Some(home_text)),
                true,
            ));
            assert_eq!(error.code, "data-dir-real", "{}", given.display());
        }
        let xdg = root.path().join("xdg");
        std::fs::create_dir_all(xdg.join("akone")).unwrap();
        let error = refused(data_dir_resolve(
            &env(
                Some(xdg.join("akone").to_str().unwrap()),
                Some(xdg.to_str().unwrap()),
                Some(home_text),
            ),
            true,
        ));
        assert_eq!(error.code, "data-dir-real");
        let scratch = root.path().join("scratch");
        assert_eq!(
            data_dir_resolve(
                &env(Some(scratch.to_str().unwrap()), None, Some(home_text)),
                true
            )
            .unwrap(),
            scratch
        );
    }

    /// What one of the three folders is: a store, a file left in place of a store moved away, or nothing.
    #[cfg(unix)]
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Folder {
        Store,
        Tombstone,
        Absent,
    }

    /// Every way the folder now and the two from the program's earlier names can stand: a release build refuses while an earlier one holds a store, or while more than one holds a store, naming each that does; a file left in place of a folder, or no folder, holds none. A development build refuses all three folders, store or none.
    #[cfg(unix)]
    #[test]
    fn a_release_build_refuses_while_a_store_is_in_a_folder_of_an_earlier_name_or_in_more_than_one()
    {
        let folders = [Folder::Store, Folder::Tombstone, Folder::Absent];
        for real in folders {
            for shuhari in folders {
                for ezber in folders {
                    let root = tempfile::tempdir().unwrap();
                    let home = root.path().join("home");
                    let share = home.join(".local/share");
                    std::fs::create_dir_all(&share).unwrap();
                    // The log under each folder's own name, as a store there would have it before it is opened.
                    let dirs = [
                        (share.join("akone"), "log.db", real),
                        (share.join("shuhari"), "shuhari.db", shuhari),
                        (share.join("ezber"), "ezber.db", ezber),
                    ];
                    for (dir, log, folder) in &dirs {
                        match folder {
                            Folder::Store => {
                                std::fs::create_dir_all(dir).unwrap();
                                std::fs::write(dir.join(log), b"").unwrap();
                            }
                            Folder::Tombstone => {
                                std::fs::write(dir, b"moved to ~/.local/share/akone").unwrap()
                            }
                            Folder::Absent => {}
                        }
                    }
                    let case = format!("{real:?} {shuhari:?} {ezber:?}");
                    let result =
                        data_dir_resolve(&env(None, None, Some(home.to_str().unwrap())), false);
                    let holding: Vec<&PathBuf> = dirs
                        .iter()
                        .filter(|(_, _, folder)| *folder == Folder::Store)
                        .map(|(dir, _, _)| dir)
                        .collect();
                    match holding.as_slice() {
                        [] => assert_eq!(result.unwrap(), dirs[0].0, "{case}"),
                        [only] if *only == &dirs[0].0 => {
                            assert_eq!(result.unwrap(), dirs[0].0, "{case}")
                        }
                        _ => {
                            let error = result.expect_err(&case);
                            assert_eq!(error.kind, ErrorKind::User, "{case}");
                            let code = if holding.len() == 1 {
                                "data-dir-not-moved"
                            } else {
                                "data-dir-several"
                            };
                            assert_eq!(error.code, code, "{case}");
                            for dir in &holding {
                                assert!(
                                    error.message.contains(dir.to_str().unwrap()),
                                    "{case}: {error:?}"
                                );
                            }
                            assert!(
                                error.message.contains(dirs[0].0.to_str().unwrap()),
                                "{case}: {error:?}"
                            );
                        }
                    }
                    // A development build refuses each folder, whatever it holds.
                    for (dir, _, _) in &dirs {
                        let given = refused(data_dir_resolve(
                            &env(
                                Some(dir.to_str().unwrap()),
                                None,
                                Some(home.to_str().unwrap()),
                            ),
                            true,
                        ));
                        assert_eq!(given.code, "data-dir-real", "{case}: {}", dir.display());
                    }
                }
            }
        }
    }

    /// The folders of the earlier names are found under XDG_DATA_HOME as the real one is, and a development build refuses them by any spelling of the path; given a directory, a release build uses it, wherever the default directories' stores are.
    #[cfg(unix)]
    #[test]
    fn the_folders_of_earlier_names_follow_xdg_and_are_refused_however_named() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("home");
        let home_text = home.to_str().unwrap();
        let xdg = root.path().join("xdg");
        for name in ["shuhari", "ezber"] {
            std::fs::create_dir_all(xdg.join(name)).unwrap();
            std::fs::write(xdg.join(name).join(format!("{name}.db")), b"").unwrap();
            let error = data_dir_resolve(
                &env(None, Some(xdg.to_str().unwrap()), Some(home_text)),
                false,
            )
            .expect_err("refused");
            assert_eq!(error.code, "data-dir-not-moved", "{name}");
            assert!(
                error.message.contains(xdg.join(name).to_str().unwrap()),
                "{error:?}"
            );
            std::fs::remove_dir_all(xdg.join(name)).unwrap();
            for given in [xdg.join(format!("./{name}")), xdg.join(format!("{name}/"))] {
                let error = refused(data_dir_resolve(
                    &env(
                        Some(given.to_str().unwrap()),
                        Some(xdg.to_str().unwrap()),
                        Some(home_text),
                    ),
                    true,
                ));
                assert_eq!(error.code, "data-dir-real", "{}", given.display());
            }
        }
        std::fs::create_dir_all(xdg.join("ezber")).unwrap();
        std::fs::write(xdg.join("ezber/ezber.db"), b"").unwrap();
        let scratch = root.path().join("scratch");
        assert_eq!(
            data_dir_resolve(
                &env(
                    Some(scratch.to_str().unwrap()),
                    Some(xdg.to_str().unwrap()),
                    Some(home_text)
                ),
                false
            )
            .unwrap(),
            scratch
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn this_build_is_a_development_build_and_refuses_without_the_variable() {
        assert_eq!(
            refused(data_dir_current(&DataDirEnv {
                home: Some("/home/u".into()),
                local_app_data: Some(r"C:\Users\u\AppData\Local".into()),
                ..DataDirEnv::default()
            }))
            .code,
            "data-dir-required"
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn a_release_build_uses_the_variable_then_xdg_then_home() {
        assert_eq!(
            data_dir_resolve(&env(Some("/d"), Some("/x"), Some("/h")), false).unwrap(),
            PathBuf::from("/d")
        );
        assert_eq!(
            refused(data_dir_resolve(
                &env(Some("d"), Some("/x"), Some("/h")),
                false
            ))
            .code,
            "data-dir-not-absolute"
        );
        assert_eq!(
            data_dir_resolve(&env(None, Some("/x"), Some("/h")), false).unwrap(),
            PathBuf::from("/x/akone")
        );
        assert_eq!(
            data_dir_resolve(&env(None, Some("relative"), Some("/h")), false).unwrap(),
            PathBuf::from("/h/.local/share/akone")
        );
        assert_eq!(
            data_dir_resolve(&env(None, Some(""), Some("/h")), false).unwrap(),
            PathBuf::from("/h/.local/share/akone")
        );
        assert_eq!(
            refused(data_dir_resolve(&env(None, None, None), false)).code,
            "data-dir-unknown"
        );
        assert_eq!(
            refused(data_dir_resolve(&env(None, None, Some("h")), false)).code,
            "data-dir-unknown"
        );
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_release_build_uses_the_variable_then_the_local_app_data_known_folder() {
        let local = Path::new(r"C:\Users\u\AppData\Local");
        assert_eq!(
            data_dir_resolve(&env_windows(Some(r"D:\d"), Some(local)), false).unwrap(),
            PathBuf::from(r"D:\d")
        );
        assert_eq!(
            refused(data_dir_resolve(
                &env_windows(Some("d"), Some(local)),
                false
            ))
            .code,
            "data-dir-not-absolute"
        );
        assert_eq!(
            data_dir_resolve(&env_windows(None, Some(local)), false).unwrap(),
            local.join("akone-store")
        );
        assert_eq!(
            refused(data_dir_resolve(&env_windows(None, None), false)).code,
            "data-dir-unknown"
        );
        assert_eq!(
            refused(data_dir_resolve(
                &env_windows(None, Some(Path::new("Local"))),
                false
            ))
            .code,
            "data-dir-unknown"
        );
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_release_build_refuses_while_a_store_is_in_a_folder_of_an_earlier_name() {
        for (retired, log) in [("shuhari-store", "shuhari.db"), ("ezber-store", "ezber.db")] {
            let root = tempfile::tempdir().unwrap();
            let local = root.path().join("Local");
            std::fs::create_dir_all(local.join(retired)).unwrap();
            let resolve = || data_dir_resolve(&env_windows(None, Some(&local)), false);
            assert_eq!(resolve().unwrap(), local.join("akone-store"));
            std::fs::write(local.join(retired).join(log), b"").unwrap();
            assert_eq!(resolve().expect_err("refused").code, "data-dir-not-moved");
            std::fs::create_dir_all(local.join("akone-store")).unwrap();
            std::fs::write(local.join(r"akone-store\log.db"), b"").unwrap();
            assert_eq!(resolve().expect_err("refused").code, "data-dir-several");
            std::fs::remove_dir_all(local.join(retired)).unwrap();
            std::fs::write(local.join(retired), b"moved").unwrap();
            assert_eq!(resolve().unwrap(), local.join("akone-store"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_development_build_refuses_the_real_data_dir_in_any_case() {
        let root = tempfile::tempdir().unwrap();
        let local = root.path().join("Local");
        std::fs::create_dir_all(&local).unwrap();
        assert_eq!(
            refused(data_dir_resolve(&env_windows(None, Some(&local)), true)).code,
            "data-dir-required"
        );
        let real_named = |name: &str| {
            let given = root.path().join(name);
            refused(data_dir_resolve(
                &env_windows(Some(given.to_str().unwrap()), Some(&local)),
                true,
            ))
            .code
        };
        // Before the store exists, and after.
        for _ in 0..2 {
            for name in [
                r"Local\akone-store",
                r"LOCAL\AKONE-STORE",
                r"local\.\Akone-Store",
                r"Local\akone-store\",
                r"Local\akone-store.",
                r"Local\akone-store ",
                r"Local\akone-store. .",
                r"Local\shuhari-store",
                r"LOCAL\SHUHARI-STORE",
                r"local\Shuhari-Store.",
                r"Local\ezber-store",
                r"LOCAL\EZBER-STORE",
                r"local\Ezber-Store ",
            ] {
                assert_eq!(real_named(name), "data-dir-real", "{name}");
            }
            std::fs::create_dir_all(local.join("akone-store")).unwrap();
        }
        let scratch = root.path().join("scratch");
        assert_eq!(
            data_dir_resolve(
                &env_windows(Some(scratch.to_str().unwrap()), Some(&local)),
                true
            )
            .unwrap(),
            scratch
        );
    }
}
