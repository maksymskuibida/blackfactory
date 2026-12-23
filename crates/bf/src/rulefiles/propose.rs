//! A change of a rule file is written down, and the text that is to stand there goes back. In that order, so no
//! text is ever lost: a process that stops between the two leaves a note, and the next look finishes the work.

use super::quick::{self, Quick};
use super::rule::{is_done, same, stands_for, Carried, Step};
use super::watch::{is_raw, stands_for_other, Watch};
use super::{accepted_line, sha_of};
use crate::events::{append_many_at, Place, RULEFILE_ACCEPTED, RULEFILE_PROPOSED};
use crate::reader::own;
use crate::refusal::R;
use crate::remote::own::{inside, is_rule, spelled};
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

/// The act of a line without a seal that keeps a change on a machine without the key.
pub const ACT: &str = "rulefile.proposed";

/// A difference between a rule file and its accepted text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    /// The accepted text.
    pub old: Option<String>,
    pub new: Option<String>,
    /// The text that is to stand in the file afterwards: the accepted one, or the one the turn found.
    pub back: Option<String>,
}

impl Change {
    pub fn old_sha(&self) -> String {
        sha_of(self.old.as_deref())
    }
    pub fn new_sha(&self) -> String {
        sha_of(self.new.as_deref())
    }
}

/// A proposal of this machine or another one, sealed or not.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub id: String,
    pub path: String,
    pub old: Option<String>,
    pub new: Option<String>,
    pub why: String,
    pub who: String,
    pub sealed: bool,
    /// The rule that it adds, changes or takes out.
    pub step: Step,
    /// The rule that it changes or takes out went another way, so the step cannot be made.
    pub overtaken: bool,
    /// Set for a proposal of the command. The level itself follows from the path.
    pub level: Option<String>,
    /// The rule of an earlier engine's run that it carries over.
    pub carried: Option<Carried>,
    /// What a look into that run found of it.
    pub carried_as: Option<String>,
}

/// The work of writing a file that a stopped process would leave undone.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Due {
    path: String,
    /// The file is written only while it holds the text of this hash.
    expect: String,
    text: Option<String>,
    section: Option<String>,
    /// The link that was accepted at the path.
    link: Option<String>,
}

/// What became of a change: its proposal, and whether the other text went back into the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub change: Change,
    pub id: String,
    pub back: bool,
}

fn due_file(p: &Project) -> PathBuf {
    quick::dir(p).join("rulefiles.due")
}

/// Every difference between the rule files and their accepted texts. None before the first sight. A file that is no
/// text and never had a line is not watched.
pub fn changes(w: &Watch, q: &Quick) -> Vec<Change> {
    if !q.begun() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (path, new) in states(w, q) {
        let old = q.accepted(&path);
        let unwatched = is_raw(new.as_deref()) && !q.files.contains_key(&path);
        if new != old && !unwatched {
            out.push(Change {
                back: old.clone(),
                path,
                old,
                new,
            });
        }
    }
    out
}

/// What the file at `path` holds, against what is accepted there.
pub fn state(w: &Watch, q: &Quick, path: &str) -> Option<String> {
    let held = q.files.get(path);
    w.seen(path, held.and_then(|h| h.link.as_deref()))
}

/// The same for every rule file on the disk and every one that has a line.
pub fn states(w: &Watch, q: &Quick) -> BTreeMap<String, Option<String>> {
    w.all(q.files.keys())
        .into_keys()
        .map(|path| {
            let now = state(w, q, &path);
            (path, now)
        })
        .collect()
}

/// Whether the change came in another form than an edit of an ordinary text file at its own path: a file that is no
/// text or too large, a link that leads to no file, or a file turned into a link. The engine does not take such a
/// change back and never accepts it. The human sees it, and the sync holds it.
pub fn other_form(w: &Watch, c: &Change) -> bool {
    stands_for_other(c.new.as_deref()) || w.linked_above(&c.path).is_some()
}

