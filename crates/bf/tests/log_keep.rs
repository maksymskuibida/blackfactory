//! The engine deletes and shortens nothing of the human's that it cannot give back whole. Every case is a damaged log that a
//! command may write: afterwards the file holds the bytes it held before, or a copy that the command names holds them all.

use crate::common::*;
use crate::rebuild::{again, net, second_intent, three_lines, Machine, Net, TAKE, TAKEN};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

const OWN: &str = "factory/log/events.jsonl";
const SECOND: &str = "factory/spaces/default/intents/second/log/events.jsonl";

/// The first lines, each made from the good one.
const FIRST: [&str; 10] = [
    "good", "none", "blank", "zero bytes", "half", "no JSON", "no event", "no text", "a byte that is no text", "old flow",
];
/// What the log ends with, behind its good lines.
const ENDS: [&str; 9] = ["whole", "no line end", "half a line", "own words", "zero bytes", "no text", "nothing else", "half a line with its end", "nothing else but its end"];

fn first_line(how: &str, good: &str) -> Vec<u8> {
    let line = |text: &[u8]| [text, b"\n"].concat();
    match how {
        "good" => line(good.as_bytes()),
        "none" => Vec::new(),
        "blank" => line(b"  "),
        "zero bytes" => line(&[0; 40]),
        "half" => line(&good.as_bytes()[..good.len() / 2]),
        "no JSON" => line(b"My own text."),
        "no event" => line(b"{\"seq\":1}"),
        "no text" => line(b"\xff\xfe\xfd"),
        "a byte that is no text" => {
            let at = good.find("\"at\":\"").unwrap() + 6;
            line(&[&good.as_bytes()[..at], b"\xff", &good.as_bytes()[at..]].concat())
        }
        "old flow" => line(good.replace("intent.begun", "project.init").as_bytes()),
        _ => panic!("{how}"),
    }
}

/// The bytes of a log whose first line and whose end are damaged in these ways.
fn damaged(good: &str, first: &str, end: &str) -> Vec<u8> {
    let (line, rest) = good.split_once('\n').unwrap();
    let first = first_line(first, line);
    let all = |end: &[u8]| [&first[..], rest.as_bytes(), end].concat();
    match end {
        "whole" => all(b""),
        "no line end" => all(b"").strip_suffix(b"\n").unwrap_or_default().to_vec(),
        "half a line" => all(b"{\"seq\":99,\"kind\":\"human.tu"),
        "half a line with its end" => all(b"{\"kind\":\"My own text\n"),
        "nothing else but its end" => first,
        "own words" => all(b"My own words."),
        "zero bytes" => all(&[0; 30]),
        "no text" => all(b"{\"mine\":\"\xff\xfe"),
        "nothing else" => first.strip_suffix(b"\n").unwrap_or_default().to_vec(),
        _ => panic!("{end}"),
    }
}

/// Folders as they were, for the next case. The paths stay the same, because a clone names its remote by one.
struct Kept {
    folders: Vec<PathBuf>,
    copy: tempfile::TempDir,
}

fn cp(from: &Path, to: &Path) {
    let o = Command::new("cp").arg("-a").arg(from).arg(to).output().unwrap();
    assert!(o.status.success(), "{o:?}");
}

impl Kept {
    fn of(folders: Vec<PathBuf>) -> Kept {
        let copy = tempfile::tempdir().unwrap();
        for (i, folder) in folders.iter().enumerate() {
            cp(folder, &copy.path().join(i.to_string()));
        }
        Kept { folders, copy }
    }
    fn back(&self) {
        for (i, folder) in self.folders.iter().enumerate() {
            fs::remove_dir_all(folder).unwrap();
            cp(&self.copy.path().join(i.to_string()), folder);
        }
    }
}

/// Whether nothing of `before` is lost: the log begins with it, or a copy that `said` names does.
fn is_kept(m: &Machine, log: &Path, before: &[u8], said: &str) -> bool {
    let now = fs::read(log).unwrap_or_default();
    let copies = fs::read_dir(m.root.join(".git")).unwrap().flatten();
    now.starts_with(before)
        || copies.map(|e| e.path()).any(|file| {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            name.starts_with("bf-kept-") && said.contains(&name) && fs::read(&file).unwrap().starts_with(before)
        })
}

/// Whether the log holds each line of `before` by the seal that it had first.
fn holds_each_line(log: &Path, before: &[u8]) -> bool {
    let now = fs::read_to_string(log).unwrap_or_default();
    let seals = String::from_utf8_lossy(before).lines().map(seal).collect::<Vec<_>>();
    !seals.is_empty() && seals.iter().all(|h| now.contains(h.as_str()))
}

