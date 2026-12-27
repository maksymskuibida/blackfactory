//! `bf oldrun start|done|aside|list|facts|check|units|outside|outside-ask|readback|ask|read|clear`: the runs started on the old flow. The old run's log is
//! read and never written; what the engine keeps about it is the state folder and the workspace log.

use super::{project_unchecked, Args};
use crate::hook::{shape, MakeCx};
use crate::oldrun::{
    answers, by_hand, detect, facts, idea, outside_git as outside_files, questions, state,
};
use crate::refusal::{from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};

mod carried;
mod check_cmd;
mod facts_cmd;
mod files;
mod gate_page;
mod list_cmd;
mod outside;
mod readback_cmd;
mod reading_cmd;
mod state_cmd;
mod units_cmd;
mod waits;
mod whose;

pub(crate) use carried::found;
pub(super) use gate_page::Move;
pub(super) use outside::{all_of, outside_git};
pub(crate) use state_cmd::{file_waiting_asides, takes_entries};

/// The commands of old runs name their run themselves, so none needs the session to be tied to an intent:
/// a session that still works on the old run is exactly the one that runs them.
pub(crate) fn cmd_oldrun(args: &Args, make_cx: &MakeCx) -> R<()> {
    let p = project_unchecked(args)?;
    let cx = &mut make_cx(&p);
    match args.pos.get(1).map(|x| x.as_str()) {
        Some("start") => state_cmd::cmd_start(args, cx),
        Some("done") => state_cmd::cmd_done(args, cx),
        Some("aside") => state_cmd::cmd_aside(args, cx),
        Some("list") | None => list_cmd::cmd_list(args, &p),
        Some("facts") => facts_cmd::cmd_facts(args, cx),
        Some("check") => check_cmd::cmd_check(args, cx),
        Some("outside") => outside::cmd_outside(args, cx),
        Some("outside-ask") => outside::cmd_outside_ask(args, cx),
        Some("units") => units_cmd::cmd_units(args, cx),
        Some("readback") => readback_cmd::cmd_readback(args, cx),
        Some("ask") => reading_cmd::cmd_ask(args, cx),
        Some("read") => reading_cmd::cmd_read(args, cx),
        Some("clear") => reading_cmd::cmd_clear(args, cx),
        Some(other) => Err(from_key("oldrun.no_command", &[("command", other)])),
    }
}

/// The run the command names: `space/intent`, both names well formed, with a log of the old flow.
fn run_of(args: &Args, p: &Project) -> R<(String, String, String, PathBuf)> {
    let Some(run) = args.pos.get(2) else {
        return Err(from_key("oldrun.no_run", &[]));
    };
    let Some((space, intent)) = state::split_run(run) else {
        return Err(from_key("oldrun.bad_run", &[("run", run)]));
    };
    match detect::log_file(&p.root, space, intent) {
        Some(log) if shape::of_log(&log) == shape::Shape::Old => {
            Ok((run.clone(), space.into(), intent.into(), log))
        }
        _ => Err(from_key("oldrun.not_old", &[("run", run)])),
    }
}

/// The facts of a run, read from its log and the workspace log.
fn facts_of(cx: &Cx, run: &str, space: &str, intent: &str, log: &Path) -> R<facts::Facts> {
    let p = cx.project();
    let intent_log = BufReader::new(fs::File::open(log).map_err(|e| Fail::Error(format!("{e}")))?);
    let workspace = fs::File::open(p.workspace_log_path())
        .ok()
        .filter(|_| p.workspace_log_path() != log)
        .map(BufReader::new);
    let mut f = facts::read(run, intent_log, workspace, intent);
    // The question records and the file of the idea lie beside the log: `<intent>/records` for `<intent>/log/events.jsonl`.
    if let Some(dir) = log.parent().and_then(Path::parent) {
        answers::answers_from_records(&mut f, &dir.join("records"));
        questions::fill(&mut f, &dir.join("records"));
        idea::fill(&mut f, dir);
    }
    let sources = by_hand::sources(cx, space, &f.rules)?;
    f.by_hand = by_hand::read(&sources, &f.rules);
    let gone = sources.iter().filter(|x| x.gone || x.text.is_none());
    f.unread.extend(gone.map(facts::Unread::source));
    outside_files::mark_gone(&mut f);
    // A drain that was stopped after its write leaves a message in both places.
    f.unrecorded = crate::turn_spool::old_run_messages(p, space, intent);
    f.unrecorded.retain(|m| !f.held.contains(&m.spool));
    Ok(f)
}
