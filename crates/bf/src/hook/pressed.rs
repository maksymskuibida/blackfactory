//! What the human pressed on a page, taken from the thread that the session reads. In a cloud session an idle session is told of
//! a press by a notice without its words, and they stand only there.
//!
//! What a press is says `words::thread`. Here stands which page it has to come from, and that each comment is taken once.

use super::MakeCx;
use crate::absent::Say;
use crate::context::caller::origin::{Recorded, Start, Transcripts};
use crate::flowcmd::word::press::{gate_named, is_of_an_open_page, taken_text};
use crate::log::kinds::flow::{GATE_OPENED, PAGE_PUBLISHED};
use crate::log::load::whole_text;
use crate::state::delivered::Delivered;
use crate::state::said_when::second_of;
use crate::statecache::Cx;
use crate::store::head::Place;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::words::done::{is_approval, is_press, SENT_WITH_DONE};
use crate::words::host::payload_session;
use crate::words::thread::{self, artifact_in, Not, Press, FROM_THREAD};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The part of the hook's limit (5 s) that waiting for a lock and the write to the log may use.
const LIMIT_MS: u64 = 2_000;

/// The pages whose presses count now, by the id of the artifact: the gates that wait for a word and were linked there since they
/// were opened last, and nothing for a page of questions. The second part names those that have nothing but an approved design with
/// the button that lets the build wait: there the human can still say with either yes when it is built, and nothing else.
#[derive(Default)]
struct Pages(BTreeMap<String, BTreeSet<String>>, BTreeSet<String>);

impl Pages {
    fn of(cx: &mut Cx) -> Option<Pages> {
        let st = cx.state().ok()?;
        let positions = &st.flow_positions;
        let open: BTreeSet<String> = positions.unapproved.keys().cloned().collect();
        let opened = positions.linked_after_open.keys();
        let approved: Vec<String> = opened.filter(|g| !open.contains(*g)).cloned().collect();
        let mut out = Pages::default();
        let questions = st
            .pages
            .iter()
            .filter(|(name, _)| !name.starts_with("gate-"));
        for id in questions.filter_map(|(_, (url, _))| artifact_in(url)) {
            out.0.entry(id).or_default();
        }
        let lines = cx.log_lines().ok()?;
        for gate in open.iter().chain(&approved) {
            let is_opening = |l: &Value| l["kind"] == GATE_OPENED && l["gate"] == gate.as_str();
            let Some(at) = lines.iter().rposition(is_opening) else {
                continue;
            };
            let is_open = open.contains(gate);
            if !is_open && !lines[at]["press"]["approve_later"].is_string() {
                continue;
            }
            let name = crate::state::flow::page_name(gate);
            let links = lines[at..].iter();
            let links = links.filter(|l| l["kind"] == PAGE_PUBLISHED && l["name"] == name.as_str());
            for id in links.filter_map(|l| artifact_in(l["url"].as_str()?)) {
                if is_open {
                    out.1.remove(&id);
                } else if !out.0.contains_key(&id) {
                    out.1.insert(id.clone());
                }
                out.0.entry(id).or_default().insert(gate.clone());
            }
        }
        Some(out)
    }
}

/// The text for the notice that something waits for the session: it can be a press, and the notice does not say so. None while
/// no page of the intent can send one.
pub(super) fn at_a_notice(p: &Project, prompt: &str, make_cx: &MakeCx) -> Option<String> {
    if !thread::is_queue_notice(prompt) || crate::reader::is_reader(p) {
        return None;
    }
    let mut cx = make_cx(p);
    let can_send = |cx: &mut Cx| Pages::of(cx).is_some_and(|pages| !pages.0.is_empty());
    let is_asked = match p.layout.has_intent() {
        true => can_send(&mut cx),
        // A session that another one started works on no intent, and the press can be about any.
        false => open_intents(&mut cx).iter_mut().any(can_send),
    };
    is_asked.then(|| t("hook.pressed.notice", &[]))
}

