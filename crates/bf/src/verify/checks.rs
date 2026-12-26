//! The checks that the main session registers under a name: what the engine takes as one, the lines that register, take
//! off, ask for and decline one, and what the page of a gate says of them. What stands under a name, and whether a
//! receipt is of it, is `state::checks`.

use crate::events::{Item, CHECK_ADDED, CHECK_ASKED, CHECK_DECLINED, CHECK_DROPPED};
use crate::facts::content::{places_of, Place};
use crate::flowcmd::events::{GATE_OPENED, VERIFY_STARTED, WORD_RECORDED};
use crate::lock::guards;
use crate::refusal::{from_key, Fail, R};
use crate::standing::pagedata::{row_id, Entry, Section};
use crate::state::checks::{fold, shown, Answer, Book, Check, Under, Wish};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// The longest name of a check.
const MAX_NAME: usize = 64;
/// The largest file whose hash a line keeps, in bytes.
const MAX_FILE: u64 = 64 * 1024 * 1024;

/// Why the engine may not run a command itself, or nothing when it may: the guard's answer, which stands above this.
pub type Judge<'a> = &'a dyn Fn(&Project, &[String], &Path) -> Option<String>;

fn no(kind: &str, values: &[(&str, &str)]) -> Fail {
    from_key(&["checks.no", kind].join("."), values)
}

/// A check as somebody names it on a command line.
pub struct Named<'a> {
    pub name: &'a str,
    pub repo: Option<&'a str>,
    pub argv: &'a [String],
    pub why: &'a str,
}

fn is_name(name: &str) -> bool {
    crate::jobs::is_name(name) && name.len() <= MAX_NAME
}

/// The name of a check on the command line, or a "no".
pub fn name_of(given: &str) -> R<&str> {
    match is_name(given) {
        true => Ok(given),
        false => Err(no("name", &[("given", given)])),
    }
}

fn why_of(why: &str) -> R<String> {
    let why = crate::strings::clean(why);
    let why: String = why.chars().filter(|c| !is_unseen(*c)).collect();
    match why.trim() {
        "" => Err(no("why", &[])),
        why => Ok(why.to_string()),
    }
}

/// The folder of the project that a repository stands in.
fn folder_of(p: &Project, repo: Option<&str>) -> R<Place> {
    let repo = match (repo, p.repos.as_slice()) {
        (Some(name), _) => p.repo(name)?,
        (None, [only]) => only,
        _ => return Err(no("which_repo", &[])),
    };
    let found = places_of(p, &[])?.into_iter().find(|x| x.repo == repo.name);
    found.ok_or_else(|| no("which_repo", &[]))
}

/// Whether a sign shows nothing of itself, or changes how the signs around it are shown: a line break and every other
/// control character, the marks for the direction of a text, and the signs that take no room.
fn is_unseen(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}'
            | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}' | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
}

/// Whether a word names a file that lies outside the repository. It guards against mistakes: a path inside a longer word
/// is not found.
fn is_outside(word: &str) -> bool {
    word.starts_with(['/', '~']) || word == ".." || word.starts_with("../")
}

/// Refuses a command that the engine does not take as a check: one program and its arguments, whose steps stand in the
/// repository, where a reader finds them.
fn fits(p: &Project, name: &str, argv: &[String], dir: &Path, judge: Judge) -> R<()> {
    if argv.first().is_none_or(|w| w.is_empty()) {
        return Err(no("no_command", &[("name", name)]));
    }
    let word = |kind: &str, w: &str| Err(no(kind, &[("name", name), ("word", w)]));
    if argv.iter().any(|w| w.chars().any(is_unseen)) {
        return Err(no("unseen", &[("name", name)]));
    }
    if let Some(w) = crate::evidence::shell_operator_word(argv, false) {
        return word("operator", &w);
    }
    if crate::shell::runs_a_text(argv) {
        return word("shell_text", &shown(argv));
    }
    if let Some(w) = argv.iter().find(|w| is_outside(w)) {
        return word("outside", w);
    }
    may_run(p, name, argv, dir, judge)
}

/// The "no" of the guard to a command that the engine is about to run, or to keep for a later run.
pub fn may_run(p: &Project, name: &str, argv: &[String], dir: &Path, judge: Judge) -> R<()> {
    match judge(p, argv, dir) {
        None => Ok(()),
        Some(why) => Err(no("guard", &[("name", name), ("why", &why)])),
    }
}