/// The lines of a first sight for the roots that have none yet, the whole project included: each file as it
/// stands, and a line without a text for a folder and for what is not there. `policy` is the accepted text of
/// the advisor's file that names the roots, or the file as it is before the first sight. A file that was a rule file
/// before a new root named it has no first sight.
pub fn first_items(w: &Watch, q: &Quick) -> Vec<(String, Value)> {
    let whole = !q.begun();
    let factory = format!("{}factory", w.prefix);
    let new_roots: Vec<&String> = w
        .roots
        .iter()
        .filter(|r| !q.files.contains_key(*r))
        .collect();
    // Every root that was ever named has a line, also one that the policy names no more. What was a rule file under one
    // of them has no second first sight: a text there that nobody accepted stays one.
    // An older engine took a path as the policy wrote it.
    let old_roots: Vec<String> = match new_roots.is_empty() {
        true => Vec::new(),
        false => {
            let named = q.files.keys().filter_map(|path| inside(path));
            named.map(|path| spelled(&w.top, &path)).collect()
        }
    };
    let was_rule = |path: &str| !whole && is_rule(&factory, &old_roots, path);
    let mut paths: BTreeMap<String, Option<String>> = BTreeMap::new();
    if whole {
        for name in ["policy.md", "policy.toml"] {
            paths.insert(format!("{factory}/{name}"), None);
        }
    }
    for r in new_roots.iter().filter(|r| !was_rule(r)) {
        paths.insert((*r).clone(), None);
    }
    for path in w.on_disk() {
        let below = new_roots.iter().any(|r| {
            path == **r
                || path
                    .strip_prefix(r.as_str())
                    .is_some_and(|x| x.starts_with('/'))
        });
        if (whole || below) && !q.files.contains_key(&path) && !was_rule(&path) {
            // A link is accepted as one when it leads to a file. A link to a link is only what it is.
            let text = w.seen(&path, w.link(&path).as_deref());
            paths.insert(path, text);
        }
    }
    if paths.is_empty() {
        return Vec::new();
    }
    let sight = util::random_hex(4).unwrap_or_default();
    paths
        .into_iter()
        .map(|(path, text)| {
            let from = match installed(w, &path) {
                true => "engine",
                false => "first",
            };
            let mut line = accepted_line(&path, text.as_deref(), from);
            line["sight"] = json!(sight);
            if let Some(to) = w.link(&path).filter(|_| !stands_for_other(text.as_deref())) {
                line["link"] = json!(to);
            }
            // A file that is no text is accepted by its hash. Its bytes are kept here, in case it has to go back.
            let _ = w.keep_bytes(&path, text.as_deref());
            (RULEFILE_ACCEPTED.to_string(), line)
        })
        .collect()
}

/// The first sight for the lines of a log that the caller holds, for the append that carries an old state folder over.
pub fn first_texts(p: &Project, events: &[Value]) -> Vec<(String, Value)> {
    let q = quick::fold(events, &super::watch::prefix_of(p));
    match super::turn::watch_of(p, &q) {
        Some(w) => first_items(&w, &q),
        None => Vec::new(),
    }
}

/// The path of a file below the folder of the installed harness.
fn in_harness<'a>(w: &Watch, path: &'a str) -> Option<&'a str> {
    path.strip_prefix(w.prefix.as_str())?
        .strip_prefix(".claude/")
}

/// Whether the file at `path` is as the installer wrote it, by the installer's own list.
fn installed(w: &Watch, path: &str) -> bool {
    let Some(name) = in_harness(w, path) else {
        return false;
    };
    let harness = w.top.join(format!("{}.claude", w.prefix));
    let list = fs::read(harness.join(crate::remote::own::INSTALL_LIST)).unwrap_or_default();
    let list: Value = serde_json::from_slice(&list).unwrap_or_default();
    let Ok(now) = util::sha256_file(&w.top.join(path)) else {
        return false;
    };
    let mut files = list["files"].as_array().into_iter().flatten();
    files.any(|f| f["path"] == name && f["sha256"] == now.as_str())
}

/// The lines for the files that the installer brought up to date: the text is the one this engine ships for the
/// path, the installer's list says that it wrote it, and the accepted text before it was a shipped one too, or the
/// path is a new one.
fn updated_items(w: &Watch, q: &Quick) -> Vec<(String, Value)> {
    changes(w, q)
        .into_iter()
        .filter(|c| q.files.get(&c.path).is_none_or(|h| h.from == "engine"))
        .filter(|c| {
            let shipped = in_harness(w, &c.path).and_then(crate::cli::harness_cmd::shipped_hash);
            shipped.is_some_and(|h| h == c.new_sha()) && installed(w, &c.path)
        })
        .map(|c| {
            let line = accepted_line(&c.path, c.new.as_deref(), "engine");
            (RULEFILE_ACCEPTED.to_string(), line)
        })
        .collect()
}