/// The intents that are not archived, but for the runs of the old flow.
fn open_intents(cx: &mut Cx) -> Vec<Cx> {
    let Ok(all) = cx.registry() else {
        return Vec::new();
    };
    let shut = |space: &String| all.spaces.get(space).is_some_and(|s| s.archived);
    let open = all.intents.iter();
    let open = open.filter(|((space, _), info)| !info.archived && !shut(space));
    let names: Vec<(String, String)> = open.map(|(at, _)| at.clone()).collect();
    let open = names
        .iter()
        .filter_map(|(space, name)| cx.of_intent(space, name).ok());
    open.filter(|other| !super::shape::of(other.project()).is_closed())
        .collect()
}

/// The open intents that have the page as their own now: a press has to name a gate whose page it is.
fn homes(cx: &mut Cx, payload: &Value, found: &thread::Found) -> Vec<Cx> {
    let Some(artifact) = thread::artifact_read(payload) else {
        return Vec::new();
    };
    let is_home = |other: &mut Cx| {
        let (Some(pages), Ok(lines)) = (Pages::of(other), other.log_lines()) else {
            return false;
        };
        let Some(gates) = pages.0.get(&artifact) else {
            return false;
        };
        let is_of_here = |press: &Press| match press.sent() {
            Some(sent) if sent.is_press => {
                gate_named(&sent.answers, &lines).is_some_and(|gate| gates.contains(&gate))
            }
            sent => sent.is_some(),
        };
        found.presses.iter().chain(&found.cut).any(is_of_here)
    };
    let mut open = open_intents(cx);
    open.retain_mut(is_home);
    open
}

/// The words of a yes that count in a session that works on no intent. Without an intent the names are for the session to put in.
fn whole_yes(home: Option<&mut Cx>, payload: &Value) -> String {
    let names = home.and_then(|cx| {
        let pages = Pages::of(cx)?;
        let gate = pages.0.get(&thread::artifact_read(payload)?)?.first()?;
        Some((cx.project().intent().to_string(), gate.clone()))
    });
    let (intent, gate) = names.unwrap_or(("INTENT".into(), "GATE".into()));
    t(
        "hook.pressed.yes.whole",
        &[("intent", &intent), ("gate", &gate)],
    )
}

/// Records the presses in what the session read, and says what was taken and what was not.
pub(super) fn taken(dir: &Path, session: &str, payload: &Value, make_cx: &MakeCx) -> Option<Say> {
    if !thread::is_reading(payload) {
        return None;
    }
    let p = crate::cli::hook::open_project(dir, session)
        .or_else(|| crate::cli::hook::open_project(&super::harness_project()?, session))?;
    if crate::reader::is_reader(&p) || super::shape::of(&p).is_closed() {
        return None;
    }
    let found = thread::read(payload);
    let mut not: BTreeSet<String> = found.not.iter().map(why).collect();
    let mut said = Vec::new();
    let mut yes = t("hook.pressed.yes.short", &[]);
    if !found.presses.is_empty() || !found.cut.is_empty() {
        let _cap = crate::lock::cap_wait(LIMIT_MS);
        let mut cx = make_cx(&p);
        // A session that another one started is tied to nothing, and no words of a human can tie it. The press names its gate,
        // and the page the intent, so it goes into the log of that one.
        if !p.layout.has_intent() {
            let mut at = homes(&mut cx, payload, &found);
            if let (Some(home), true) = (at.pop(), at.is_empty()) {
                cx = home;
            }
            yes = whole_yes(cx.project().layout.has_intent().then_some(&mut cx), payload);
        }
        match take(&mut cx, payload, &found, &yes) {
            Ok((texts, left)) => {
                said = texts;
                if !p.layout.has_intent() && cx.project().layout.has_intent() && !said.is_empty() {
                    said.push(named_on_the_command(cx.project()));
                }
                not.extend(left);
            }
            Err(key) => {
                not.insert(t(key, &[]));
            }
        }
    }
    if !not.is_empty() {
        let list: Vec<String> = not.into_iter().collect();
        let of = [("why", list.join("; ")), ("yes", yes)];
        let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
        said.push(t("hook.pressed.not_taken", &of));
    }
    Some(Say {
        human: Vec::new(),
        conductor: said,
    })
}

