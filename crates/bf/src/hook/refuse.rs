//! The refusing entry of the hook table: a call that the lead put off limits is stopped before it runs.
//!
//! It stops only what an entry matches, only for a caller under another, and never the one who set the entry nor a
//! session that may set rules. Whatever goes wrong lets the call through: a table or a log that does not read, a
//! field that is not known, a gate that cannot be looked up, too much time.

use super::around::{approved_gates, call_of, intent_of, paths_of, Place};
use super::MakeCx;
use crate::around::hooktable::{self, Action, End, Entry, Line};
use crate::around::limits;
use crate::around::placed::{self, Placed};
use crate::around::setters::{name, said_by};
use crate::base::args::Args;
use crate::context::caller::who::Who;
use crate::events;
use crate::evidence::shell_quote;
use crate::hook::shape;
use crate::refusal::{from_key, Fail};
use crate::shell::{checked_command, commands, engine_calls};
use crate::state::checks::Under;
use crate::state::duties;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long the lookups may take together. The hook of a tool call has 5 s, and the guard's own check comes first.
const LIMIT: Duration = Duration::from_secs(2);

/// The guard's answer in place of the one given, when a refusing entry stops the call. It is asked after the
/// guard's own check let the call through and before any notice.
pub(super) fn answer(
    place: Option<&Place>,
    root: Option<&str>,
    payload: &Value,
    make_cx: &MakeCx,
) -> Option<Value> {
    let until = Instant::now() + LIMIT;
    let at = |place: &Place| at_place(place, payload, make_cx, until);
    let text = place.and_then(at).or_else(|| {
        // A call made from a folder outside the session's project is still a call of that project.
        let root = root?;
        let here = place.is_some_and(|p| p.dir.starts_with(root));
        let own = (!here).then(|| Place::of(Path::new(root))).flatten()?;
        let new = place.is_none_or(|p| p.project != own.project);
        new.then(|| at(&own)).flatten()
    })?;
    Some(json!({"hookSpecificOutput": {
        "hookEventName": "PreToolUse",
        "permissionDecision": "deny",
        "permissionDecisionReason": text,
    }}))
}

fn at_place(place: &Place, payload: &Value, make_cx: &MakeCx, until: Instant) -> Option<String> {
    let entries = &place.entries;
    // A machine without the key stops nothing.
    if place.reader || !entries.iter().any(Entry::may_stop) {
        return None;
    }
    let who = Who::of_payload(payload);
    let p = crate::cli::hook::open_project(&place.dir, &who.session)?;
    // A run of the old flow is told of no entry.
    if shape::of(&p).is_closed() {
        return None;
    }
    // The lines of a call are those the guard reads, the tools of the policy's list included.
    let listed = json!({"command_tools": p.policy.guard.command_tools});
    let mut run = crate::context::caller::lines_of(payload, &listed);
    run.retain(|line| !line.trim().is_empty());
    let texts: Vec<String> = match run.is_empty() {
        true => vec![String::new()],
        false => run.iter().flat_map(|line| lines_of(line)).collect(),
    };
    let texts = [
        texts,
        run.iter().flat_map(|line| kept_lines(&p, line)).collect(),
    ]
    .concat();
    let lines: Vec<Line> = texts.iter().map(|x| Line::new(x)).collect();
    let intent = intent_of(&p);
    let paths = paths_of(&p, entries, payload);
    let mut call = call_of("pre-tool", payload, &intent);
    call.paths = &paths;
    let asked = RefCell::new(Asked {
        cx: make_cx(&p),
        who,
        placed: None,
    });
    let entry = hooktable::refusing(
        entries,
        &call,
        &lines,
        &mut |e, gate| {
            let mut asked = asked.borrow_mut();
            if !asked.stoppable() {
                return None;
            }
            let approved = approved_gates(&mut asked.cx, &e.intent)?.contains(gate);
            if approved {
                let why = t("around.limits.ended.gate", &[("gate", gate)]);
                ends(&asked.cx, e, &why);
            }
            Some(approved)
        },
        &mut |e| {
            let mut asked = asked.borrow_mut();
            if !asked.stoppable() || e.by == name(&asked.who) || Instant::now() >= until {
                return true;
            }
            // An entry that stops one call is spent by it, and one that cannot be taken out stops none.
            let why = || t("around.limits.ended.once", &[]);
            e.end == End::Once && !ends(&asked.cx, e, &why())
        },
    )?;
    let placed = asked.into_inner().placed.flatten().unwrap_or_default();
    Some(no(entry, placed.on_word.contains(&entry.id)))
}

/// What is known of the caller. The logs are read only once an entry has matched.
struct Asked {
    cx: Cx,
    who: Who,
    /// Where the caller stands, when it was looked up. `None` inside for a log that does not read.
    placed: Option<Option<Placed>>,
}

impl Asked {
    /// Whether the caller is under another and may not set rules itself. A log that does not read stops nobody.
    fn stoppable(&mut self) -> bool {
        let (cx, who) = (&mut self.cx, &self.who);
        let placed = self.placed.get_or_insert_with(|| placed::of(cx, who));
        placed.as_ref().is_some_and(|p| p.under && !p.sets_rules)
    }
}

/// Ends an entry by itself. Whether this call ended it.
fn ends(cx: &Cx, e: &Entry, why: &str) -> bool {
    !crate::context::hook_table::end(cx.project(), &[(e.id.clone(), why.to_string())]).is_empty()
}

