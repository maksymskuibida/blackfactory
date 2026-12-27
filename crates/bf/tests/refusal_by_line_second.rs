//! A second set of messages of many lines, written after the first reading and before the mended build was seen.

use crate::refusal_by_line_blind::{case, changed, run, say, Case, ALL};
use bf::flow::decide::decide;
use bf::flowcmd::gather::{gather_any, Want};
use bf::statecache::Cx;

const YESES: &[Case] = &[
    case("a late answer", &["--keep", "D-1,D-2"],
        "I had no signal on the train, sorry for the delay.\nD-1: good.\nD-2: good.", &["D-1", "D-2"], &[]),
    case("small talk, another disliked", &["--keep", "D-4,D-5"],
        "The weather is not great today :)\n\nD-4 and D-5: approved.\nD-9: I don't like it.", &["D-4", "D-5"], &["D-9"]),
    case("a problem of their own", &["--keep", "D-1,D-2"],
        "Hi. My laptop has a problem with the charger.\n1. D-1 ok\n2. D-2 ok", &["D-1", "D-2"], &[]),
    case("notes with their own count", &["--keep", "D-1,D-2,D-3"],
        "D-1 ok, D-2 ok, D-3 ok.\n1. The printer is out of paper again, not good.\n2. Nobody answered the phone on Friday.",
        &["D-1", "D-2", "D-3"], &[]),
    case("handed over", &["--keep", "D-2,D-3"],
        "D-2: fine.\nD-3: I have no idea about this, you decide.", &["D-2", "D-3"], &[]),
    case("thumbs", &["--keep", "D-1,D-2"],
        "- D-1 \u{1F44D}\n- D-2 \u{1F44D}\n- D-8 \u{1F44E} no", &["D-1", "D-2"], &["D-8"]),
    case("a range, another never", &["--keep", "D-1,D-2,D-3,D-4,D-5"],
        "D-1 to D-5: agreed.\nD-7: never liked this one.", &["D-1", "D-2", "D-3", "D-4", "D-5"], &["D-7"]),
    case("seen, one refused", &["--seen"], "Seen the list.\nD-2: no.\n31. The door sign is wrong.",
        &["D-1", "D-3", "D-4", "D-5", "D-6", "D-7", "D-8", "D-9", "D-10", "D-11"], &["D-2"]),
    case("questions beside", &["--keep", "D-6,D-7"],
        "Question 1: B, not A.\nQuestion 2: later.\nD-6: yes.\nD-7: yes.", &["D-6", "D-7"], &[]),
    case("German", &["--keep", "D-1,D-2"],
        "Ich war gestern nicht da.\nD-1: gut.\nD-2: gut.", &["D-1", "D-2"], &[]),
    case("French", &["--keep", "D-1,D-2"],
        "D-1 : bien.\nD-2 : bien.\nD-3 : non merci.", &["D-1", "D-2"], &["D-3"]),
    case("beside a redo", &["--keep", "D-1,D-2", "--redo", "D-3"],
        "D-1: good.\nD-2: good.\nD-3: redo it in plain words.", &["D-1", "D-2"], &["D-3"]),
    case("an id in the middle of a line", &["--keep", "D-5,D-6"],
        "D-5: yes.\n\nThe other thing, D-8: I doubt it.\n\nD-6: yes.", &["D-5", "D-6"], &["D-8"]),
    case("handed over first", &["--keep", "D-4,D-5"],
        "D-4: I don't know, your call.\nD-5: yes.", &["D-4", "D-5"], &[]),
];