/// Accept what needs no verdict: the first sight, and an update of the harness. On a machine with the key.
pub fn settle(p: &Project) -> R<Quick> {
    settle_since(p, None)
}

/// The same at the end of a turn. `noted` is what its start found, by hash. A first sight that comes only now names
/// each file that the turn changed before it.
pub fn settle_since(p: &Project, noted: Option<&BTreeMap<String, String>>) -> R<Quick> {
    let q = quick::fresh(p)?;
    if crate::reader::is_reader(p) {
        return Ok(q);
    }
    let policy = |q: &Quick| match q.begun() {
        true => q.policy(),
        false => super::watch::advice_now(p),
    };
    let Some(w) = Watch::open(p, policy(&q).as_deref()) else {
        return Ok(q);
    };
    let due = |w: &Watch, q: &Quick| {
        let mut items = first_items(w, q);
        for (_, line) in &mut items {
            let path = line["path"].as_str().unwrap_or("");
            let sha = line["sha256"].as_str().unwrap_or("");
            let before = noted.map(|n| n.get(path).map_or("", String::as_str));
            if before.is_some_and(|b| b != sha) {
                line["changed"] = json!(true);
            }
        }
        items.extend(updated_items(w, q));
        items
    };
    if due(&w, &q).is_empty() {
        return Ok(q);
    }
    // Read again under the lock, so that two sessions do not both write a first sight.
    let _lock = Place::Workspace.lock(p)?;
    // An old state folder that is still to be carried over brings the first texts itself.
    append_many_at(p, Place::Workspace, Vec::new())?;
    let q = quick::fresh(p)?;
    let items = due(&w, &q);
    if !q.begun() {
        // From now on an edit of the configuration names no other branch.
        super::watch::keep_branch(p, None);
    }
    if !items.is_empty() {
        append_many_at(p, Place::Workspace, items)?;
    }
    quick::fresh(p)
}

/// Every proposal that lies in an own file of any intent, without a seal, whether it still waits or not.
pub fn own_proposals(p: &Project) -> Vec<Waiting> {
    own::read_all(p)
        .into_iter()
        .filter(|line| line.act == ACT)
        .map(|line| {
            let of = |k: &str| line.data[k].as_str().map(str::to_string);
            Waiting {
                path: of("path").unwrap_or_default(),
                old: of("old"),
                new: of("new"),
                why: of("why").unwrap_or_default(),
                sealed: false,
                step: Step::of(&line.data),
                overtaken: false,
                level: of("level"),
                carried: Carried::of(&line.data),
                carried_as: of("carried_as"),
                id: line.id,
                who: line.who,
            }
        })
        .collect()
}

/// Those that wait, each pair of texts once. A pair that the human closed is closed whoever proposes it.
pub fn unsealed(p: &Project, q: &Quick) -> Vec<Waiting> {
    let all = own_proposals(p);
    let shas = |w: &Waiting| (sha_of(w.old.as_deref()), sha_of(w.new.as_deref()));
    let same_step = |a: &Waiting, b: &Waiting| {
        let (x, y) = (shas(a), shas(b));
        let from = stands_for(a.carried.as_ref(), b.carried.as_ref());
        from && a.path == b.path && same((&a.step, &x.0, &x.1), (&b.step, &y.0, &y.1))
    };
    let sealed = |w: &Waiting| {
        let mut all = q.proposals.iter().filter(|x| x.path == w.path);
        let from = |x: &quick::Proposal| stands_for(x.carried.as_ref(), w.carried.as_ref());
        let (old, new) = shas(w);
        all.any(|x| from(x) && same((&x.step, &x.old_sha, &x.new_sha), (&w.step, &old, &new)))
    };
    let closed: Vec<&Waiting> = all
        .iter()
        .filter(|w| q.closed.contains_key(&w.id))
        .collect();
    let mut out: Vec<Waiting> = Vec::new();
    for w in &all {
        let new = sha_of(w.new.as_deref());
        let known = sealed(w)
            || is_done(q, &w.path, &w.step)
            || closed.iter().any(|c| same_step(c, w))
            || out.iter().any(|o| same_step(o, w))
            || q.files
                .get(&w.path)
                .is_some_and(|h| sha_of(h.text.as_deref()) == new);
        if !known {
            out.push(w.clone());
        }
    }
    out
}

