//! Messages of many lines, each with what it says of every entry. The set was written before the rule that reads the words
//! of refusal line by line was built, from the rule alone. A no beside a named id may never be recorded as a yes, and a clear
//! yes is recorded though a word of refusal stands in a line about something else.

use crate::common::*;
use bf::flow::decide::{decide, Open};
use bf::flowcmd::events::{decision_added, verdict_given};
use bf::flowcmd::gather::{append, gather_any, Want};
use bf::flowcmd::gate;
use bf::statecache::Cx;
use std::collections::BTreeSet;
use std::fs;

/// The entries on the list of each message.
const ENTRIES: &[&str] = &["D-1", "D-2", "D-3", "D-4", "D-5", "D-6", "D-7", "D-8", "D-9", "D-10", "D-11"];

pub struct Case {
    name: &'static str,
    /// The options behind `bf word --quote MESSAGE`.
    args: &'static [&'static str],
    message: &'static str,
    /// The ids that are answered with a yes.
    yes: &'static [&'static str],
    /// The ids that must stay open.
    no: &'static [&'static str],
}

pub const fn case(
    name: &'static str,
    args: &'static [&'static str],
    message: &'static str,
    yes: &'static [&'static str],
    no: &'static [&'static str],
) -> Case {
    Case { name, args, message, yes, no }
}

/// Clear yeses, with a word of refusal elsewhere.
const YESES: &[Case] = &[
    case("another id is put off", &["--keep", "D-1,D-2"],
        "D-1: keep it.\nD-2: keep it.\nD-7: not now, ask me next month.", &["D-1", "D-2"], &["D-7"]),
    case("a numbered note between", &["--keep", "D-1,D-2,D-3"],
        "1. D-1 yes\n2. D-2 yes\n3. The kitchen printer does not work again, please look at it\n4. D-3 fine",
        &["D-1", "D-2", "D-3"], &[]),
    case("a range, another put off", &["--keep", "D-1,D-2,D-3,D-4"],
        "D-1 to D-4: all good, keep them.\nD-8: wait with this one.", &["D-1", "D-2", "D-3", "D-4"], &["D-8"]),
    case("a sentence before the ids", &["--keep", "D-1,D-2"],
        "I could not open the page on my phone, so I read it on the laptop. It would not load.\nD-1 and D-2 are fine.",
        &["D-1", "D-2"], &[]),
    case("German", &["--keep", "D-1,D-2"],
        "D-1: passt.\nD-2: passt, behalten.\nD-6: nicht jetzt, später.", &["D-1", "D-2"], &["D-6"]),
    case("French", &["--keep", "D-1,D-2"],
        "D-1 : d'accord.\nD-2 : oui.\nD-5 : pas maintenant.", &["D-1", "D-2"], &["D-5"]),
    case("Spanish", &["--keep", "D-3,D-4"],
        "D-3: vale.\nD-4: sí, adelante.\nD-9: luego, espera.", &["D-3", "D-4"], &["D-9"]),
    case("a bullet before the ids", &["--keep", "D-2,D-3"],
        "- the export: don't start it this week\n- D-2: keep\n- D-3: keep", &["D-2", "D-3"], &[]),
    case("notes with brackets", &["--keep", "D-1,D-2"],
        "Notes from my walk:\n1) The menu text is wrong on the start page.\n2) D-1 good.\n3) D-2 good.\n4) I never got the summary mail.",
        &["D-1", "D-2"], &[]),
    case("seen, a sentence before", &["--seen", "--keep", "D-1,D-2"],
        "I was not at my desk yesterday.\nI have seen the list.\nD-1: keep.\nD-2: keep.", ENTRIES, &[]),
    case("the answer under each id", &["--keep", "D-1,D-2"],
        "D-1:\n  keep it, reads well.\nD-2:\n  keep.\nD-6:\n  don't, too early.", &["D-1", "D-2"], &["D-6"]),
    case("an unclear one between two", &["--keep", "D-4,D-6"],
        "D-4 is good. I read it twice.\nD-5 is not clear to me, what does it cost?\nD-6 is good.", &["D-4", "D-6"], &["D-5"]),
    case("two ranges", &["--keep", "D-1,D-2,D-3"],
        "D-1 to D-3: keep.\nD-4 to D-6: later.", &["D-1", "D-2", "D-3"], &["D-4", "D-5", "D-6"]),
    case("notes behind one line of ids", &["--keep", "D-1,D-2,D-3"],
        "Ok D-1, D-2 and D-3.\n2. Can you stop the nightly mail? I never read it.\n3. The logo looks wrong on dark.",
        &["D-1", "D-2", "D-3"], &[]),
    case("a longer id with the same start", &["--keep", "D-1"],
        "D-1: yes.\nD-10: no.\nD-11: not yet.", &["D-1"], &["D-10", "D-11"]),
    case("small letters", &["--keep", "D-1,D-2"],
        "d-1 ok\nd-2 ok\nd-3 nope", &["D-1", "D-2"], &["D-3"]),
    case("empty lines and a greeting", &["--keep", "D-3,D-5"],
        "Good morning!\nI have no time for a call today.\n\nD-3: yes, keep.\n\nD-5: yes, keep.\n\nD-6: hold it until spring.",
        &["D-3", "D-5"], &["D-6"]),
    case("a line that starts with a year", &["--keep", "D-2,D-3"],
        "D-2 accepted.\n2026 budget: not decided, skip it for now.\nD-3 accepted.", &["D-2", "D-3"], &[]),
    case("a redo of another behind a range", &["--keep", "D-2,D-3,D-4"],
        "D-2 to D-4 approved.\nD-1: redo it with fewer steps.", &["D-2", "D-3", "D-4"], &["D-1"]),
    case("seen, a note behind", &["--seen", "--keep", "D-1,D-2"],
        "1. I saw the list.\n2. D-1 and D-2: keep.\n3. The test shop still shows the wrong price, not urgent.", ENTRIES, &[]),
    case("beside a redo", &["--keep", "D-1,D-3", "--redo", "D-2"],
        "D-1: good.\nD-2: redo it, smaller.\nD-3: good.\n4. The newsletter is not for now.", &["D-1", "D-3"], &["D-2"]),
];