/// What a session that works on no intent adds to a command.
fn named_on_the_command(p: &Project) -> String {
    let of = [("name", p.intent()), ("space", p.space())];
    match p.space() == layout::DEFAULT_SPACE {
        true => t("hook.pressed.add_intent", &of),
        false => t("hook.pressed.add_intent_in_space", &of),
    }
}

fn why(not: &Not) -> String {
    match not {
        Not::Server => t("hook.pressed.not.server", &[]),
        Not::Reader => t("hook.pressed.not.reader", &[]),
        Not::Form => t("hook.pressed.not.form", &[]),
        Not::Field(name) => t("hook.pressed.not.field", &[("field", name)]),
        Not::BySession => t("hook.pressed.not.by_session", &[]),
        Not::ByHand => t("hook.pressed.not.by_hand", &[]),
    }
}

/// What is said of the presses that were taken, and why others were not. An error is the key of why none was.
fn take(
    cx: &mut Cx,
    payload: &Value,
    found: &thread::Found,
    yes: &str,
) -> Result<(Vec<String>, Vec<String>), &'static str> {
    let p = cx.project().clone();
    let mut held = Held::of(cx).ok_or("hook.pressed.not.log")?;
    let is_new = |x: &&Press| !held.has(&x.comment);
    let cut: Vec<&Press> = found.cut.iter().filter(is_new).collect();
    let new: Vec<&Press> = found.presses.iter().filter(is_new).collect();
    if cut.is_empty() && new.is_empty() {
        let said = taken_elsewhere(cx, payload_session(payload), &found.presses, yes);
        return Ok((said, Vec::new()));
    }
    if !p.layout.has_intent() {
        return Ok((
            vec![t("hook.pressed.no_intent", &[("yes", yes)])],
            Vec::new(),
        ));
    }
    if crate::gates::takes_no_press(&p, payload) {
        return Err("hook.pressed.not.typed_only");
    }
    let artifact = thread::artifact_read(payload).ok_or("hook.pressed.not.page")?;
    let pages = Pages::of(cx).ok_or("hook.pressed.not.log")?;
    let lines = cx.log_lines().map_err(|_| "hook.pressed.not.log")?;
    let Some(gates) = pages.0.get(&artifact) else {
        // A short yes here would answer the gate of this intent, and not the one that the human pressed for.
        if let Some(other) = homes(cx, payload, found).first() {
            let of = [("name", other.project().intent())];
            return Ok((vec![t("hook.pressed.other_intent", &of)], Vec::new()));
        }
        // A page that was forgotten can still be recorded. Nothing was written, so the press is taken when it is read again. The
        // rounds of a gate have one address, so a link from before the gate was opened again is a forgotten one too.
        let open = &cx.state().map_err(|_| "hook.pressed.not.log")?;
        let open = &open.flow_positions.unapproved;
        let waits = |l: &Value| {
            let gate = l["name"]
                .as_str()
                .and_then(|name| name.strip_prefix("gate-"));
            gate.is_some_and(|gate| open.contains_key(gate))
        };
        let is_here = |l: &&Value| {
            l["kind"] == PAGE_PUBLISHED
                && l["url"].as_str().and_then(artifact_in).as_ref() == Some(&artifact)
        };
        let mut links = lines.iter().filter(is_here).peekable();
        let is_done = links.peek().is_some() && !links.any(waits);
        return match is_done {
            true => Err("hook.pressed.not.page"),
            false => Ok((
                vec![t("hook.pressed.not_recorded", &[("yes", yes)])],
                Vec::new(),
            )),
        };
    };
    // The platform's answer says who pressed. That the answer is the platform's is known of a session that the app started, or
    // in which a person typed. One that a script started can bring a server of its own, so it takes none and uses none up.
    let session = payload_session(payload);
    if !held.has_typed_words(&p, session) {
        let key = match Transcripts::of(&p).started_by(session) {
            Some(Start::App) => None,
            Some(Start::Script) => Some("hook.pressed.by_script"),
            None => Some("hook.pressed.no_typed"),
        };
        // The human types in a session of their own then, which works on no intent yet.
        let yes = match key {
            Some("hook.pressed.by_script") => &whole_yes(Some(cx), payload),
            _ => yes,
        };
        if let Some(key) = key {
            return Ok((vec![t(key, &[("yes", yes)])], Vec::new()));
        }
    }
    let mut not = Vec::new();
    if let Some(newest) = cut.iter().max_by_key(|x| x.at) {
        not.push(t("hook.pressed.not.cut", &[("thread", &newest.thread)]));
    }
    let mut taken = Vec::new();
    for press in new {
        let Some(sent) = press.sent() else { continue };
        // A yes has to come from the page of the gate that it names. A no counts from any page here.
        let is_yes = sent.is_press && is_approval(&sent.answers);
        if is_yes && !gate_named(&sent.answers, &lines).is_some_and(|g| gates.contains(&g)) {
            not.push(t("hook.pressed.not.other_gate", &[]));
            continue;
        }
        let is_second = is_yes && is_of_an_open_page(&sent.answers, &lines);
        if pages.1.contains(&artifact) && !is_second {
            not.push(t("hook.pressed.not.page", &[]));
            continue;
        }
        if held.is_again(press, &sent.answers, &artifact) {
            continue;
        }
        crate::gates::press_spooled(cx, payload, press, &artifact)
            .map_err(|_| "hook.pressed.not.written")?;
        taken.push((press.comment.clone(), sent.answers));
    }
    if taken.is_empty() {
        return Ok((Vec::new(), not));
    }
    let budget = crate::turn_spool::Budget::of_ms(LIMIT_MS);
    let (say, _) = crate::upkeep::catch_up::catch_up(cx, budget);
    let mut texts = say.conductor;
    let lines = cx.log_lines().unwrap_or(lines);
    let new_ids: Vec<String> = taken.iter().map(|(id, _)| id.clone()).collect();
    for (comment, answers) in taken {
        texts.push(match is_press(&answers) {
            true => said_of_press(&answers, &comment, &lines),
            false => t("hook.pressed.answers", &[("comment", &comment)]),
        });
    }
    texts.extend(own_words_before_a_yes(&lines, &new_ids));
    Ok((texts, not))
}