/// Every open proposal.
pub fn waiting(p: &Project, q: &Quick) -> Vec<Waiting> {
    let own = own_proposals(p);
    let closed_there = |x: &quick::Proposal| {
        own.iter().any(|w| {
            let (old, new) = (sha_of(w.old.as_deref()), sha_of(w.new.as_deref()));
            q.closed.contains_key(&w.id)
                && w.path == x.path
                && stands_for(w.carried.as_ref(), x.carried.as_ref())
                && same((&w.step, &old, &new), (&x.step, &x.old_sha, &x.new_sha))
        })
    };
    let open = q.proposals.iter().filter(|x| x.open && !closed_there(x));
    let sealed = open.map(|x| Waiting {
        id: x.id.clone(),
        path: x.path.clone(),
        old: x.old.clone(),
        new: x.new.clone(),
        why: match x.why.is_empty() {
            true => q
                .why_not(&x.path, &x.old_sha, &x.new_sha)
                .unwrap_or("")
                .to_string(),
            false => x.why.clone(),
        },
        who: x.session.clone(),
        sealed: true,
        step: x.step.clone(),
        overtaken: x.overtaken,
        level: x.level.clone(),
        carried: x.carried.clone(),
        carried_as: x.carried_as.clone(),
    });
    sealed.chain(unsealed(p, q)).collect()
}

/// Write the changes down as proposals and give the id of each, in their order. A pair of texts that has a
/// proposal keeps it.
pub fn write_down(p: &Project, session: &str, changes: &[Change]) -> R<Vec<String>> {
    if crate::reader::is_reader(p) {
        return write_own(p, session, changes);
    }
    let _lock = Place::Workspace.lock(p)?;
    let q = quick::fresh(p)?;
    let mut n = next_number(&q);
    let mut ids = Vec::new();
    let mut items = Vec::new();
    for c in changes {
        let (old, new) = (c.old_sha(), c.new_sha());
        if let Some(known) = q.proposal_of(&c.path, &old, &new) {
            ids.push(known.id.clone());
            continue;
        }
        let id = format!("RP-{n}");
        n += 1;
        let mut line = payload(p, c, session);
        line["id"] = json!(id);
        if let Some(why) = q.why_not(&c.path, &old, &new) {
            line["why"] = json!(why);
        }
        items.push((RULEFILE_PROPOSED.to_string(), line));
        ids.push(id);
    }
    if !items.is_empty() {
        append_many_at(p, Place::Workspace, items)?;
        quick::fresh(p)?;
    }
    Ok(ids)
}

/// The number of the next proposal.
pub(super) fn next_number(q: &Quick) -> u64 {
    let ids = q.proposals.iter().filter_map(|x| x.id.strip_prefix("RP-"));
    ids.filter_map(|n| n.parse::<u64>().ok()).max().unwrap_or(0) + 1
}

pub(super) fn payload(p: &Project, c: &Change, session: &str) -> Value {
    let mut line = json!({"path": c.path, "old_sha256": c.old_sha(), "new_sha256": c.new_sha(),
        "session": session});
    if let Some(t) = &c.old {
        line["old"] = json!(t);
    }
    if let Some(t) = &c.new {
        line["new"] = json!(t);
    }
    if c.back != c.old {
        line["left_sha256"] = json!(sha_of(c.back.as_deref()));
    }
    if p.layout.has_intent() {
        line["intent"] = json!([p.space(), p.intent()].join("/"));
    }
    line
}

