//! `bf oldrun list`: every old run and how far it is.

use super::super::{out, Args};
use crate::oldrun::{detect, state};
use crate::refusal::R;
use crate::store::Project;
use crate::strings;
use serde_json::json;

pub(super) fn cmd_list(args: &Args, p: &Project) -> R<()> {
    let mut rows: Vec<(String, String)> = Vec::new();
    let state_dir = p.state_dir();
    for (run, log) in crate::oldrun::old_runs(&p.root) {
        let word = match state::entry(&state_dir, &run) {
            Some(e) => e.word().to_string(),
            None if detect::never_used(&log, &state_dir, &run) => "empty".to_string(),
            // Only the state folder of the key machine says how far a run is.
            None if crate::reader::is_reader(p) => "unknown".to_string(),
            None => "open".to_string(),
        };
        rows.push((run, word));
    }
    let v = json!({"runs": rows.iter().map(|(r, w)| json!({"run": r, "state": w})).collect::<Vec<_>>()});
    out(args, &v, || {
        if rows.is_empty() {
            return strings::t("oldrun.list.none", &[]);
        }
        rows.iter()
            .map(|(r, w)| {
                let word = strings::t(&format!("oldrun.state.{w}"), &[]);
                strings::t("oldrun.list.row", &[("run", r), ("state", &word)])
            })
            .collect::<Vec<_>>()
            .join("\n")
    });
    Ok(())
}