/// What is said of a yes that another session took and nobody recorded, while its page is still open: only that session can
/// quote it, and this one would wait for a press that never comes.
fn taken_elsewhere(cx: &mut Cx, session: &str, presses: &[Press], yes: &str) -> Vec<String> {
    let Ok(lines) = cx.log_lines() else {
        return Vec::new();
    };
    let Ok(st) = cx.state() else {
        return Vec::new();
    };
    let is_read = |comment: &str| presses.iter().any(|press| press.comment == comment);
    let waits = st.turns.iter().filter(|turn| {
        is_read(&turn.comment) && turn.session != session && !turn.used && is_approval(&turn.text)
    });
    let open = waits.filter(|turn| is_of_an_open_page(&turn.text, &lines));
    let gates = open.filter_map(|turn| gate_named(&turn.text, &lines));
    let gates = gates.filter(|gate| st.flow_positions.unapproved.contains_key(gate));
    let gates: BTreeSet<String> = gates.collect();
    let said = |gate: &String| {
        t(
            "hook.pressed.other_session",
            &[("name", gate), ("yes", yes)],
        )
    };
    gates.iter().map(said).collect()
}

/// What is said when the human sent answers in their own words and then a yes to a gate, seconds later: they can change the
/// design, and the page that the yes is about does not hold them. It is said when the later one of the two is read.
fn own_words_before_a_yes(lines: &[Value], new: &[String]) -> Vec<String> {
    let text = |l: &Value, k: &str| l[k].as_str().unwrap_or("").to_string();
    let is_new = |l: &Value| new.contains(&text(&l[FROM_THREAD], "comment"));
    let messages = || lines.iter().filter(|l| l["kind"] == "human.turn");
    let mut out = Vec::new();
    for yes in messages().filter(|l| is_approval(&text(l, "text"))) {
        let Some(gate) = gate_named(&text(yes, "text"), lines) else {
            continue;
        };
        let is_opening = |l: &&Value| l["kind"] == GATE_OPENED && l["gate"] == gate.as_str();
        let since = lines.iter().rfind(is_opening).and_then(second_of);
        let until = second_of(yes);
        let is_beside = |l: &&Value| {
            let is_own = !text(l, SENT_WITH_DONE).is_empty() && text(l, "text").contains("typed: ");
            let at = second_of(l);
            is_own && at >= since && at <= until && (is_new(l) || is_new(yes))
        };
        let turns: Vec<String> = messages()
            .filter(is_beside)
            .map(|l| l["seq"].to_string())
            .collect();
        if !turns.is_empty() && until >= since {
            let of = [("name", gate.as_str()), ("turns", &turns.join(", "))];
            out.push(t("hook.pressed.own_words", &of));
        }
    }
    out
}

