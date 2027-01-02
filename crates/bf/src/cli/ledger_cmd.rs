//! `bf ledger`: Claude's own ledger file as data, the items that wait for the human first.

use super::{out, Args};
use crate::around::ledger_data::{engine_of, with_texts, write_data};
use crate::context::caller::who::{under_another, Who};
use crate::flowcmd::gather::data_dir;
use crate::refusal::R;
use crate::standing::ledger::{read_ledger, FILE};
use crate::statecache::Cx;
use crate::strings::t;
use serde_json::json;

/// The ledger with what the engine knows: what waits for the human and what the checklist says. With no
/// ledger file yet, that alone.
pub(crate) fn cmd_ledger(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let ledger = read_ledger(&p);
    let written = ledger.view.is_some();
    let who = super::views_cmd::who_runs(args);
    let mut v = crate::around::view::view(cx, &who)?;
    let mut json = ledger.view.clone().unwrap_or_else(|| json!({}));
    json["engine"] = engine_of(cx, &v);
    with_texts(cx, &mut json)?;
    if written {
        let mut file = json.clone();
        if under_another(cx, &who) {
            let leads = crate::around::view::view(cx, &Who::default())?;
            file["engine"] = engine_of(cx, &leads);
        }
        write_data(&p, &file)?;
    }
    if crate::around::reading::is_panels(args) {
        // Which job the session works on is its own, so the file for everyone does not hold it.
        use crate::around::reading::{has_its_own, job_of};
        let (session, job) = (&who.session, job_of(&p, &who.session));
        json["session"] = json!({"job": job, "own": has_its_own(&p, session)});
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
