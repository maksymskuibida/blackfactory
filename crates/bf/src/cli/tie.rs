//! The ties of `bf intent use` on words that do not name the intent, and on a press on the page of a gate. Both are for the
//! main session alone. Which session that is, the guard says: it saw the call.

use super::Args;
use crate::context::caller::{self, who, Told};
use crate::flowcmd::word::press::is_of_an_open_page;
use crate::intents::by_meaning::{self, Speaks, Tie};
use crate::intents::{self, Said};
use crate::refusal::{Fail, R};
use crate::session::Ctx;
use crate::statecache::Cx;

/// What a session was tied on.
pub(super) struct Tied {
    pub(super) said: Said,
    /// The words do not name the intent.
    pub(super) by_meaning: bool,
}

/// Whether the main session runs the command: the guard named its caller, it is no agent and under no other session, and this
/// machine has the key. In doubt it is not, and then only words that name the intent tie.
fn is_main_session(args: &Args, cx: &mut Cx) -> bool {
    let p = cx.project().clone();
    match caller::told(&p, args) {
        Told::By(c) if !crate::reader::is_reader(&p) => {
            !who::under_another(cx, &who::of_caller(&c))
        }
        _ => false,
    }
}

/// Tie the session to the intent, or move it there, on the quoted words.
pub(super) fn tie(args: &Args, cx: &mut Cx, ctx: &Ctx, at: (&str, &str), quote: &str) -> R<Tied> {
    let is_main = is_main_session(args, cx);
    if let Some(said) = is_main
        .then(|| by_meaning::press(cx, ctx, at, quote, &is_of_an_open_page))
        .transpose()?
        .flatten()
    {
        return by_name(cx, ctx, at, said, Some(Speaks::OfItsPage));
    }
    let target = crate::decisions::Named::id(at.1);
    match intents::judge_move_cx(cx, ctx, &target, at.0, quote) {
        Ok(said) => {
            let how = by_meaning::speaks(cx, at, &said).filter(|_| is_main);
            by_name(cx, ctx, at, said, how)
        }
        Err(no) if is_main => without_the_name(cx, ctx, at, quote, no),
        Err(no) => Err(no),
    }
}

/// The tie or move on words that name the intent. A message of the main session's human goes on in the log of the intent when it
/// names what it is about, so that a yes in it counts there.
fn by_name(cx: &mut Cx, ctx: &Ctx, at: (&str, &str), said: Said, how: Option<Speaks>) -> R<Tied> {
    let line = match how {
        Some(how) => by_meaning::carried(cx, at, said.seq, how)?,
        None => None,
    };
    intents::move_session_cx(cx, ctx, at.0, Some(at.1), &said)?;
    if let Some(line) = line {
        by_meaning::carry(cx, at, line)?;
    }
    Ok(Tied {
        said,
        by_meaning: false,
    })
}

fn without_the_name(cx: &mut Cx, ctx: &Ctx, at: (&str, &str), quote: &str, no: Fail) -> R<Tied> {
    let as_of = crate::remote::compare::as_of(cx.project());
    let found: Option<Tie> = by_meaning::judge(cx, ctx, at, quote, &as_of)?;
    let (Some(tie), Some(id)) = (found, ctx.session_id.as_deref()) else {
        return Err(no);
    };
    let line = match by_meaning::speaks(cx, at, &tie.said) {
        Some(how) => by_meaning::carried(cx, at, tie.said.seq, how)?,
        None => None,
    };
    by_meaning::tie(cx, id, at, &tie, &as_of, line.is_some())?;
    if let Some(line) = line {
        by_meaning::carry(cx, at, line)?;
    }
    Ok(Tied {
        said: tie.said,
        by_meaning: true,
    })
}
