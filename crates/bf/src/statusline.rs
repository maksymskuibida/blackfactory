//! What the harness hands the status line's command on its standard input. The line itself is
//! `cli::views_cmd::cmd_progress`.

use serde_json::Value;
use std::io::Read;
use std::sync::mpsc;
use std::time::Duration;

static PAYLOAD: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();

/// The harness's input on the standard input, read once for the command.
fn payload_text() -> Option<String> {
    PAYLOAD
        .get_or_init(|| stdin_within(Duration::from_millis(300)))
        .clone()
}

/// The session id the harness names in its input, when it is a sound name.
pub fn payload_session() -> Option<String> {
    let v: Value = serde_json::from_str(&payload_text()?).ok()?;
    v.get("session_id")
        .and_then(|x| x.as_str())
        .filter(|x| crate::session::id::valid_id(x))
        .map(str::to_string)
}

fn stdin_within(limit: Duration) -> Option<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut t = String::new();
        let _ = std::io::stdin().read_to_string(&mut t);
        let _ = tx.send(t);
    });
    rx.recv_timeout(limit).ok().filter(|t| !t.trim().is_empty())
}
