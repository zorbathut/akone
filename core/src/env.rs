//! The seams through which the outside world reaches the core: time and randomness; and the check every program makes of its environment variables at start (`env_retired_check`).

use std::ffi::OsString;

use crate::NAMES_RETIRED;
use crate::error::{Error, ErrorUser};

/// The prefix of the environment variables the programs read. Each is read by its exact name, which on Windows the system looks up without regard to case, as Windows compares variable names.
const ENV_PREFIX: &str = "AKONE_";

/// Refuses an environment (the names of its variables, as `std::env::vars_os` gives them) that sets any variable named with the prefix of one of the program's earlier names (`NAMES_RETIRED`: `SHUHARI_`, `EZBER_`), naming the first by name and the variable that replaces it. Such a variable is refused at start, not ignored: an ignored `SHUHARI_DATA_DIR` would open the real store, which a release build syncs. On Windows names are compared without regard to case, as Windows compares them.
pub fn env_retired_check(names: impl IntoIterator<Item = OsString>) -> Result<(), Error> {
    env_retired_find(names, cfg!(windows))
}

/// `env_retired_check`, comparing names without regard to ASCII case when `case_ignored`.
fn env_retired_find(
    names: impl IntoIterator<Item = OsString>,
    case_ignored: bool,
) -> Result<(), Error> {
    let prefixes: Vec<String> = NAMES_RETIRED
        .iter()
        .map(|name| format!("{}_", name.to_ascii_uppercase()))
        .collect();
    let mut retired: Vec<(String, usize)> = names
        .into_iter()
        .filter_map(|name| {
            let bytes = name.as_encoded_bytes();
            let prefix = prefixes.iter().find(|prefix| {
                bytes.get(..prefix.len()).is_some_and(|start| {
                    if case_ignored {
                        start.eq_ignore_ascii_case(prefix.as_bytes())
                    } else {
                        start == prefix.as_bytes()
                    }
                })
            })?;
            Some((name.to_string_lossy().into_owned(), prefix.len()))
        })
        .collect();
    retired.sort();
    match retired.into_iter().next() {
        None => Ok(()),
        Some((name, prefix_len)) => Err(ErrorUser::EnvRetired {
            replacement: format!("{ENV_PREFIX}{}", &name[prefix_len..]),
            name,
        }
        .into()),
    }
}

/// A point in time as the user's device saw it: Unix milliseconds and the local offset from UTC then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub time_ms: i64,
    pub utc_offset_minutes: i32,
}

pub trait Clock: Send {
    fn now(&mut self) -> Moment;
}

pub trait Random: Send {
    fn bytes_16(&mut self) -> [u8; 16];
}

/// A random 128-bit identifier as UUID text (version 4 layout, so the text is a well-formed UUID).
pub(crate) fn random_id(random: &mut dyn Random) -> String {
    uuid::Builder::from_random_bytes(random.bytes_16())
        .into_uuid()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(names: &[&str]) -> Vec<OsString> {
        names.iter().map(OsString::from).collect()
    }

    /// The name refused and its replacement, or None.
    fn refused(given: &[&str], case_ignored: bool) -> Option<(String, String)> {
        match env_retired_find(names(given), case_ignored) {
            Ok(()) => None,
            Err(Error::User(ErrorUser::EnvRetired { name, replacement })) => {
                Some((name, replacement))
            }
            Err(error) => panic!("{given:?}: {error}"),
        }
    }

    #[test]
    fn a_variable_of_an_earlier_name_is_refused_naming_its_replacement() {
        for case_ignored in [false, true] {
            assert_eq!(
                refused(
                    &["HOME", "AKONE_DATA_DIR", "XEZBER_X", "XSHUHARI_X", "EZBER"],
                    case_ignored
                ),
                None
            );
            for (given, expected) in [
                (
                    &["HOME", "EZBER_SYNC_ALLOW", "EZBER_DATA_DIR"][..],
                    ("EZBER_DATA_DIR", "AKONE_DATA_DIR"),
                ),
                (
                    &["SHUHARI_SYNC_ALLOW", "AKONE_DATA_DIR"],
                    ("SHUHARI_SYNC_ALLOW", "AKONE_SYNC_ALLOW"),
                ),
                (
                    &["SHUHARI_DATA_DIR", "EZBER_DATA_DIR"],
                    ("EZBER_DATA_DIR", "AKONE_DATA_DIR"),
                ),
            ] {
                assert_eq!(
                    refused(given, case_ignored),
                    Some((expected.0.to_string(), expected.1.to_string())),
                    "{given:?}"
                );
            }
        }
    }

    /// On Windows, where `Shuhari_Data_Dir` is the variable `SHUHARI_DATA_DIR`, names are refused in any case; elsewhere only as the programs ever read them.
    #[test]
    fn a_variable_of_an_earlier_name_is_refused_in_any_case_where_case_is_ignored() {
        for given in ["Shuhari_Data_Dir", "ezber_sync_allow"] {
            assert_eq!(refused(&[given], false), None, "{given}");
            let (name, replacement) = refused(&[given], true).expect(given);
            assert_eq!(name, given);
            assert!(
                replacement.starts_with(ENV_PREFIX)
                    && replacement[ENV_PREFIX.len()..] == given[given.find('_').unwrap() + 1..],
                "{replacement}"
            );
        }
    }

    #[test]
    fn this_platform_ignores_case_only_on_windows() {
        let ignored = env_retired_check(names(&["Shuhari_Data_Dir"])).is_err();
        assert_eq!(ignored, cfg!(windows));
    }
}
