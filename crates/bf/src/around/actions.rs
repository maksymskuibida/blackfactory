//! What a fired hook entry does that is not a plain text: a command run by the shell with a deadline.
//! A command never fails the hook: whatever it does, the caller gets text or nothing.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The longest a command of a hook entry runs when nothing says less.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(2);
/// The most output of a command that is kept, in bytes.
pub const MAX_OUTPUT: usize = 16 * 1024;

/// The deadline for a hook whose limit is `limit_secs`, keeping `margin_secs` of it for the answer.
pub fn deadline_for(limit_secs: u64, margin_secs: u64) -> Duration {
    let room = Duration::from_secs(limit_secs.saturating_sub(margin_secs));
    DEFAULT_DEADLINE.min(room)
}

/// What a command of an entry came to.
#[derive(Debug, PartialEq, Eq)]
pub enum Ran {
    /// Its standard output, trimmed and cut at `MAX_OUTPUT`.
    Said(String),
    Nothing,
    /// Still running at the deadline, and stopped with everything it started.
    Stopped,
}

/// Runs `line` with `/bin/sh -c` in `cwd` with the given variables added, until `until`. The exit code and
/// the error output are ignored. The command has a process group of its own, so a child it leaves in the
/// background holds the hook no longer than the command itself may.
pub fn run_command(line: &str, cwd: &Path, env: &[(&str, &str)], until: Instant) -> Ran {
    run_checked(line, cwd, env, until).0
}

/// `run_command`, with whether the command ended by itself and well.
pub fn run_checked(line: &str, cwd: &Path, env: &[(&str, &str)], until: Instant) -> (Ran, bool) {
    if Instant::now() >= until {
        return (Ran::Stopped, false);
    }
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(line)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0);
    for (k, v) in env {
        cmd.env(k, v);
    }
    crate::key::hide(&mut cmd);
    let Ok(mut child) = cmd.spawn() else {
        return (Ran::Nothing, false);
    };
    let Some(mut out) = child.stdout.take() else {
        return (Ran::Nothing, false);
    };
    let group = child.id() as libc::pid_t;
    let (send, got) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            match out.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if buf.len() < MAX_OUTPUT {
                        buf.extend_from_slice(&chunk[..n.min(MAX_OUTPUT - buf.len())]);
                    }
                }
            }
        }
        let _ = send.send(buf);
    });
    // The pipe closes when the command and everything that holds its output have ended.
    let read = got.recv_timeout(until.saturating_duration_since(Instant::now()));
    let mut well = false;
    let ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                well = status.success();
                break true;
            }
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(2)),
            _ => break false,
        }
    };
    if !ended || read.is_err() {
        // SAFETY: a signal to the group this call made; it holds no memory of this process.
        unsafe { libc::kill(-group, libc::SIGKILL) };
        let _ = child.wait();
    }
    match read {
        Ok(bytes) if ended => {
            let text = String::from_utf8_lossy(&bytes).trim().to_string();
            if text.is_empty() {
                (Ran::Nothing, well)
            } else {
                (Ran::Said(text), well)
            }
        }
        _ => (Ran::Stopped, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn within(ms: u64) -> Instant {
        Instant::now() + Duration::from_millis(ms)
    }

    #[test]
    fn the_output_of_a_command_is_its_text() {
        let t = run_command("echo hello", Path::new("/"), &[], within(5000));
        assert_eq!(t, Ran::Said("hello".into()));
    }

    #[test]
    fn the_variables_reach_the_command_and_the_folder_is_the_one_given() {
        let Ran::Said(t) = run_command(
            "echo $BF_HOOK_EVENT; pwd",
            Path::new("/tmp"),
            &[("BF_HOOK_EVENT", "stop")],
            within(5000),
        ) else {
            panic!("the command says something")
        };
        assert!(t.starts_with("stop\n"));
        assert!(t.contains("tmp"));
    }

    #[test]
    fn a_command_that_fails_or_says_nothing_gives_no_text_and_no_error() {
        assert_eq!(
            run_command("exit 3", Path::new("/"), &[], within(2000)),
            Ran::Nothing
        );
        assert_eq!(
            run_command("echo oops >&2", Path::new("/"), &[], within(2000)),
            Ran::Nothing
        );
        assert_eq!(
            run_command("echo kept; exit 3", Path::new("/"), &[], within(2000)),
            Ran::Said("kept".into())
        );
    }

    #[test]
    fn a_command_past_its_deadline_is_killed() {
        let t0 = Instant::now();
        for line in ["sleep 30; echo late", "sleep 30 & echo early"] {
            let t = run_command(line, Path::new("/"), &[], within(150));
            assert_eq!(t, Ran::Stopped, "{line}");
        }
        assert!(t0.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn the_output_is_cut() {
        let Ran::Said(t) = run_command(
            "head -c 100000 /dev/zero | tr '\\0' x",
            Path::new("/"),
            &[],
            within(5000),
        ) else {
            panic!("the command says something")
        };
        assert_eq!(t.len(), MAX_OUTPUT);
    }

    #[test]
    fn the_deadline_keeps_a_margin_of_the_hooks_limit() {
        assert_eq!(deadline_for(30, 6), DEFAULT_DEADLINE);
        assert_eq!(deadline_for(5, 4), Duration::from_secs(1));
        assert_eq!(deadline_for(3, 6), Duration::ZERO);
    }
}
