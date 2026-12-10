//! The engine's hook command for the harness's other hooks: the event's payload on standard input, the
//! answer on standard output. It never fails the harness: every error ends in exit 0 with no output.

use super::{pretty, read_stdin, start_dir, Args};
use crate::refusal::R;
use crate::store::Project;
use serde_json::Value;
use std::path::PathBuf;

/// The part of the stop hook's limit (30 s in the harness's settings) the catch-up may use; its lock waits
/// end sooner, with the hook's own cap.
const STOP_CATCH_UP_MS: u64 = 10_000;

pub(crate) fn cmd_hook(args: &Args) -> R<()> {
    let event = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let payload: Value = serde_json::from_str(&read_stdin()).unwrap_or(Value::Null);
    let dir = payload
        .get("cwd")
        .and_then(|c| c.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| start_dir(args));
    if event == "stop-map" {
        // The unit map's stop hook speaks to the conductor session of one intent only, so it opens no
        // project of the workspace's current intent.
        let found = Project::discover_workspace(&dir)
            .or_else(|_| Project::discover_workspace(&start_dir(args)));
        if let Some(v) = found
            .ok()
            .and_then(|p| crate::mapstale::stop_answer(&p, &payload))
        {
            println!("{}", pretty(&v));
        }
        return Ok(());
    }
    let Ok(p) = Project::discover(&dir).or_else(|_| Project::discover(&start_dir(args))) else {
        return Ok(());
    };
    // The end of a turn catches up the steps after a human message that its hook had no time for
    // (`turn_spool`), within a part of this hook's own limit, and says what the flag's part said.
    let mut said = None;
    if event == "stop" {
        let _cap = crate::lock::cap_wait(STOP_CATCH_UP_MS);
        let budget = crate::turn_spool::Budget::of_ms(STOP_CATCH_UP_MS);
        let (say, _) = crate::turn_spool::catch_up(&p, budget);
        if !say.human.is_empty() {
            said = Some(say.human.join("\n\n"));
        }
    }
    match (crate::hooks::run(&p, event, &payload), said) {
        (Ok(Some(mut v)), Some(s)) if v.is_object() => {
            let before = v["systemMessage"].as_str().unwrap_or("").to_string();
            v["systemMessage"] = serde_json::json!(if before.is_empty() {
                s
            } else {
                format!("{before}\n\n{s}")
            });
            println!("{}", pretty(&v));
        }
        (Ok(Some(v)), _) => println!("{}", pretty(&v)),
        (_, Some(s)) => println!("{}", pretty(&serde_json::json!({"systemMessage": s}))),
        _ => {}
    }
    // A stop past its deadline ends the process now, with `bf next` still on its thread (`hooks`).
    if crate::hooks::ended() {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        std::process::exit(0);
    }
    Ok(())
}