/// The hash of each file of the folder that a word of the command names, the program included.
fn files_named(argv: &[String], dir: &Path) -> BTreeMap<String, String> {
    let hash = |w: &String| {
        if w.is_empty() || w.starts_with('-') || is_outside(w) {
            return None;
        }
        let file = dir.join(w);
        let small = std::fs::metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE);
        let hash = small.then(|| util::sha256_file(&file).ok()).flatten()?;
        Some((w.clone(), hash))
    };
    argv.iter().filter_map(hash).collect()
}

/// The fields of a line that names a check whole, once the engine takes it as one.
fn line_of(p: &Project, given: &Named, by: &str, judge: Judge) -> R<Value> {
    let name = name_of(given.name)?;
    let why = why_of(given.why)?;
    let place = folder_of(p, given.repo)?;
    fits(p, name, given.argv, &place.dir, judge)?;
    Ok(json!({"name": name, "repo": place.repo, "argv": given.argv, "why": why, "by": by}))
}

/// Appends one line on checks. Whether it may be written is asked under the lock of the log.
fn append(
    cx: &mut Cx,
    kind: &str,
    mut line: Value,
    judge: &dyn Fn(&Book, &[Value]) -> R<Value>,
) -> R<()> {
    let mut log = guards::intent_log(cx, &t("checks.lock", &[]))?;
    let lines = log.log_lines()?;
    let more = judge(&fold(&lines), &lines)?;
    for (key, value) in more.as_object().into_iter().flatten() {
        line[key] = value.clone();
    }
    log.append(vec![Item::new(kind, line)])?;
    Ok(())
}

/// `bf check add`: registers a check. The one who asks is judged before.
pub fn add(cx: &mut Cx, given: &Named, by: &str, judge: Judge) -> R<Value> {
    let p = cx.project().clone();
    let mut line = line_of(&p, given, by, judge)?;
    let place = folder_of(&p, given.repo)?;
    line["files"] = json!(files_named(given.argv, &place.dir));
    let name = given.name;
    append(
        cx,
        CHECK_ADDED,
        line.clone(),
        &|book, _| match book.lines_of(name).next() {
            Some(c) => Err(no("taken", &[("name", name), ("command", &c.command())])),
            None => Ok(Value::Null),
        },
    )?;
    Ok(line)
}

/// `bf check drop`: takes every line off that stands under the name. A duty that names the check holds it, but for a name
/// under which two commands stand: there the way on is to take it off.
pub fn drop(cx: &mut Cx, name: &str, why: &str, by: &str) -> R<()> {
    let name = name_of(name)?;
    let line = json!({"name": name, "why": why_of(why)?, "by": by});
    append(cx, CHECK_DROPPED, line, &|book, log| {
        if book.under(name) == Under::Nothing {
            return Err(no("unknown", &[("name", name)]));
        }
        let duties = crate::state::duties::fold(log).duties;
        let naming = duties.iter().filter(|d| d.check == name);
        let naming: Vec<&str> = naming.map(|d| d.name.as_str()).collect();
        if !naming.is_empty() && book.under(name) != Under::Contested {
            let values = [("name", name), ("duties", &naming.join(", "))];
            return Err(no("in_use", &values));
        }
        Ok(Value::Null)
    })
}

/// `bf check ask`: the verifier of verification `n` asks for a check. It stops nothing and registers nothing.
pub fn ask(cx: &mut Cx, n: u64, given: &Named, by: &str, judge: Judge) -> R<Value> {
    let p = cx.project().clone();
    let mut line = line_of(&p, given, by, judge)?;
    line["n"] = json!(n);
    let name = given.name;
    append(cx, CHECK_ASKED, line.clone(), &|book, _| {
        if let Some(c) = book.lines_of(name).next() {
            return Err(no("stands", &[("name", name), ("command", &c.command())]));
        }
        match book.open_wishes().any(|w| w.n == n && w.check.name == name) {
            true => Err(no("asked", &[("name", name)])),
            false => Ok(Value::Null),
        }
    })?;
    Ok(line)
}

/// `bf check decline`: answers every open wish for a check of this name with a "no".
pub fn decline(cx: &mut Cx, name: &str, why: &str, by: &str) -> R<()> {
    let name = name_of(name)?;
    let line = json!({"name": name, "why": why_of(why)?, "by": by});
    append(cx, CHECK_DECLINED, line, &|book, _| match book
        .open_wishes()
        .any(|w| w.check.name == name)
    {
        true => Ok(Value::Null),
        false => Err(no("no_wish", &[("name", name)])),
    })
}

/// The check that stands under a name, for a command that runs it or rests on it.
pub fn standing<'a>(book: &'a Book, name: &'a str) -> R<&'a Check> {
    match book.under(name) {
        Under::One(check) => Ok(check),
        Under::Contested => Err(no("contested", &[("name", name)])),
        Under::Nothing => Err(no("not_registered", &[("name", name)])),
    }
}