fn seal(line: &str) -> String {
    let line: serde_json::Value = serde_json::from_str(line).unwrap();
    line["h"].as_str().unwrap().to_string()
}

/// Every end of the log at `path` behind the first line `first`, each followed by `act`, which gives what it printed.
/// The time of each cell is printed.
fn table(n: &Net, m: &Machine, path: &str, good: &str, first: &str, act: &dyn Fn(&Machine) -> String) {
    let kept = Kept::of(vec![m.root.clone(), m.base.clone(), n.tmp.path().join("bare.git")]);
    let log = m.root.join(path);
    let mut lost = Vec::new();
    for end in ENDS {
        let start = Instant::now();
        let before = damaged(good, first, end);
        fs::create_dir_all(log.parent().unwrap()).unwrap();
        fs::write(&log, &before).unwrap();
        let said = act(m);
        // A log with no damage may be joined: its lines get new numbers, and all of them are there.
        let is_joined = (first, end) == ("good", "whole") && holds_each_line(&log, &before);
        if !is_joined && !is_kept(m, &log, &before, &said) {
            lost.push(format!("{first} / {end}: {}", said.lines().take(6).collect::<Vec<_>>().join(" | ")));
        }
        kept.back();
        println!("cell {path}: {first} / {end}: {} ms", start.elapsed().as_millis());
    }
    assert!(lost.is_empty(), "{} of {} lose text:\n{}", lost.len(), ENDS.len(), lost.join("\n"));
}

/// One test for each first line, so that none runs long on a slow machine. A first line without a
/// part does not compile, and a part whose name is not that of its first line fails.
macro_rules! parts {
    ($($table:ident => $run:expr;)*) => { $(
        mod $table {
            use super::*;
            parts!(@each $run; good 0, none 1, blank 2, zero_bytes 3, half 4, no_json 5, no_event 6, no_text 7,
                a_byte_that_is_no_text 8, old_flow 9);
        }
    )* };
    (@each $run:expr; $($part:ident $at:literal),*) => {
        const _: [usize; FIRST.len()] = [$($at),*];
        $(
            #[test]
            fn $part() {
                assert_eq!(FIRST[$at].replace(' ', "_").to_lowercase(), stringify!($part));
                let run: fn(&str) = $run;
                run(FIRST[$at]);
            }
        )*
    };
}

parts! {
    a_sync_on_the_state_branch_keeps_the_own_log => |first| a_sync_keeps(OWN, None, first);
    a_sync_on_the_state_branch_keeps_a_log_that_this_clone_lacks => |first| a_sync_keeps(SECOND, None, first);
    a_sync_from_another_branch_keeps_the_own_log => |first| a_sync_keeps(OWN, Some("work"), first);
    a_sync_from_another_branch_keeps_a_log_that_this_clone_lacks => |first| a_sync_keeps(SECOND, Some("work"), first);
    a_taking_and_the_way_back_that_it_prints_keep_the_log => a_taking_keeps;
    the_way_back_of_a_machine_without_its_state_keeps_the_log => a_way_back_keeps;
}

/// A clone that lacks what the remote has since then: a line of the intent in hand, and the whole second intent.
fn behind<'a>(n: &'a Net, branch: Option<&str>) -> (Machine<'a>, String) {
    let there = n.cloud("there");
    there.bf(&["status"]);
    if let Some(name) = branch {
        git(&there.root, &["checkout", "-q", "-b", name]);
    }
    there.bf(&["cleanup", "add", "copy", "/tmp/there", "--why", "x"]);
    second_intent(&n.first());
    n.first().bf(&["cleanup", "add", "copy", "/tmp/first", "--why", "x"]);
    n.sync();
    let second = fs::read_to_string(n.fx.root.join(SECOND)).unwrap();
    (there, second)
}

fn sync(m: &Machine) -> String {
    m.run(&["sync"], "").all()
}

fn a_sync_keeps(path: &str, branch: Option<&str>, first: &str) {
    let n = net();
    let (there, second) = behind(&n, branch);
    let own = fs::read_to_string(there.root.join(OWN)).unwrap();
    let good = if path == OWN { own } else { second };
    table(&n, &there, path, &good, first, &sync);
}