/// What the caller reads: what is stopped, why, who set the rule and when, and how to ask for a change.
fn no(e: &Entry, on_word: bool) -> String {
    let Action::Refuse { text } = &e.action else {
        return String::new();
    };
    let fail = from_key(
        "around.limits.no",
        &[
            ("id", &e.id),
            ("what", &limits::what(e)),
            ("why", &limits::sentence(text)),
            ("by", &said_by(&e.by, on_word)),
            ("at", &e.at),
        ],
    );
    match fail {
        Fail::Refused(r) => r.text(),
        Fail::Error(text) => text,
    }
}

/// The command lines an entry is held against: the line itself and each command that a call of the engine in it
/// carries. A line that is one call of the engine is never stopped for itself, only for what it carries.
fn lines_of(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !is_one_engine_call(line) {
        out.push(line.to_string());
    }
    for c in engine_calls(line).iter().filter(|c| !c.cargo) {
        let Some(carried) = checked_command(&c.words) else {
            continue;
        };
        let quoted: Vec<String> = carried.iter().map(|w| shell_quote(w)).collect();
        // What is carried is shorter than what carries it, so this ends.
        for inner in lines_of(&quoted.join(" ")) {
            if !out.contains(&inner) {
                out.push(inner);
            }
        }
    }
    out
}

/// The commands that a line runs by a name: those of its calls of `bf verify run NAME` and `bf duty run NAME`, which stand
/// in the log of the intent. What cannot be read there is left out.
fn kept_lines(p: &Project, line: &str) -> Vec<String> {
    let calls = engine_calls(line);
    let calls = calls.iter().filter(|c| !c.cargo);
    let kept = calls.filter_map(|c| {
        let args = Args::parse(c.words.get(1..)?);
        let at = |i: usize| args.pos.get(i).map_or("", String::as_str);
        if at(1) != "run" || !matches!(at(0), "verify" | "duty") || !args.rest.is_empty() {
            return None;
        }
        let log = events::load_whole(&place_of_call(p, &args)?, events::Place::Intent).ok()?;
        let book = duties::fold(&log.events);
        let (check, command) = match at(0) {
            "duty" => {
                let duty = book.duties.iter().find(|d| d.name == at(2))?;
                (duty.check.as_str(), duty.command.as_str())
            }
            _ => (at(2), ""),
        };
        let argv = match book.checks.under(check) {
            Under::One(c) => c.argv.clone(),
            _ if !command.is_empty() => duties::argv_of(command),
            _ => return None,
        };
        let quoted: Vec<String> = argv.iter().map(|w| shell_quote(w)).collect();
        Some(lines_of(&quoted.join(" ")))
    });
    kept.flatten().collect()
}

/// The project in the intent that a call is about: the one it names, the one its token belongs to, or the one in hand.
fn place_of_call(p: &Project, args: &Args) -> Option<Project> {
    let all = crate::store::layout::intents_of(&p.root);
    let within = |space: &str, intent: &str| p.clone().with_intent(space, intent).ok();
    if let Some(name) = args.flag("intent") {
        let space = args.flag("space");
        let is = |(s, i): &&(String, String)| i == name && space.is_none_or(|x| x == s);
        return all.iter().find(is).and_then(|(s, i)| within(s, i));
    }
    if let Some(token) = args.flag("token") {
        let of_token = |q: &Project| crate::verify::tokens::named_in(q, token).is_some();
        let found = all.iter().filter_map(|(s, i)| within(s, i)).find(of_token);
        if found.is_some() {
            return found;
        }
    }
    p.layout.has_intent().then(|| p.clone())
}

fn is_one_engine_call(line: &str) -> bool {
    let parsed = commands(line);
    let [one] = parsed.as_slice() else {
        return false;
    };
    // A call that another one carries is among the calls too.
    let calls = engine_calls(line);
    one.heredoc.is_none()
        && !one.piped
        && one.bound.is_none()
        && calls
            .iter()
            .all(|c| c.via.is_none() && !c.group && !c.cargo)
        && calls.iter().any(|c| c.words == one.words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_call_of_the_engine_is_no_line_to_stop() {
        for free in [
            "bf next",
            "bf job handback j-1 --file r.md",
            "bf duty prove review --file r.md 2>&1",
            "bf hooks remove H-1 --why 'git push is fine now'",
        ] {
            assert!(lines_of(free).is_empty(), "{free}: {:?}", lines_of(free));
        }
        for whole in [
            "bf next && git push",
            "bf next; git push",
            "bf next | sh",
            "bf next $(git push)",
            "bf next `git push`",
            "bf job show <(git push)",
            "git push",
            "echo bf next",
            "bf next & git push",
            "X=$(git push) bf next",
        ] {
            assert_eq!(lines_of(whole).first().unwrap(), whole);
        }
    }

    #[test]
    fn a_carried_command_is_the_line() {
        assert_eq!(
            lines_of("bf duty run tests -- git push origin"),
            ["'git' 'push' 'origin'"]
        );
        // A call of the engine inside another carries nothing itself.
        assert!(lines_of("bf duty run tests -- bf next").is_empty());
        assert_eq!(
            lines_of("bf duty run a -- bf verify run --token t x -- git push"),
            ["'git' 'push'"]
        );
        let two = lines_of("cd copy && bf duty run tests -- git push");
        assert_eq!(two.len(), 2, "{two:?}");
        assert!(two
            .iter()
            .any(|l| hooktable::Line::new(l).fits("git push*")));
        // Words after `--` of a command that runs none are words.
        assert!(lines_of("bf decision add x -- git push").is_empty());
    }
}