/// The same on a machine without the key: lines without a seal in the session's own file.
fn write_own(p: &Project, session: &str, changes: &[Change]) -> R<Vec<String>> {
    let q = quick::fresh(p)?;
    let there = own_proposals(p);
    let who = own::identity((!session.is_empty()).then_some(session));
    let mut ids = Vec::new();
    for c in changes {
        let sealed = q.proposal_of(&c.path, &c.old_sha(), &c.new_sha());
        let known = sealed.map(|x| x.id.clone()).or_else(|| {
            let same = |w: &&Waiting| w.path == c.path && w.old == c.old && w.new == c.new;
            there.iter().find(same).map(|w| w.id.clone())
        });
        ids.push(match known {
            Some(id) => id,
            None => own::write(p, &who, ACT, payload(p, c, session))?,
        });
    }
    Ok(ids)
}

/// Keep the changes as proposals and put the other text of each back. A file that could not be written, or that was
/// edited meanwhile, stays as it is, and the checklist says so.
pub fn keep_and_put_back(
    p: &Project,
    w: &Watch,
    q: &Quick,
    session: &str,
    changes: &[Change],
    section: Option<&str>,
) -> R<Vec<Kept>> {
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let mut due = Vec::new();
    for c in changes {
        w.keep_bytes(&c.path, c.new.as_deref())?;
        due.push(Due {
            path: c.path.clone(),
            expect: c.new_sha(),
            text: c.back.clone(),
            section: section.map(str::to_string),
            link: q.files.get(&c.path).and_then(|h| h.link.clone()),
        });
    }
    note_due(p, &due);
    let ids = write_down(p, session, changes).inspect_err(|_| {
        let _ = fs::remove_file(due_file(p));
    })?;
    #[cfg(feature = "test_seam")]
    if std::env::var_os("BF_TEST_STOP_BEFORE_PUT_BACK").is_some() {
        std::process::exit(0);
    }
    let kept: Vec<Kept> = changes
        .iter()
        .zip(ids)
        .zip(&due)
        .map(|((c, id), d)| Kept {
            change: c.clone(),
            id,
            back: write_due(w, d),
        })
        .collect();
    let _ = fs::remove_file(due_file(p));
    let stuck: Vec<&Change> = kept.iter().filter(|k| !k.back).map(|k| &k.change).collect();
    super::turn::note_stuck(p, &stuck);
    Ok(kept)
}

fn note_due(p: &Project, due: &[Due]) {
    if let Ok(text) = serde_json::to_vec(due) {
        let _ = util::atomic_write(&due_file(p), &text);
    }
}

/// Write one file, while it still holds what was read: an edit made meanwhile is another change.
fn write_due(w: &Watch, d: &Due) -> bool {
    let (section, link) = (d.section.as_deref(), d.link.as_deref());
    sha_of(w.seen(&d.path, link).as_deref()) == d.expect
        && w.write(&d.path, d.text.as_deref(), section, link).is_ok()
        && w.seen(&d.path, link) == d.text
}

/// Put an accepted text into its file, while the file still holds the accepted text from before, `old`.
pub fn put_in(
    p: &Project,
    w: &Watch,
    q: &Quick,
    path: &str,
    old: &str,
    text: Option<&str>,
) -> bool {
    let now = state(w, q, path);
    if now.as_deref() == text {
        return true;
    }
    if sha_of(now.as_deref()) != old {
        return false;
    }
    let due = Due {
        path: path.to_string(),
        expect: old.to_string(),
        text: text.map(str::to_string),
        section: None,
        link: q.files.get(path).and_then(|h| h.link.clone()),
    };
    note_due(p, std::slice::from_ref(&due));
    let done = write_due(w, &due);
    let _ = fs::remove_file(due_file(p));
    done
}

/// Finish what a stopped process left: a text that was written down goes back into its file.
pub fn finish(p: &Project, w: &Watch, q: &Quick) {
    let file = due_file(p);
    let Ok(text) = fs::read(&file) else {
        return;
    };
    let due: Vec<Due> = serde_json::from_slice(&text).unwrap_or_default();
    let there = own_proposals(p);
    for d in due {
        let accepted = q.files.get(&d.path).is_some_and(|h| h.text == d.text);
        // The note counts only where the text it takes out is kept, or the one it brings is accepted.
        let kept = q
            .proposals
            .iter()
            .any(|x| x.path == d.path && x.new_sha == d.expect)
            || there
                .iter()
                .any(|x| x.path == d.path && sha_of(x.new.as_deref()) == d.expect);
        if accepted || kept {
            write_due(w, &d);
        }
    }
    let _ = fs::remove_file(file);
}
