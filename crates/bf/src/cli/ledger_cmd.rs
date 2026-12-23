//! `bf ledger`: Claude's own ledger file as data, the items that wait for the human first.

use super::{out, Args};
use crate::around::ledger::ledger_view;
use crate::around::waiting::Wait;
use crate::around::who::{under_another, Who};
use crate::flow::page::parse;
use crate::flowcmd::gather::{data_dir, fault_words};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::path::PathBuf;

const FILE: &str = "ledger.md";

/// The ledger as it stands, or the last version that read.
pub(crate) struct Ledger {
    /// `None` with no file yet, or a file that never read.
    pub view: Option<Value>,
    /// The sentence that names the line the file does not read at.
    pub fault: Option<String>,
}

impl Ledger {
    /// The items that wait for the human.
    pub fn waits(&self) -> Vec<Wait> {
        let text = |i: &Value, key: &str| i[key].as_str().unwrap_or("").to_string();
        self.view
            .iter()
            .flat_map(|v| v["waiting_for_you"].as_array().into_iter().flatten())
            .map(|i| Wait::Ledger {
                id: text(i, "id"),
                sentence: text(i, "sentence"),
            })
            .collect()
    }
}

/// Where the last version that read is kept, in the state folder: a read of the status writes nothing
/// into the project.
fn kept(p: &Project) -> PathBuf {
    let name = ["ledger", p.space(), p.intent(), "json"].join(".");
    p.state_dir().join(name)
}

pub(crate) fn read_ledger(p: &Project) -> Ledger {
    ledger_of(p, true)
}

/// The ledger as `read_ledger` gives it, with no copy kept of a version that reads.
pub(crate) fn peek_ledger(p: &Project) -> Ledger {
    ledger_of(p, false)
}

fn ledger_of(p: &Project, keep: bool) -> Ledger {
    let last = || {
        let text = std::fs::read_to_string(kept(p)).ok()?;
        serde_json::from_str(&text).ok()
    };
    let none = Ledger {
        view: None,
        fault: None,
    };
    // A fault, with what the reader gets instead: the last version that read, or nothing.
    let at_fault = |why: String| {
        let view = last();
        let shown = if view.is_some() {
            "around.ledger.shows_last"
        } else {
            "around.ledger.shows_none"
        };
        Ledger {
            view,
            fault: Some([why, t(shown, &[])].join(" ")),
        }
    };
    let text = match std::fs::read_to_string(p.layout.intent_git().join(FILE)) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return none,
        Err(e) => return at_fault(t("around.ledger.unreadable", &[("why", &e.to_string())])),
    };
    match parse(FILE, &text) {
        Ok(page) => {
            let view = serde_json::to_value(ledger_view(&page)).ok();
            let new = |v: &&Value| keep && last().as_ref() != Some(*v);
            if let Some(view) = view.as_ref().filter(new) {
                // Without the kept copy a later fault has nothing to fall back to, and no more.
                let _ = std::fs::create_dir_all(p.state_dir());
                let _ = crate::util::atomic_write(&kept(p), view.to_string().as_bytes());
            }
            Ledger { view, fault: None }
        }
        Err(e) => at_fault(t(
            "around.ledger.fault",
            &[
                ("line", &e.line.to_string()),
                ("why", &fault_words(&e.fault)),
            ],
        )),
    }
}

fn engine_of(cx: &mut Cx, v: &super::views_cmd::View) -> Value {
    let mut engine = v.data.clone();
    engine["rules"] = json!(crate::around::limits::history(cx));
    engine["waiting"] = json!(v.waiting);
    engine["checklist"] = json!(v.checklist);
    engine
}

fn write_data(p: &Project, data: &Value) -> R<()> {
    let dir = data_dir(p);
    std::fs::create_dir_all(&dir)?;
    crate::util::atomic_write(
        &dir.join("ledger.json"),
        serde_json::to_string_pretty(data)?.as_bytes(),
    )?;
    Ok(())
}

/// The hook's action: the data file as `bf ledger --json` gives it to a lead. The panel shows this one file to
/// the human, so it never holds the view of a worker, whoever writes it.
pub(crate) fn refresh(cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let ledger = read_ledger(&p);
    if let (Some(mut data), None) = (ledger.view, ledger.fault) {
        let v = super::views_cmd::view(cx, &Who::default())?;
        data["engine"] = engine_of(cx, &v);
        write_data(&p, &data)?;
    }
    Ok(())
}

/// The ledger with what the engine knows: what waits for the human and what the checklist says. With no
/// ledger file yet, that alone.
pub(crate) fn cmd_ledger(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let ledger = read_ledger(&p);
    let written = ledger.view.is_some();
    let who = super::views_cmd::who_runs(args);
    let mut v = super::views_cmd::view(cx, &who)?;
    let mut json = ledger.view.clone().unwrap_or_else(|| json!({}));
    json["engine"] = engine_of(cx, &v);
    if written {
        let mut file = json.clone();
        if under_another(cx, &who) {
            let leads = super::views_cmd::view(cx, &Who::default())?;
            file["engine"] = engine_of(cx, &leads);
        }
        write_data(&p, &file)?;
    }
    super::views_cmd::shown(args, cx, &mut v, crate::flowcmd::listing::Prints::Words);
    out(args, &json, || {
        let mut lines = v.waiting.clone();
        lines.extend(v.checklist.iter().cloned());
        lines.extend(v.texts.iter().cloned());
        lines.push(if written {
            t(
                "around.ledger.written",
                &[(
                    "path",
                    &data_dir(&p).join("ledger.json").display().to_string(),
                )],
            )
        } else {
            t(
                "around.ledger.not_yet",
                &[(
                    "path",
                    &p.layout.intent_git().join(FILE).display().to_string(),
                )],
            )
        });
        lines.join("\n")
    });
    Ok(())
}
