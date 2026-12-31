//! A reader that stops early, such as `head -c 200`.

use crate::common;
use common::*;
use std::fs;
use std::io::Read;

/// Run a command whose reader takes 200 bytes and goes away. Gives the exit code and the error text.
fn cut_short(fx: &Fx, args: &[&str]) -> (Option<i32>, String) {
    let home = fx.state_base.parent().unwrap().join("account-home");
    fs::create_dir_all(&home).unwrap();
    let mut child = std::process::Command::new(bin())
        .args(args)
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_TEST_ACCOUNT_HOME", &home)
        .env("HOME", &home)
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut start = [0; 200];
    let mut out = child.stdout.take().unwrap();
    out.read_exact(&mut start).unwrap();
    drop(out);
    let ended = child.wait_with_output().unwrap();
    let stderr = String::from_utf8_lossy(&ended.stderr).to_string();
    (ended.status.code(), stderr)
}

/// It ends the command quietly: no panic, and the exit code of the command itself.
#[test]
fn a_reader_that_stops_early_ends_the_command_quietly() {
    let fx = Fx::light_intent();
    let why = "Never at night. ".repeat(4_000);
    for n in 0..5 {
        let what = format!("Thing {n}.");
        fx.must(&["decision", "add", "--important", "--what", &what, "--why", &why, "--undo", "U.", "--redo-cost", "C."]);
    }
    let list = ["decision", "list"];
    // More than a pipe holds, so the command is still writing when the reader goes away.
    for more in [&[][..], &["--json"]] {
        let call = [&list[..], more].concat();
        assert!(fx.must(&call).stdout.len() > 200_000, "{more:?}");
        let (code, stderr) = cut_short(&fx, &call);
        assert_eq!(code, Some(0), "{stderr}");
        assert_eq!(stderr, "");
    }
    // A refusal stays one, with nobody there to read it.
    let (code, _) = cut_short(&fx, &["gate", "show", &"x".repeat(100), "--json"]);
    assert_eq!(code, Some(2));
}