/// The human takes the log. Where the taking is refused and prints a way back, that one is gone too.
fn a_taking_keeps(first: &str) {
    let n = net();
    let m = n.first();
    three_lines(&m);
    n.sync();
    m.bf(&["cleanup", "add", "copy", "/tmp/not-sent", "--why", "x"]);
    let good = fs::read_to_string(m.root.join(OWN)).unwrap();
    table(&n, &m, OWN, &good, first, &|m| {
        let mut said = m.run(&["status"], "").all();
        said += &m.human(TAKEN);
        let took = m.run(&TAKE, "");
        said += &took.all();
        if took.stderr.contains("restore --source=") {
            said += &again(m, &took, "restore --source=").1;
        }
        said
    });
}

/// The way back that a machine prints whose state is gone.
fn a_way_back_keeps(first: &str) {
    let n = net();
    three_lines(&n.first());
    n.sync();
    let there = n.cloud("there");
    fs::create_dir_all(&there.base).unwrap();
    let good = fs::read_to_string(there.root.join(OWN)).unwrap();
    table(&n, &there, OWN, &good, first, &|m| {
        let o = m.run(&["hooks", "add", "stop", "--reminder", "x"], "");
        match o.stderr.contains("restore --source=") {
            true => o.all() + &again(m, &o, "restore --source=").1,
            false => o.all(),
        }
    });
}

/// Where no copy can be made, nothing is taken away, and the "no" says why in plain words.
#[test]
fn a_log_that_cannot_be_copied_stays_as_it_is() {
    let n = net();
    let (there, second) = behind(&n, None);
    let log = there.root.join(SECOND);
    let before = damaged(&second, "half", "nothing else but its end");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(&log, &before).unwrap();
    let hash = bf::util::sha256_hex(&before);
    for n in [8, 16, 64] {
        let name = format!("bf-kept-{}-events.jsonl", &hash[..n]);
        fs::write(there.root.join(".git").join(name), "something else").unwrap();
    }
    let no = there.run(&["sync"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_four_parts(&no.stderr);
    assert!(no.stderr.contains("hold something else") && !no.stderr.contains("error"), "{}", no.all());
    assert_eq!(fs::read(&log).unwrap(), before);
}

/// The log of an intent that was never sent, destroyed as a whole: the head of this machine still counts its lines, so the
/// sync on the state branch says no and sends nothing. The one from another branch leaves such a log out.
#[test]
fn a_destroyed_log_that_was_never_sent_is_not_sent() {
    for branch in [None, Some("work")] {
        let n = net();
        let m = n.first();
        three_lines(&m);
        n.sync();
        if let Some(name) = branch {
            git(&m.root, &["checkout", "-q", "-b", name]);
        }
        second_intent(&m);
        let log = m.root.join(SECOND);
        let good = fs::read(&log).unwrap();
        let bare = n.tmp.path().join("bare.git");
        let refs = || git(&bare, &["for-each-ref"]);
        let first_refs = refs();
        let line = good.iter().position(|b| *b == b'\n').unwrap();
        let half = &good[..line / 2];
        let rows: [(&str, Vec<u8>); 12] = [
            ("zero bytes", vec![0; good.len()]),
            ("zero bytes and a line end", [&vec![0; good.len()][..], b"\n"].concat()),
            ("no text", vec![0xff; good.len()]),
            ("no text and a line end", [&vec![0xff; good.len()][..], b"\n"].concat()),
            ("half a line", half.to_vec()),
            ("half a line and a line end", [half, b"\n"].concat()),
            ("blank", b"\n\n".to_vec()),
            ("zero bytes before the others", [&vec![0; line][..], &good[line..]].concat()),
            ("no JSON before the others", [b"My own text.", &good[line..]].concat()),
            ("no JSON before the others, no line end", [b"My own text.", good[line..].trim_ascii_end()].concat()),
            ("an object that is no event", b"{\"seq\":1}".to_vec()),
            ("no event before the others", [b"{\"seq\":1}", &good[line..]].concat()),
        ];
        for (name, bad) in rows {
            fs::write(&log, &bad).unwrap();
            let o = m.run(&["sync"], "");
            if branch.is_none() {
                assert_eq!(o.code, 2, "{name}: {}", o.all());
                assert_four_parts(&o.stderr);
                assert!(o.stderr.contains(SECOND), "{name}: {}", o.all());
                assert_eq!(refs(), first_refs, "{name}: {}", o.all());
            }
            let there = git(&bare, &["ls-tree", "-r", "--name-only", "main"]);
            assert!(!there.contains(SECOND), "{branch:?} {name}: {}", o.all());
            assert_eq!(fs::read(&log).unwrap(), bad, "{branch:?} {name}");
        }
    }
}