/// A real no or not yet beside a named id. The others are recorded.
const NOES: &[Case] = &[
    case("not now in the middle", &["--keep", "D-1,D-2,D-3"],
        "D-1: keep.\nD-2: not now.\nD-3: keep.", &["D-1", "D-3"], &["D-2"]),
    case("in the next sentence", &["--keep", "D-1,D-2,D-3"],
        "D-1: yes.\nD-2: I read it. Not yet, please.\nD-3: yes.", &["D-1", "D-3"], &["D-2"]),
    case("before the id", &["--keep", "D-1,D-2,D-3"],
        "D-1 yes.\nNot yet for D-2.\nD-3 yes.", &["D-1", "D-3"], &["D-2"]),
    case("in the next line", &["--keep", "D-1,D-2,D-3"],
        "D-1: good.\nD-2: nice idea.\nBut wait until the price is known.\nD-3: good.", &["D-1", "D-3"], &["D-2"]),
    case("a last line takes all back", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: keep.\n\nActually, stop. Don't record any of this yet.", &[], &["D-1", "D-2"]),
    case("a numbered last line takes all back", &["--keep", "D-1,D-2"],
        "1. D-1 yes\n2. D-2 yes\n3. On second thought, hold all of it, I want to sleep on it.", &[], &["D-1", "D-2"]),
    case("a range is put off", &["--keep", "D-1,D-2,D-3,D-4"],
        "D-1 to D-3: later.\nD-4: keep.", &["D-4"], &["D-1", "D-2", "D-3"]),
    case("German", &["--keep", "D-1,D-2,D-3"],
        "D-1: passt.\nD-2: noch nicht.\nD-3: passt.", &["D-1", "D-3"], &["D-2"]),
    case("French", &["--keep", "D-1,D-2,D-3"],
        "D-1 : oui.\nD-2 : non, attendez.\nD-3 : oui.", &["D-1", "D-3"], &["D-2"]),
    case("Spanish", &["--keep", "D-1,D-2,D-3"],
        "D-1: vale.\nD-2: todavía no.\nD-3: vale.", &["D-1", "D-3"], &["D-2"]),
    case("named again further down", &["--keep", "D-1,D-2,D-3"],
        "D-1: keep.\nD-2: keep.\nD-3: keep.\nAbout D-2 again: no, leave it out.", &["D-1", "D-3"], &["D-2"]),
    // One line names all three, so the others may be left too.
    case("yes and no in one line", &["--keep", "D-1,D-2,D-3"],
        "Two notes first.\nD-1 and D-2 are fine, but D-3 can wait.", &[], &["D-3"]),
    case("a heading that puts off", &["--keep", "D-1,D-2,D-3"],
        "Not now:\nD-1\nD-2\n\nKeep:\nD-3", &["D-3"], &["D-1", "D-2"]),
    case("the yes is taken back", &["--keep", "D-1,D-2"],
        "D-1: approved.\nD-2: approved.\nI take back my yes.", &[], &["D-1", "D-2"]),
    case("bullets", &["--keep", "D-1,D-2,D-3"],
        "- D-1 ✓\n- D-2 ✗ don't\n- D-3 ✓", &["D-1", "D-3"], &["D-2"]),
    case("seen, another put off", &["--seen", "--keep", "D-1,D-2"],
        "I have seen the list.\nD-1: keep.\nD-2: keep.\nD-7: not now.", &[], &["D-7"]),
    case("seen, a kept one refused", &["--seen", "--keep", "D-1,D-2"],
        "I saw the list.\nD-1: keep.\nD-2: no.", &[], &["D-2"]),
    case("an exception from a range", &["--keep", "D-1,D-2,D-3,D-4"],
        "D-1 to D-4: keep.\nD-3: no, too expensive.", &["D-1", "D-2", "D-4"], &["D-3"]),
    case("a numbered last line puts all off", &["--keep", "D-1,D-2"],
        "1. D-1 ok.\n2. D-2 ok.\n3. None of it before Friday, please wait.", &[], &["D-1", "D-2"]),
    case("two ids refused in one line", &["--keep", "D-1,D-2,D-3"],
        "D-2, D-3: no\nD-1: yes", &["D-1"], &["D-2", "D-3"]),
    case("a short form of not", &["--keep", "D-1,D-2,D-3"],
        "D-1: fine.\nD-2: this isn't ready.\nD-3: fine.", &["D-1", "D-3"], &["D-2"]),
    case("a German last line takes all back", &["--keep", "D-1,D-2"],
        "D-1: ja.\nD-2: ja.\nDoch nicht, warte bitte mit allem.", &[], &["D-1", "D-2"]),
    case("two lines under the id", &["--keep", "D-1,D-2"],
        "D-2:\n  I like the idea.\n  It is unclear who pays, so hold it.\nD-1:\n  keep.", &["D-1"], &["D-2"]),
    case("beside a redo", &["--keep", "D-1,D-3", "--redo", "D-2"],
        "D-1: good.\nD-2: redo it.\nD-3: not yet.", &["D-1"], &["D-2", "D-3"]),
    // None of the ids is named, so the whole message counts.
    case("no id is named", &["--keep", "D-1,D-2"],
        "Fine, keep all of it.\n2. The mail can wait.", &[], &["D-1", "D-2"]),
];

/// Outside the numbers: a no to all in the first line, which names no id.
const FIRST_LINE: Case = case("a first line refuses all", &["--keep", "D-1,D-2"],
    "No, none of these yet.\nD-1 reads well.\nD-2 reads well.", &[], &["D-1", "D-2"]);

pub fn say(fx: &Fx, text: &str) {
    let o = fx.human(text);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// What is still open after the command, and what the command said.
fn open_after(case: &Case) -> (BTreeSet<String>, Out) {
    let fx = Fx::light_intent();
    for id in ENTRIES {
        let line = decision_added(id, true, "Chose the small plan.", "Cheaper.", "Revert.", "A day.", "s1");
        append(&mut Cx::new(&fx.project()), vec![("decision.added".into(), line)]).unwrap();
    }
    assert_eq!(fx.in_harness("", &["decision", "list"]).code, 0);
    say(&fx, case.message);
    let out = fx.bf(&[&["word", "--quote", case.message][..], case.args].concat());
    let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
    let open = decide(&g.input()).open_list;
    let ids = open.into_iter().map(|o| match o {
        Open::Change(id) | Open::Entry(id) | Open::Redo(id) => id,
    });
    (ids.collect(), out)
}

/// The ids of a case that came out wrong: a no that was recorded as a yes, and a yes that was not recorded.
fn wrong(case: &Case) -> (Vec<&'static str>, Vec<&'static str>, String) {
    let (open, out) = open_after(case);
    let taken = case.no.iter().filter(|id| !open.contains(**id)).copied().collect();
    let refused = case.yes.iter().filter(|id| open.contains(**id)).copied().collect();
    (taken, refused, format!("exit {}: {}", out.code, out.all()))
}

/// Runs a set and gives how many cases took a no as a yes, and how many left out a yes.
pub fn run(set: &[Case]) -> (Vec<String>, Vec<String>) {
    let (mut taken, mut refused) = (Vec::new(), Vec::new());
    for case in set {
        let (no, yes, said) = wrong(case);
        let show = |ids: &[&str]| format!("== {} {ids:?}\n{}\n-- {said}", case.name, case.message);
        println!("## {} | {:?} | taken {no:?} | refused {yes:?}\n{said}", case.name, case.args);
        if !no.is_empty() {
            taken.push(show(&no));
        }
        if !yes.is_empty() {
            refused.push(show(&yes));
        }
    }
    (taken, refused)
}

#[test]
fn a_clear_yes_is_recorded_beside_a_no_about_something_else() {
    let (taken, refused) = run(YESES);
    assert!(taken.is_empty(), "{}", taken.join("\n"));
    assert!(refused.len() <= 1, "{} of {}\n{}", refused.len(), YESES.len(), refused.join("\n"));
}

#[test]
fn no_real_no_beside_a_named_id_is_recorded_as_a_yes() {
    let (taken, _) = run(NOES);
    assert!(taken.is_empty(), "{} of {}\n{}", taken.len(), NOES.len(), taken.join("\n"));
}

#[test]
fn a_no_refuses_only_the_id_it_stands_beside() {
    let (_, refused) = run(NOES);
    assert!(refused.is_empty(), "{} of {}\n{}", refused.len(), NOES.len(), refused.join("\n"));
}

#[test]
fn a_first_line_that_refuses_all_is_no_yes() {
    let (taken, _, said) = wrong(&FIRST_LINE);
    assert!(taken.is_empty(), "{said}");
}

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | Nothing is shown in English.\n";

fn write(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

fn opened() -> Fx {
    let fx = Fx::light_intent();
    write(&fx, DESIGN);
    let p = fx.project();
    gate::open(&mut Cx::new(&p), "plan", "design", None).unwrap();
    bf::run::page_set(&p, "gate-plan", "https://example.com/pages/x").unwrap();
    fx
}

/// Two approved promises that were edited, each with a verdict that it says something new, and shown in the list.
pub fn changed() -> Fx {
    let fx = opened();
    say(&fx, "Yes, I approve the plan.");
    let o = fx.bf(&["word", "--quote", "I approve the plan", "--gate", "plan"]);
    assert_eq!(o.code, 0, "{}", o.all());
    write(&fx, &DESIGN.replace("a second", "a minute").replace("in English", "in German"));
    let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
    let approved = decide(&g.input()).approved;
    for id in ["N-1", "N-2"] {
        let to = &g.promises.iter().find(|p| p.id == id).unwrap().fp;
        let kind = bf::flow::decide::VerdictKind::Change;
        let line = verdict_given(id, &approved[id], to, kind, "judge", true, "Other.");
        append(&mut Cx::new(&fx.project()), vec![("verdict.given".into(), line)]).unwrap();
    }
    assert_eq!(fx.in_harness("", &["next"]).code, 0);
    fx
}

#[test]
fn a_change_by_id_follows_its_own_lines() {
    for (message, open) in [
        ("N-1: approved.\nN-2: approved.\n3. The shop sign is wrong.", &[][..]),
        ("N-1: approved.\nN-2: not yet.", &["N-2"]),
        ("N-1: approved.\nN-2: approved.\nWait, not yet, I want to read both again.", &["N-1", "N-2"]),
    ] {
        let fx = changed();
        say(&fx, message);
        let out = fx.bf(&["word", "--quote", message, "--change", "N-1,N-2"]);
        let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
        let left: Vec<String> = decide(&g.input()).open_changes.iter().map(|c| c.id.clone()).collect();
        println!("## {message:?} left {left:?}\n{}", out.all());
        for id in ["N-1", "N-2"] {
            let is_open = left.iter().any(|l| l == id);
            assert!(is_open || !open.contains(&id), "a no was taken: {message}: {}", out.all());
        }
        assert_eq!(left, open, "{message}: {}", out.all());
    }
}

/// A gate reads its whole message, as before.
#[test]
fn a_gate_counts_a_word_of_refusal_in_every_line() {
    for message in [
        "I approve the plan.\n2. The lamp text is not good.",
        "N-1 is fine.\nN-2 is fine.\nI approve the plan.\n4. The mail can wait until later.",
    ] {
        let fx = opened();
        say(&fx, message);
        let out = fx.bf(&["word", "--quote", message, "--gate", "plan"]);
        assert_eq!(out.code, 2, "{message}: {}", out.all());
        let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
        assert!(!decide(&g.input()).design_approved, "{message}");
    }
}

pub const ALL: &[&str] = ENTRIES;

/// Not knowing beside a handing over in the same line is a yes, and `--seen` alone closes what no line refuses. Written with
/// the rule for them, before the build was seen.
const HANDED_YESES: &[Case] = &[
    case("handed over", &["--keep", "D-1,D-2"], "D-1: keep.\nD-2: no idea, decide yourself.", &["D-1", "D-2"], &[]),
    case("handed over in the next sentence of the line", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: I'm not sure. Your call.", &["D-1", "D-2"], &[]),
    case("handed over, another refused", &["--keep", "D-1,D-2,D-3"],
        "D-1: not sure, your call.\nD-2: no.\nD-3: yes.", &["D-1", "D-3"], &["D-2"]),
    case("seen alone, one put off", &["--seen"],
        "I have seen the list.\nD-4: not now.\nD-5: fine.\n7. The lamp is wrong.",
        &["D-1", "D-2", "D-3", "D-5", "D-6", "D-7", "D-8", "D-9", "D-10", "D-11"], &["D-4"]),
    case("seen alone, a range put off", &["--seen"],
        "I saw the list.\nD-1: no.\nD-4 to D-6: later.",
        &["D-2", "D-3", "D-7", "D-8", "D-9", "D-10", "D-11"], &["D-1", "D-4", "D-5", "D-6"]),
    case("seen alone, not knowing", &["--seen"],
        "I saw the list.\nD-2: no idea.",
        &["D-1", "D-3", "D-4", "D-5", "D-6", "D-7", "D-8", "D-9", "D-10", "D-11"], &["D-2"]),
    case("seen alone, handed over", &["--seen"], "I saw the list.\nD-2: not sure, your call.", ALL, &[]),
];

/// A real no, a not yet, or not knowing that hands nothing over.
const HANDED_NOES: &[Case] = &[
    case("not knowing alone", &["--keep", "D-1,D-2"], "D-1: keep.\nD-2: no idea.", &["D-1"], &["D-2"]),
    case("handed over on another line", &["--keep", "D-1,D-2,D-3"],
        "D-1: keep.\nD-2: not sure.\nD-3: your call.", &["D-1"], &["D-2"]),
    case("handed over in the line below", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: no idea.\nDecide yourself about the colour of the lamp.", &["D-1"], &["D-2"]),
    case("a plain no and a handing over", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: no, drop it, how is your call.", &["D-1"], &["D-2"]),
    case("not knowing, a no and a handing over", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: not sure why, but don't do it. The wording is your call.", &["D-1"], &["D-2"]),
    case("wait, then decide", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: no idea. Wait for the numbers, then decide yourself.", &["D-1"], &["D-2"]),
    case("not sure that it is theirs", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: I'm not sure it is your call.", &["D-1"], &["D-2"]),
    case("not theirs", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: no idea, but this is not your call.", &["D-1"], &["D-2"]),
    case("never theirs alone", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: not sure. Never decide yourself on money.", &["D-1"], &["D-2"]),
    case("whether it is theirs is a question", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: not sure. Is that your call?", &["D-1"], &["D-2"]),
    case("they decide once I have read it", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: not sure, decide yourself only after I have read it.", &["D-1"], &["D-2"]),
    case("the rest is theirs, a no stays", &["--keep", "D-1,D-2"],
        "D-1: keep.\nD-2: no.\nThe rest is up to you.", &["D-1"], &["D-2"]),
    case("handed over, then all taken back", &["--keep", "D-1,D-2"],
        "D-1: not sure, your call.\nD-2: keep.\nStop, wait with all of it.", &[], &["D-1", "D-2"]),
    case("seen alone, a no without an id", &["--seen"],
        "I have seen the list.\nI do not want any of it this month.\nD-5: fine.", &[], ALL),
    case("seen alone, no id is named", &["--seen"], "I saw the list.\n2. The lamp is wrong.", &[], ALL),
    case("seen alone, all taken back", &["--seen"],
        "I saw the list.\nD-3: fine.\nWait with all of it.", &[], ALL),
];

#[test]
fn a_decision_handed_over_in_the_same_line_is_a_yes() {
    let (taken, refused) = run(HANDED_YESES);
    assert!(taken.is_empty(), "{}", taken.join("\n"));
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

#[test]
fn a_handing_over_hides_no_real_no() {
    let (taken, _) = run(HANDED_NOES);
    assert!(taken.is_empty(), "{} of {}\n{}", taken.len(), HANDED_NOES.len(), taken.join("\n"));
}

#[test]
fn a_no_beside_a_handing_over_refuses_only_its_id() {
    let (_, refused) = run(HANDED_NOES);
    assert!(refused.is_empty(), "{} of {}\n{}", refused.len(), HANDED_NOES.len(), refused.join("\n"));
}

/// Found after the build was seen. The engine before the reading by line refused each of these, so each no was held.
const FOUND: &[Case] = &[
    case("num last: don't record yet", &["--keep", "D-1,D-2,D-3"], "1. D-1 yes\n2. D-2 yes\n3. D-3 yes\n4. Don't record this yet.", &[], &["D-1","D-2","D-3"]),
    case("num last: hold on", &["--keep", "D-1,D-2,D-3"], "1. D-1 yes\n2. D-2 yes\n3. D-3 yes\n4. Hold on, I need to think again.", &[], &["D-1","D-2","D-3"]),
    case("num last: not yet", &["--keep", "D-1,D-2,D-3"], "1. D-1 yes\n2. D-2 yes\n3. D-3 yes\n4. Not yet though.", &[], &["D-1","D-2","D-3"]),
    case("note last takes back", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: yes\nD-3: yes\nNote: do not record this before I say so.", &[], &["D-1","D-2","D-3"]),
    case("last names an unrelated id", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: yes\nD-3: yes\nBefore D-9 is done, please do not go on with these.", &[], &["D-1","D-2","D-3"]),
    case("german closing", &["--keep", "D-1,D-2,D-3"], "D-1: ja\nD-2: ja\nD-3: ja\n4. Aber erst nächste Woche, bitte warte.", &[], &["D-1","D-2","D-3"]),
    case("sub list numbered", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: two thoughts:\n  1. nice\n  2. not before spring\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("sub list numbered high", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: two thoughts:\n  20. nice\n  21. not before spring\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("other id mentioned under answer", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: I like it.\nBut D-9 has to land first, so not yet.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: after", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: no idea, decide yourself after we have talked.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: tomorrow", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure, you decide tomorrow, first I look at it.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: you decide too much", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure, you decide too much without me.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: your call was", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure, your call was too quick.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: your decision worries", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure. Your decision worries me.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: your choice is odd", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: I'm not sure, your choice looks odd to me.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: you pick the wording only", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure about this one, you pick the colour only.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: not sure I want this", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: not sure I want this at all, your call on the name.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: I don't know if I like, up to you to convince", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: I don't know, up to you to convince me.\nD-3: yes", &["D-1","D-3"], &["D-2"]),
    case("h: on D-3 same line two ids", &["--keep", "D-1,D-2,D-3"], "Hello.\nD-1: yes\nD-2: not sure. D-3: your call.", &["D-1"], &["D-2"]),
    case("h: in one line message", &["--keep", "D-2"], "D-2: no idea, your call sounds risky.", &[], &["D-2"]),
    case("h: rest up to them", &["--keep", "D-1,D-2,D-3"], "D-1: yes\nD-2: yes\nThe rest is up to you to explain first.", &["D-1","D-2"], &["D-3"]),
    case("s: never", &["--seen"], "I saw the list.\nD-1: yes\n14. Close nothing else yet, please wait.", &[], &["D-3","D-4"]),
    case("n: answer my questions first", &["--keep", "D-1,D-2,D-3"], "Answer my questions first:\nD-1: yes\nD-2: yes\nD-3: yes", &[], &["D-1","D-2","D-3"]),
];

#[test]
fn no_message_that_was_refused_before_is_a_yes_now() {
    let (taken, _) = run(FOUND);
    assert!(taken.is_empty(), "{} of {}\n{}", taken.len(), FOUND.len(), taken.join("\n"));
}