/// The checks of the intent in hand.
pub fn book(cx: &mut Cx) -> R<Book> {
    match cx.project().layout.has_intent() {
        true => Ok(fold(&cx.log_lines()?)),
        false => Ok(Book::default()),
    }
}

// What the human and the verifier read.

/// Where a check runs, in words, for a project with several repositories.
fn in_repo(p: &Project, check: &Check) -> String {
    match p.repos.len() > 1 {
        true => t("checks.in_repo", &[("repo", &check.repo)]),
        false => String::new(),
    }
}

/// A check in one line: its name, its command and where it runs.
pub fn said(p: &Project, check: &Check) -> String {
    let command = check.command();
    let values = [
        ("name", check.name.as_str()),
        ("command", &command),
        ("in_repo", &in_repo(p, check)),
    ];
    t("checks.said", &values)
}

/// How the main session gives a verifier what it asked for. A name that stands for something else has to go first.
fn register(p: &Project, book: &Book, w: &Wish) -> String {
    let c = &w.check;
    if let Some(other) = book.lines_of(&c.name).next() {
        let values = [
            ("name", c.name.as_str()),
            ("command", &other.command()),
            ("asked", &c.command()),
        ];
        return t("checks.register_after", &values);
    }
    let repo = match p.repos.len() > 1 {
        true => [" --repo ", &c.repo].concat(),
        false => String::new(),
    };
    let values = [
        ("name", c.name.as_str()),
        ("repo", &repo),
        ("command", &c.command()),
    ];
    t("checks.register", &values)
}

/// For the main session: the wishes of the verification under way that nobody answered, and the names under which two
/// commands stand, one sentence for each.
pub fn for_checklist(p: &Project, book: &Book, under_way: Option<u64>) -> Vec<String> {
    let contested = book.contested();
    let contested = contested
        .iter()
        .map(|name| t("checks.next.contested", &[("name", name)]));
    let wishes = book.open_wishes().filter(|w| Some(w.n) == under_way);
    let wishes = wishes.map(|w| {
        let c = &w.check;
        let values = [
            ("n", w.n.to_string()),
            ("name", c.name.clone()),
            ("why", c.why.clone()),
            ("register", register(p, book, w)),
        ];
        let values: Vec<(&str, &str)> = values.iter().map(|(k, v)| (*k, v.as_str())).collect();
        t("checks.next.asked", &values)
    });
    contested.chain(wishes).collect()
}

/// The checks that the page of the gate the human approved last showed, by the seals of their lines.
fn shown_before(raw: &[Value]) -> Option<Vec<String>> {
    let mut opened: Map<String, Value> = Map::new();
    let mut before = None;
    for ev in raw {
        if ev["kind"] == GATE_OPENED {
            opened.insert(
                ev["gate"].as_str().unwrap_or("").to_string(),
                ev["checks"].clone(),
            );
        } else if ev["kind"] == WORD_RECORDED {
            let acts = ev["acts"].as_array().into_iter().flatten();
            for act in acts.filter(|a| a["act"] == "approve_gate") {
                before = opened
                    .get(act["gate"].as_str().unwrap_or(""))
                    .cloned()
                    .or(before);
            }
        }
    }
    let seals = before?;
    let seals = seals.as_array().into_iter().flatten();
    Some(
        seals
            .filter_map(|s| s.as_str().map(str::to_string))
            .collect(),
    )
}

/// The seals of the lines that stand, for the line of a gate that shows them.
pub fn seals_standing(book: &Book) -> Value {
    json!(book.standing().map(|c| &c.seal).collect::<Vec<_>>())
}

/// The words of a command that name a file which is another one than when the check was registered.
fn changed_files(check: &Check, places: &[Place]) -> Vec<String> {
    let Some(place) = places.iter().find(|x| x.repo == check.repo) else {
        return Vec::new();
    };
    let now = files_named(&check.argv, &place.dir);
    let mut words: Vec<&String> = check.files.keys().chain(now.keys()).collect();
    words.sort();
    words.dedup();
    words.retain(|w| check.files.get(*w) != now.get(*w));
    words.into_iter().cloned().collect()
}