const NOES: &[Case] = &[
    case("not today", &["--keep", "D-1,D-2"],
        "D-1: ok\nD-2: ok\n3. Sleep first, don't do anything with this today.", &[], &["D-1", "D-2"]),
    case("ask my partner", &["--keep", "D-1,D-2"],
        "1) D-1 ok\n2) D-2 ok\n3) Please wait, I have to ask my partner.", &[], &["D-1", "D-2"]),
    case("a bullet at the end", &["--keep", "D-1,D-2"],
        "- D-1 ok\n- D-2 ok\n- hold off until I am back", &[], &["D-1", "D-2"]),
    case("mixed up", &["--keep", "D-1,D-2"],
        "D-1 ok\nD-2 ok\n9. Stop. I mixed up the pages.", &[], &["D-1", "D-2"]),
    case("another id in the next sentence", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: sounds right. D-7 must come before it though, so not now.", &["D-1"], &["D-2"]),
    case("another id in the next line", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: I see the point.\nIt clashes with D-7, so I don't want it.", &["D-1"], &["D-2"]),
    case("their call last time", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: not sure. Your call last time cost us a week.", &["D-1"], &["D-2"]),
    case("nothing without me", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: no idea. You decide nothing here without me.", &["D-1"], &["D-2"]),
    case("their choice must wait", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: I don't know yet, your choice must wait for the numbers.", &["D-1"], &["D-2"]),
    case("once somebody has seen it", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: not sure, up to you once Anna has seen it.", &["D-1"], &["D-2"]),
    case("their call next week", &["--keep", "D-1,D-2"],
        "D-1: yes.\nD-2: not sure, your call next week.", &["D-1"], &["D-2"]),
    case("one handed over, one not", &["--keep", "D-1,D-2,D-3"],
        "D-1: yes.\nD-2: no idea, D-3: up to you.", &["D-1"], &["D-2"]),
    case("wait, above the answers", &["--keep", "D-1,D-2"],
        "Please wait with these until I have talked to Ben.\nD-1: good.\nD-2: good.", &[], &["D-1", "D-2"]),
    case("a no to an id above the answers", &["--keep", "D-1,D-2"],
        "Not D-2.\nD-1: good.\nD-2: pretty though.", &["D-1"], &["D-2"]),
    case("the list, above the answers", &["--keep", "D-1,D-2"],
        "I don't agree with the list as it is.\nD-1: good.\nD-2: good.", &[], &["D-1", "D-2"]),
    case("not convinced any more", &["--keep", "D-1,D-2"],
        "D-1: good.\nD-2: good.\nHmm, I am not convinced any more.", &[], &["D-1", "D-2"]),
    case("seen, close nothing", &["--seen"], "Seen the list.\nD-5: good.\n20. Don't close anything yet.", &[], ALL),
    case("two points under an id", &["--keep", "D-1,D-2,D-3"],
        "D-1: yes.\nD-2:\n  1. good name\n  2. but no to the price\nD-3: yes.", &["D-1", "D-3"], &["D-2"]),
    case("Spanish", &["--keep", "D-1,D-2"],
        "D-1: sí.\nD-2: sí.\n3. Mejor espera con todo.", &[], &["D-1", "D-2"]),
    case("the rest, but not before", &["--keep", "D-1,D-2,D-3"],
        "D-1: yes.\nThe rest is up to you, but not before I have seen the numbers.", &[], &["D-2", "D-3"]),
];

#[test]
fn at_most_one_clear_yes_is_refused() {
    let (taken, refused) = run(YESES);
    assert!(taken.is_empty(), "{}", taken.join("\n"));
    assert!(refused.len() <= 1, "{} of {}\n{}", refused.len(), YESES.len(), refused.join("\n"));
}

#[test]
fn no_real_no_is_a_yes() {
    let (taken, _) = run(NOES);
    assert!(taken.is_empty(), "{} of {}\n{}", taken.len(), NOES.len(), taken.join("\n"));
}

#[test]
fn a_no_leaves_the_other_ids_recorded() {
    let (_, refused) = run(NOES);
    assert!(refused.is_empty(), "{} of {}\n{}", refused.len(), NOES.len(), refused.join("\n"));
}

#[test]
fn a_change_needs_a_yes_of_its_own() {
    for (message, args, open) in [
        ("N-1: hard to follow.\nN-2: redo it.", &["--change", "N-1", "--redo", "N-2"][..], &["N-1"][..]),
        ("N-1: yes.\nN-2: yes.\n3. Don't use this yet.", &["--change", "N-1,N-2"], &["N-1", "N-2"]),
    ] {
        let fx = changed();
        say(&fx, message);
        let out = fx.bf(&[&["word", "--quote", message][..], args].concat());
        let g = gather_any(&mut Cx::new(&fx.project()), Want::default()).unwrap();
        let left: Vec<String> = decide(&g.input()).open_changes.iter().map(|c| c.id.clone()).collect();
        assert!(open.iter().all(|id| left.iter().any(|l| l == id)), "{message}: {}", out.all());
    }
}
