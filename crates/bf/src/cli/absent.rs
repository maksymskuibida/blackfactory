//! `bf absent status`: the run's human-absent flag. No subcommand sets or releases it.

use super::{checked, out, Args};
use crate::absent;
use crate::hook::MakeCx;
use crate::refusal::{refuse, R};
use crate::strings::t;

pub(crate) fn cmd_absent(args: &Args, make_cx: &MakeCx) -> R<()> {
    // The bare word reads the flag, as `status` does.
    let sub = args.pos.get(1).map(|x| x.as_str());
    if !matches!(sub, None | Some("status")) {
        return Err(refuse(
            t("absent.refuse.what", &[]),
            t("absent.refuse.why", &[]),
            &[&t("absent.refuse.step", &[])],
            t("absent.refuse.worked", &[]),
        ));
    }
    let mut cx = checked(args, make_cx)?;
    let p = cx.project().clone();
    // The hook of a typed message may have had no time to move the flag. That step comes first, as in `bf next`.
    let said = if crate::hook::shape::writable(&p) && !crate::reader::is_reader(&p) {
        crate::upkeep::catch_up::catch_up(&mut cx, crate::turn_spool::Budget::of_ms(60_000)).0
    } else {
        Default::default()
    };
    let st = cx.state_now()?.clone();
    let mut v = absent::status_json(&st);
    // The hooks leave no mark on a machine without the key, so nobody counted there.
    let reader = crate::reader::is_reader(&p);
    let never: Vec<&str> = match reader {
        true => Vec::new(),
        false => crate::hooks::unreached(&p)
            .iter()
            .map(|e| e.event)
            .collect(),
    };
    let (journal, torn) = crate::hooks::journal_tail(&p, 5);
    v["checked"] = serde_json::json!(!reader);
    v["hooks_never_reached"] = serde_json::json!((!reader).then_some(&never));
    v["said"] = serde_json::json!(said.all());
    v["waits"] = serde_json::json!(journal);
    v["torn_waits"] = serde_json::json!(torn);
    out(args, &v, || {
        let mut lines = said.all();
        lines.push(crate::reader::mark_all(&p, &absent::status_text(&st)));
        if reader {
            lines.push(t("absent.status.not_counted", &[]));
        }
        if !never.is_empty() {
            lines.push(t(
                "absent.status.unreached",
                &[("events", &crate::hooks::unreached_list(&p))],
            ));
        }
        for l in &journal {
            lines.push(t("absent.status.waits", &[("line", l)]));
        }
        if torn > 0 {
            lines.push(t("absent.status.torn", &[("n", &torn.to_string())]));
        }
        lines.join("\n")
    });
    Ok(())
}
