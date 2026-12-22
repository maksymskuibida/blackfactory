//! What a fired hook entry does that is not a plain text: a command run by the shell with a deadline.
//! A command never fails the hook: whatever it does, the caller gets text or nothing.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The longest a command of a hook entry runs when nothing says less.
pub const DEFAULT_DEADLINE: Duration = Duration::from_secs(2);
/// The most output of a command that is kept, in bytes.
pub const MAX_OUTPUT: usize = 16 * 1024;

/// A text a fired entry hands back, and an optional line for the human.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub text: String,
    pub human_line: Option<String>,
}

/// The deadline for a hook whose limit is `limit_secs`, keeping `margin_secs` of it for the answer.
pub fn deadline_for(limit_secs: u64, margin_secs: u64) -> Duration {
    let room = Duration::from_secs(limit_secs.saturating_sub(margin_secs));
    DEFAULT_DEADLINE.min(room)
}

/// Runs `line` with `/bin/sh -c` in `cwd` with the given variables added. The output is the standard
/// output, trimmed, cut at `MAX_OUTPUT`; the exit code and the error output are ignored. A command that
/// is still running at the deadline is killed and gives no output.
pub fn run_command(
    line: &str,
    cwd: &Path,
    env: &[(&str, &str)],
    deadline: Duration,
) -> Option<String> {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c")
        .arg(line)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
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
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < deadline => {
                std::thread::sleep(Duration::from_millis(2));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                // The reader ends when the pipe closes; a grandchild holding it open is not waited for.
                return None;
            }
        }
    }
    let bytes = reader.join().ok()?;
    let text = String::from_utf8_lossy(&bytes).trim().to_string();
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_output_of_a_command_is_its_text() {
        let t = run_command("echo hello", Path::new("/"), &[], Duration::from_secs(5));
        assert_eq!(t.as_deref(), Some("hello"));
    }

    #[test]
    fn the_variables_reach_the_command_and_the_folder_is_the_one_given() {
        let t = run_command(
            "echo $BF_HOOK_EVENT; pwd",
            Path::new("/tmp"),
            &[("BF_HOOK_EVENT", "stop")],
            Duration::from_secs(5),
        )
        .unwrap();
        assert!(t.starts_with("stop\n"));
        assert!(t.contains("tmp"));
    }

    #[test]
    fn a_command_that_fails_or_says_nothing_gives_no_text_and_no_error() {
        assert_eq!(
            run_command("exit 3", Path::new("/"), &[], DEFAULT_DEADLINE),
            None
        );
        assert_eq!(
            run_command("echo oops >&2", Path::new("/"), &[], DEFAULT_DEADLINE),
            None
        );
        assert_eq!(
            run_command("echo kept; exit 3", Path::new("/"), &[], DEFAULT_DEADLINE).as_deref(),
            Some("kept")
        );
    }

    #[test]
    fn a_command_past_its_deadline_is_killed() {
        let t0 = Instant::now();
        let t = run_command(
            "sleep 30; echo late",
            Path::new("/"),
            &[],
            Duration::from_millis(150),
        );
        assert_eq!(t, None);
        assert!(t0.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn the_output_is_cut() {
        let t = run_command(
            "head -c 100000 /dev/zero | tr '\\0' x",
            Path::new("/"),
            &[],
            Duration::from_secs(5),
        )
        .unwrap();
        assert_eq!(t.len(), MAX_OUTPUT);
    }

    #[test]
    fn the_deadline_keeps_a_margin_of_the_hooks_limit() {
        assert_eq!(deadline_for(30, 6), DEFAULT_DEADLINE);
        assert_eq!(deadline_for(5, 4), Duration::from_secs(1));
        assert_eq!(deadline_for(3, 6), Duration::ZERO);
    }
}