/// The section "Checks" of the page of a gate: every check that stands, what became of the list since the page that the
/// human approved last, and what was added after the verification under way or on record was started.
pub fn section(
    p: &Project,
    raw: &[Value],
    book: &Book,
    places: &[Place],
    n: Option<u64>,
) -> Section {
    let before = shown_before(raw);
    let started = raw
        .iter()
        .find(|e| n.is_some() && e["kind"] == VERIFY_STARTED && e["n"].as_u64() == n);
    let started = started.and_then(|e| e["seq"].as_u64());
    let contested = book.contested();
    let old = |name: &str| -> Option<&Check> {
        let seals = before.as_ref()?;
        let was = |(c, _): &&(Check, _)| c.name == name && seals.contains(&c.seal);
        book.all.iter().find(was).map(|(c, _)| c)
    };
    let mut entries: Vec<Entry> = Vec::new();
    for c in book.standing() {
        let mut marks = Vec::new();
        if contested.contains(&c.name.as_str()) {
            marks.push(t("checks.mark.contested", &[]));
        }
        if before.is_some() {
            match old(&c.name) {
                None => marks.push(t("checks.mark.added", &[])),
                Some(was) if !was.is_same(c) => {
                    let was = was.command();
                    marks.push(t("checks.mark.changed", &[("command", &was)]));
                }
                Some(_) => {}
            }
        }
        if started.is_some_and(|at| c.seq > at) {
            let n = n.unwrap_or(0).to_string();
            marks.push(t("checks.mark.after_start", &[("n", &n)]));
        }
        let files = changed_files(c, places);
        if !files.is_empty() {
            marks.push(t("checks.mark.file", &[("files", &files.join(", "))]));
        }
        entries.push(Entry {
            id: row_id("check", &c.name),
            kind: t("checks.kind", &[]),
            sentence: said(p, c),
            parts: vec![
                ("why".into(), c.why.clone()),
                ("who".into(), c.by.clone()),
                ("state".into(), marks.join("; ")),
            ],
        });
    }
    // What was on that page and is gone.
    for (c, off) in &book.all {
        let was = before.as_ref().is_some_and(|b| b.contains(&c.seal));
        let Some(off) = off.as_ref().filter(|_| was) else {
            continue;
        };
        if book.lines_of(&c.name).next().is_none() {
            entries.push(Entry {
                id: row_id("check", &c.name),
                kind: t("checks.kind_off", &[]),
                sentence: said(p, c),
                parts: vec![
                    ("why".into(), off.why.clone()),
                    ("who".into(), off.by.clone()),
                    ("state".into(), t("checks.mark.off", &[])),
                ],
            });
        }
    }
    Section {
        folded: false,
        face: String::new(),
        name: t("checks.title", &[]),
        note: match entries.is_empty() {
            true => t("checks.none", &[]),
            false => t("checks.note", &[]),
        },
        entries,
    }
}

/// What verifiers of this intent asked for and did not get as they asked: declined, not answered, or registered with
/// another command. It stands beside the verification, whichever one it was asked for.
pub fn wishes_not_met(p: &Project, book: &Book) -> Vec<Entry> {
    let one = |w: &Wish| {
        let (state, who) = match &w.answer {
            Answer::Registered { same: true, .. } => {
                if book.lines_of(&w.check.name).any(|c| c.is_same(&w.check)) {
                    return None;
                }
                (t("checks.wish.off", &[]), "")
            }
            Answer::Registered { command, .. } => {
                (t("checks.wish.other", &[("command", command)]), "")
            }
            Answer::Open => (t("checks.wish.open", &[]), ""),
            Answer::Declined { off, later } => {
                let said = t("checks.wish.declined", &[("why", &off.why)]);
                let later = later.then(|| t("checks.wish.later", &[]));
                let said = [Some(said), later].into_iter().flatten();
                (said.collect::<Vec<_>>().join(" "), off.by.as_str())
            }
        };
        let n = w.n.to_string();
        let values = [("n", n.as_str()), ("said", &said(p, &w.check))];
        Some(Entry {
            id: row_id("asked", &[n.as_str(), &w.check.name].join(".")),
            kind: t("checks.wish.kind", &[]),
            sentence: t("checks.wish.sentence", &values),
            parts: vec![
                ("why".into(), w.check.why.clone()),
                ("who".into(), who.to_string()),
                ("state".into(), state),
            ],
        })
    };
    book.wishes.iter().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sign_that_a_reader_does_not_see_is_found() {
        for c in "\n\r\t\u{1b}\u{1f}\u{85}\u{200b}\u{202e}\u{2028}\u{2066}\u{feff}\u{e0041}".chars()
        {
            assert!(is_unseen(c), "{c:?}");
        }
        assert!(!"cargo test --name='é ü 中 🙂' $X".chars().any(is_unseen));
    }

    #[test]
    fn a_word_that_names_a_file_outside_the_repository_is_found() {
        for w in ["/bin/x", "~/x", "~", "..", "../x"] {
            assert!(is_outside(w), "{w}");
        }
        for w in ["x", "./x", "a/../x", "--config=/tmp/x", "...", "..x"] {
            assert!(!is_outside(w), "{w}");
        }
    }
}
