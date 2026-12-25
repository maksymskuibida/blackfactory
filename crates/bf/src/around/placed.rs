//! Where a caller stands for the rules of a lead, kept in the state folder, so that the hook of a tool call does not
//! read every log each time. The answer holds while no log of the workspace changed.

use crate::around::setters::named;
use crate::around::{hooktable, limits};
use crate::context::caller::who::{under_another, Who};
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::PathBuf;

/// An answer is kept only when the logs are older than this. The harness writes the row that says who sent a
/// message shortly after the message, and that changes no log.
const SETTLED_SECS: u64 = 60;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placed {
    /// The caller is an agent, or its session is under another.
    pub under: bool,
    /// The lead named the session as one that sets rules.
    pub sets_rules: bool,
    /// The entries of the hook table that stand on the human's word.
    pub on_word: BTreeSet<String>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    logs: String,
    placed: Placed,
}

/// What the logs look like without a read of them, and whether the newest of them is settled.
fn look(p: &Project) -> (String, bool) {
    let mut logs = vec![p.workspace_log_path()];
    for (space, intent) in layout::intents_of(&p.root) {
        if let Ok(q) = p.clone().with_intent(&space, &intent) {
            logs.push(q.log_path());
        }
    }
    let mut newest = 0;
    let mut said = String::new();
    for log in logs {
        let Ok(m) = std::fs::metadata(&log) else {
            continue;
        };
        let at = m.modified().ok();
        let at = at.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        let at = at.unwrap_or_default();
        newest = newest.max(at.as_secs());
        said.push_str(&format!(
            "{} {} {}\n",
            log.display(),
            m.len(),
            at.as_nanos()
        ));
    }
    let settled = newest + SETTLED_SECS < util::now_secs();
    (util::sha256_hex(said.as_bytes()), settled)
}

fn file(p: &Project, who: &Who) -> Option<PathBuf> {
    let agent = if who.agent.is_empty() { "" } else { ".agents" };
    let name = hooktable::safe_name(&who.session)?;
    Some(
        p.state_dir()
            .join("placed")
            .join(format!("{name}{agent}.json")),
    )
}

/// Where the caller stands, or nothing when the workspace log does not read.
pub fn of(cx: &mut Cx, who: &Who) -> Option<Placed> {
    let p = cx.project().clone();
    // The look comes before the read, so a line written meanwhile makes the kept answer old.
    let (logs, settled) = look(&p);
    let file = file(&p, who);
    let kept = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
    let kept = kept.and_then(|text| serde_json::from_str::<Kept>(&text).ok());
    if let Some(kept) = kept.filter(|k| k.logs == logs) {
        return Some(kept.placed);
    }
    let lines = cx.workspace_lines().ok()?;
    let placed = Placed {
        sets_rules: who.agent.is_empty() && named(&lines).contains(&who.session),
        on_word: limits::on_word(&lines),
        under: under_another(cx, who),
    };
    if let Some(file) = file.filter(|_| settled) {
        let kept = Kept {
            logs,
            placed: placed.clone(),
        };
        // An answer that cannot be kept is asked again.
        let _ = serde_json::to_string(&kept).map(|text| util::atomic_write(&file, text.as_bytes()));
    }
    Some(placed)
}
