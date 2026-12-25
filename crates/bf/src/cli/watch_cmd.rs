//! `bf watch`: the pulse, waiting for a slow place. A session starts it in the background.

use super::{out, Args};
use crate::around::watch::{self, Ask, Wakes, LIFE, MINUTES, SLOW_AFTER};
use crate::context::caller::who::Who;
use crate::refusal::{err, R};
use crate::statecache::Cx;
use crate::strings::t;

/// The caller: whom the guard named, or the session the command runs in.
fn caller(args: &Args, cx: &Cx) -> Who {
    match crate::context::caller::take(cx.project(), args) {
        Ok(c) => crate::context::caller::who::of_caller(&c),
        Err(_) => super::views_cmd::who_runs(args),
    }
}

/// What ends the watch, as `--wake` and `--every` say. It has no default: only the session knows what else wakes it.
fn wakes(args: &Args) -> R<Wakes> {
    let bad = |key: &str, given: &str| Err(err(t(key, &[("given", given)])));
    let every = super::pulse_cmd::minutes(args, "every", "around.watch.every")?;
    match args.flag("wake").map(str::trim) {
        Some("time") if every.is_none() => Ok(Wakes::Time),
        Some("time") => bad("around.watch.every.time", ""),
        Some("slow") => match every.map(|n| n.ceil() as u64) {
            Some(every) if every > 0 => Ok(Wakes::Slow { every }),
            _ => bad("around.watch.every", args.flag("every").unwrap_or("")),
        },
        _ => bad("around.watch.wake.choose", ""),
    }
}

pub(crate) fn cmd_watch(args: &Args, cx: &mut Cx) -> R<()> {
    if args.pos.len() > 1 {
        return Err(err(t("around.watch.usage", &[])));
    }
    let wakes = wakes(args)?;
    let life = match wakes {
        Wakes::Time => MINUTES,
        Wakes::Slow { .. } => LIFE,
    };
    let bad = "around.watch.minutes";
    let ask = Ask {
        wakes,
        minutes: super::pulse_cmd::minutes(args, "minutes", bad)?.unwrap_or(life),
        slow_after: super::pulse_cmd::minutes(args, "slow-after", bad)?.unwrap_or(SLOW_AFTER),
        remote: args.has("remote"),
    };
    let who = caller(args, cx);
    let report = watch::run(cx, &who, &ask)?;
    out(args, &report.json(), || report.text());
    Ok(())
}
