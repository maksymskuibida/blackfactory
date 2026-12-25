//! The unit map's stop hook of an installed harness of before is a stub that does nothing.

use crate::common;
use common::*;
use std::path::PathBuf;
use std::process::{Command, Stdio};





fn hook(dir: &std::path::Path, stdin: &str, path: &str, state: &std::path::Path) -> (i32, String) {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/hooks/map-stale.sh");
    // A harness session's variables on this machine must not decide the result: run detached from the
    // harness, `bf` refuses a command that carries them (as `common::hermetic` and `Fx` also scrub).
    let mut c = Command::new("sh")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .arg(script)
        .env("PATH", path)
        .env("CLAUDE_PROJECT_DIR", dir)
        .env("BF_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}

/// A session file as the guard table reads it: the space and intent it is tied to and the conductor mark.
fn tie(fx: &Fx, id: &str, space: Option<&str>, intent: Option<&str>, conductor: bool) {
    let p = fx.project();
    let f = bf::session::files::SessionFile {
        space: space.map(str::to_string),
        intent: intent.map(str::to_string),
        conductor,
        ..Default::default()
    };
    bf::session::files::write(&p, id, &f).unwrap();
}


/// The script is a stub that stays only so that a session started before the swap sees no hook error: it
/// reads its input and says nothing, whatever the project and the session.
#[test]
fn the_stop_hook_script_is_a_stub_that_does_nothing() {
    let fx = Fx::new();
    tie(&fx, "conductor", Some("default"), Some("first"), true);
    let bin_dir = PathBuf::from(env!("CARGO_BIN_EXE_bf"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = format!("{}:/usr/bin:/bin", bin_dir.display());
    let st = fx.state_base.clone();
    let body = r#"{"session_id":"conductor","stop_hook_active":false}"#;
    assert_eq!(hook(&fx.root, body, &path, &st), (0, String::new()));
    assert_eq!(hook(&fx.root, "{}", &path, &st), (0, String::new()));
    let tmp = tempfile::TempDir::new().unwrap();
    assert_eq!(hook(tmp.path(), body, "/usr/bin:/bin", &st), (0, String::new()));
}