/// The line of the log stands where the press was read, and says which pages the human did not know.
fn said_of_press(answers: &str, comment: &str, lines: &[Value]) -> String {
    let is_it = |l: &&Value| l[FROM_THREAD]["comment"] == comment;
    let turn = lines.iter().find(is_it).and_then(|l| l["seq"].as_u64());
    taken_text(answers, lines, turn.unwrap_or(u64::MAX))
}

/// What was taken before, in whichever log of the workspace, and what waits to be written to one.
struct Held {
    texts: Vec<Vec<u8>>,
    waiting: Vec<Value>,
    own: Delivered,
}

impl Held {
    /// None when a log cannot be read: then nothing says that a press was not taken before.
    fn of(cx: &mut Cx) -> Option<Held> {
        let p = cx.project().clone();
        let mut texts = Vec::new();
        for (space, intent) in layout::intents_of(&p.root) {
            let q = p.clone().with_intent(&space, &intent).ok()?;
            if Place::Intent.log_path(&q).is_file() {
                texts.push(whole_text(&q, Place::Intent).ok()?.0);
            }
        }
        let mut of_workspace = p.clone();
        of_workspace.layout.intent = None;
        if Place::Workspace.log_path(&of_workspace).is_file() {
            texts.push(whole_text(&of_workspace, Place::Workspace).ok()?.0);
        }
        let waiting = crate::turn_spool::waiting_messages(&p);
        let mut own = Delivered::default();
        let log = match p.layout.has_intent() {
            true => cx.log().ok()?.events,
            false => Vec::new(),
        };
        let said = log.iter().chain(&waiting);
        for line in said.filter(|l| l["kind"] == "human.turn") {
            own.is_again(line);
        }
        Some(Held {
            texts,
            waiting,
            own,
        })
    }

    /// Whether a log holds words that the person typed in this session, as its transcript marks them.
    fn has_typed_words(&self, p: &Project, session: &str) -> bool {
        let mut lines = self.waiting.clone();
        for text in &self.texts {
            let own = text.split(|b| *b == b'\n');
            let own = own.filter(|l| memchr::memmem::find(l, session.as_bytes()).is_some());
            lines.extend(own.filter_map(|l| serde_json::from_slice::<Value>(l).ok()));
        }
        let is_typed_form = |l: &&Value| {
            l["kind"] == "human.turn"
                && l["session"] == session
                && !l["picked"].is_array()
                && l[FROM_THREAD].is_null()
                && l[SENT_WITH_DONE].is_null()
        };
        let said = || lines.iter().filter(is_typed_form).map(Recorded::of_line);
        let transcripts = Transcripts::of(p).expecting(said());
        // The newest first: one is enough.
        let typed: Vec<Recorded> = said().collect();
        let mut typed = typed.into_iter().rev();
        typed.any(|one| transcripts.why_untyped(one).is_none())
    }

    fn has(&self, comment: &str) -> bool {
        let of = |l: &Value| l[FROM_THREAD]["comment"] == comment;
        // As a line has it. In the words of a message the quotes would have a backslash.
        let as_written = format!("\"comment\":\"{comment}\"");
        let is_in = |text: &Vec<u8>| memchr::memmem::find(text, as_written.as_bytes()).is_some();
        self.waiting.iter().any(of) || self.texts.iter().any(is_in)
    }

    /// Whether the app handed the same press to a session as a message before.
    fn is_again(&mut self, press: &Press, answers: &str, artifact: &str) -> bool {
        let of = press.for_log(artifact, u64::MAX);
        self.own
            .is_again(&json!({"text": answers, FROM_THREAD: of}))
    }
}
