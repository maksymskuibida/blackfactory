//! The status line prints with no input and comes back when its input stays open.

use crate::common;
use common::*;

#[test]
fn the_status_line_returns_when_stdin_stays_open_and_silent() {
    use std::process::{Command, Stdio};
    let fx = Fx::new();
    let mut c = hermetic(Command::new(bin()))
        .env("BF_STATE_HOME", &fx.state_base)
        .arg("progress")
        .current_dir(&fx.root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let _held_open = c.stdin.take().unwrap();
    let start = std::time::Instant::now();
    while start.elapsed() < std::time::Duration::from_secs(20) {
        if c.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let returned = start.elapsed() < std::time::Duration::from_secs(20);
    if !returned {
        let _ = c.kill();
    }
    let status = c.wait().unwrap();
    assert!(
        returned && status.success(),
        "bf progress hung on an open stdin"
    );
}

#[test]
fn the_status_line_still_prints_with_no_input() {
    let fx = Fx::new();
    let o = fx.bf_stdin(&fx.root, &["progress"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(!o.stdout.trim().is_empty());
}
