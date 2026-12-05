//! `bf space show` (S-14): what a space holds and the writes put back. Built by unit U-28 and
//! unit U-29; here it looks at the files and prints the put-back lines (U-28) with the notes of code
//! knowledge (U-29: path, commit, fresh or stale, changed outside the engine). `--put-back <n>` goes to
//! the put-back of `spacefiles::edit`.

use super::super::{start_dir, Args};
use crate::refusal::R;
use crate::store::Project;

pub(crate) fn cmd_show(args: &Args) -> R<()> {
    let p = Project::discover_workspace(&start_dir(args))?;
    if args.flag("put-back").is_some() {
        // The text found was written by another hand: no worker reads it (D-65, TH-1).
        if super::super::real_zone(&p).is_some()
            || args.flag("token").is_some()
            || super::super::token_place(args).is_some()
        {
            return Err(crate::refusal::from_key(
                "cli.refusal.put_back.workers",
                &[],
            ));
        }
    }
    super::super::enforce_zone(&p, args)?;
    let ctx = args.context()?;
    if let Some(n) = args.flag("put-back") {
        let mut v = crate::spacefiles::edit::put_back(&p, n)?;
        // The context line names the space the event belongs to, not the calling session's (S-14).
        v["intent"] = serde_json::Value::Null;
        if args.has("json") {
            println!("{}", super::super::data_pretty(args, &v));
        } else {
            let ctx = crate::strings::context_line(v["space"].as_str(), None);
            if !ctx.is_empty() {
                println!("{ctx}");
            }
            let lines: Vec<&str> = v["lines"]
                .as_array()
                .map(|l| l.iter().filter_map(|x| x.as_str()).collect())
                .unwrap_or_default();
            println!("{}", lines.join("\n"));
        }
        return Ok(());
    }
    let look = crate::spacefiles::look(&p);
    let notes = crate::knowledge::space_show_notes(&p, &ctx.space);
    let v = serde_json::json!({"space": ctx.space, "put_back": look, "notes": notes});
    super::super::out(args, &v, || {
        let mut lines = look.clone();
        if notes.is_empty() {
            lines.push(crate::strings::t(
                "knowledge.show.none",
                &[("space", &ctx.space)],
            ));
        }
        lines.extend(notes.iter().cloned());
        lines.join("\n")
    });
    Ok(())
}
