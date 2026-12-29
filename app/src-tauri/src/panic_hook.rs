//! Every panic's message goes to stderr with its thread and a backtrace: stderr is the terminal on Linux, `app.log` in a Windows release build (`log_file`) and logcat on Android (`logcat`), so a panic on a user's machine can be traced from the log. Rust's own hook prints a backtrace only when `RUST_BACKTRACE` is set, which no user sets. Release builds carry no debug information, so their frames name functions but no files or lines on Linux and Android, and nothing on Windows; the message names where it panicked either way.

use std::backtrace::Backtrace;

/// Replaces the panic hook for the whole process; called once, first thing, after stdout and stderr are pointed where they go.
pub fn panic_hook_install() {
    std::panic::set_hook(Box::new(|info| {
        let thread = std::thread::current();
        let backtrace = Backtrace::force_capture();
        eprintln!(
            "akone: thread '{}' {info}\nakone: backtrace:\n{backtrace}",
            thread.name().unwrap_or("<unnamed>")
        );
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set in the child process the test starts, which installs the hook and panics.
    const CHILD_ENV: &str = "AKONE_TEST_PANIC_HOOK_CHILD";

    #[test]
    fn a_panic_prints_its_message_and_a_backtrace() {
        if std::env::var_os(CHILD_ENV).is_some() {
            panic_hook_install();
            panic!("the panic hook's test panic");
        }
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "panic_hook::tests::a_panic_prints_its_message_and_a_backtrace",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_ENV, "1")
            .env_remove("RUST_BACKTRACE")
            .env_remove("RUST_LIB_BACKTRACE")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{stderr}");
        assert!(stderr.contains("the panic hook's test panic"), "{stderr}");
        let (_, backtrace) = stderr
            .split_once("akone: backtrace:\n")
            .unwrap_or_else(|| panic!("no backtrace: {stderr}"));
        let frames = backtrace
            .lines()
            .filter(|line| {
                line.trim_start()
                    .split_once(": ")
                    .is_some_and(|(index, _)| index.parse::<u32>().is_ok())
            })
            .count();
        assert!(frames > 1, "{stderr}");
        // The hook's own frame, which inlining cannot remove: it is called through a pointer. Windows names frames only from a PDB, which the tests' build (`CARGO_PROFILE_DEV_DEBUG=0` in CI) does not make.
        #[cfg(unix)]
        assert!(backtrace.contains("panic_hook_install"), "{stderr}");
    }
}
