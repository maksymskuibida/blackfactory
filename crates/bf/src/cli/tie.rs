//! The ties of `bf intent use` on words that do not name the intent, and on a press on the page of a gate. A press ties the
//! main session alone, and words without the name tie a session under another too, once the human typed there. Which session
//! it is, the guard says: it saw the call.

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

/// Who runs the command, as far as it says which words tie.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Runs {
    /// The main session: the guard named its caller, it is no agent and under no other session, and this machine has the key.
    Main,
    /// A session under another in which the human typed. Their words tie it without the name too.
    TypedIn,
    /// Any other caller, and every doubt. Only words that name the intent tie.
    Other,
}

fn who_runs(args: &Args, cx: &mut Cx) -> Runs {
    let p = cx.project().clone();
    let who = match caller::told(&p, args) {
        Told::By(c) if !crate::reader::is_reader(&p) => who::of_caller(&c),
        _ => return Runs::Other,
    };
    if !who::under_another(cx, &who) {
        return Runs::Main;
    }
    match who::human_typed_in(cx, &who) {
        true => Runs::TypedIn,
        false => Runs::Other,
    }
}

/// Tie the session to the intent, or move it there, on the quoted words.
pub(super) fn tie(args: &Args, cx: &mut Cx, ctx: &Ctx, at: (&str, &str), quote: &str) -> R<Tied> {
    let runs = who_runs(args, cx);
    let is_main = runs == Runs::Main;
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
            let how = by_meaning::speaks(cx, at, &said).filter(|_| runs != Runs::Other);
            by_name(cx, ctx, at, said, how)
        }
        Err(no) if runs != Runs::Other => without_the_name(cx, ctx, at, quote, no),
        Err(no) => Err(no),
    }
}

/// The tie or move on words that name the intent. A message that the human typed goes on in the log of the intent when it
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
