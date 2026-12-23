//! `bf sync`: commit the factory's own files on the state branch, fetch, put the local commits on top of
//! the remote's, push. It stops at the first step that cannot be done, with a "no" to its own act. It never
//! makes a merge commit, never uses the stash and never resolves a conflict in a text file. A log only
//! grows, and a machine without the project's key commits none. A log with new lines on both sides is joined
//! ([`super::join`]). With the key a sync also takes in the waiting branches it finds, and where the remote takes no
//! push to the state branch, the commits go to this machine's own ([`super::waiting`]).

use super::compare::{any_remote, config_ignored, ignored, over, uncommitted};
use super::join::{self, lines, Pair, Stop};
use super::notice;
use super::own::{Kind, Own};
use super::waiting::{self, Branch};
use super::{copy_first, sessions, shown_dir, shown_name, taken, Factory, Upstream};
use crate::around::hooktable;
use crate::events::{self, Head, Place};
use crate::flow::decide::{decide, Content, Input, JudgeMode};
use crate::flowcmd::events::decode_with;
use crate::gitx::{self, How, Out};
use crate::lock::guards::{self, Held, SyncHold};
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::rulefiles::carry;
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(super) mod beside;
use beside::Beside;

/// How often a push refused because the remote moved is tried again.
const RETRIES: u32 = 1;

/// The working copy a sync rebases in, below git's own folder.
const REBASE_COPY: &str = "bf-sync";

/// How a sync is asked for.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    /// Go straight to this machine's waiting branch.
    pub waiting: bool,
    /// The remote's commit that the last "no" for a conflict named: the files that this "no" listed are taken as they
    /// stand here, as long as the remote still has the texts it had there.
    pub solved: Option<String>,
}

/// A log that this machine may not commit, with the command that puts the file back, and how many of its lines no commit
/// here holds: the command throws those away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub path: String,
    pub restore: String,
    pub own: usize,
}

/// What a sync did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub remote: String,
    pub branch: String,
    /// The commit the branch ends on, short.
    pub commit: String,
    /// The state branch was named by this sync.
    pub named: bool,
    /// What went to the remote and what came from it, by kind: files, and for a log its new lines.
    pub went: BTreeMap<Kind, usize>,
    pub came: BTreeMap<Kind, usize>,
    /// The rule files that came.
    pub rules_came: Vec<String>,
    /// The rule files left out because no line accepts their text.
    pub rules_held: Vec<String>,
    /// The held rule file of which the part that needs no verdict went.
    pub rules_part: Option<String>,
    /// The rule files that came with a text no line accepts: it waits as a proposal, and the accepted one is back.
    pub rules_back: Vec<String>,
    /// The rule files whose accepted text went back, because the human closed the change to it with a later word.
    pub rules_closed: Vec<String>,
    /// The logs a machine without the key left out, each with the command that puts it back.
    pub left_out: Vec<LeftOut>,
    /// The factory's own files that git is told to ignore, so that they stay here.
    pub ignored: Vec<String>,
    /// The first push from this machine to this remote.
    pub first_push: bool,
    /// The logs whose lines here went after lines of the remote.
    pub joined: Vec<Joined>,
    /// The waiting branches taken in, each with why it was not deleted, if so.
    pub taken: Vec<(String, Option<String>)>,
    /// The waiting branches left as they are, each with why.
    pub skipped: Vec<(String, String)>,
    /// The waiting branches a machine without the key found.
    pub known: Vec<String>,
    /// The logs whose last line was never finished and was taken away.
    pub unfinished: Vec<String>,
    /// The files that both sides changed and that were taken as they stand here.
    pub solved: Vec<String>,
    /// The branch checked out, or the words for none, when only the lines of the logs went from there to the state branch.
    pub beside: Option<String>,
    /// The other files of the factory that were changed there and differ from the state branch.
    pub stays: Vec<String>,
    /// The commits went to this machine's waiting branch and not to the state branch.
    pub waits: Option<Waits>,
}

/// What a join did to one log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub log: String,
    /// How many lines got a new number.
    pub lines: usize,
    /// The ids that changed: the old one and the new one.
    pub ids: Vec<(String, String)>,
    /// The verifications that count no more, and the final gate that has to be opened again.
    pub verifications: Vec<u64>,
    pub gate: Option<String>,
    /// The sessions of the human's messages, when there are two or more.
    pub sessions: Vec<String>,
}

/// The waiting branch the commits went to, and git's reason when the state branch did not take them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    /// What this machine had waiting there from an earlier sync and these commits do not hold: the files, and the commit
    /// that holds them here.
    pub replaced: Vec<String>,
    pub was: String,
    pub branch: String,
    pub why: Option<String>,
}

/// A "no" whose steps hold a list, which the strings cannot hold.
fn refuse_listing(stem: &str, values: &[(&str, &str)], list: &[String]) -> Fail {
    let part = |p: &str| t(&format!("{stem}.{p}"), values);
    let mut steps: Vec<String> = list.to_vec();
    steps.push(part("step"));
    refuse_owned(part("refused"), part("because"), steps, part("worked_when"))
}

/// Whether `a` is the beginning of `b`.
fn begins(a: &[&str], b: &[&str]) -> bool {
    b.len() >= a.len() && b[..a.len()] == *a
}

/// The sequence number of a line, or its place when it names none.
fn seq_of(line: Option<&&str>, place: usize) -> String {
    line.and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .and_then(|v| v["seq"].as_u64())
        .unwrap_or(place as u64 + 1)
        .to_string()
}

/// The "no" for two logs that each hold lines the other lacks. `command` shows the difference.
fn parted(path: &str, here: &[&str], there: &[&str], command: &str) -> Fail {
    let at = here.iter().zip(there).take_while(|(a, b)| a == b).count();
    from_key(
        "sync.refuse.log_parted",
        &[
            ("path", path),
            ("command", command),
            ("here", &seq_of(here.get(at), at)),
            ("there", &seq_of(there.get(at), at)),
        ],
    )
}

/// The log a path of the repository is, with the project opened on its intent. None for any other file.
pub(super) fn log_at(f: &Factory, path: &str) -> Option<(Project, Place)> {
    let rel = path.strip_prefix(&f.prefix)?;
    let parts: Vec<&str> = rel.split('/').collect();
    let on = |space: &str, intent: &str| f.p.clone().with_intent(space, intent).ok();
    match parts.as_slice() {
        ["factory", "spaces", "log", "events.jsonl"] => Some((f.p.clone(), Place::Workspace)),
        ["factory", "spaces", space, "intents", intent, "log", "events.jsonl"] => {
            Some((on(space, intent)?, Place::Intent))
        }
        ["factory", "log", "events.jsonl"] => {
            let p = on(layout::DEFAULT_SPACE, layout::FIRST_INTENT)?;
            Some((p, Place::Intent))
        }
        _ => None,
    }
}

/// Whether a text is the log of a run of the old flow, or holds a part that was closed and put away. Such a log is
/// history: its numbers are not moved.
fn is_history(place: Place, all: &[&str]) -> bool {
    let kind = |l: &str| {
        let v: serde_json::Value = serde_json::from_str(l).unwrap_or_default();
        v["kind"].as_str().unwrap_or("").to_string()
    };
    match place {
        Place::Workspace => false,
        Place::Intent => all.first().is_some_and(|l| kind(l) != events::INTENT_BEGUN),
    }
}

/// The logs that a join wrote anew, by their path in the repository.
type Rewritten = BTreeMap<String, join::Log>;

/// Local commits put on top of others, as a commit that nothing points at yet.
struct Onto {
    aim: String,
    logs: Rewritten,
    solved: BTreeSet<String>,
}

/// What the last "no" for a conflict listed, kept in the state folder: the remote's commit and the files.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Listed {
    tip: String,
    files: Vec<String>,
}

impl Listed {
    fn file(p: &Project) -> PathBuf {
        p.state_dir().join("sync-conflict.json")
    }

    fn read(p: &Project) -> Option<Listed> {
        serde_json::from_str(&fs::read_to_string(Listed::file(p)).ok()?).ok()
    }

    fn write(&self, p: &Project) -> R<()> {
        fs::create_dir_all(p.state_dir())?;
        util::atomic_write(&Listed::file(p), serde_json::to_string(self)?.as_bytes())?;
        Ok(())
    }
}

struct Run<'a, 'c> {
    f: Factory<'a>,
    /// The lock of this sync.
    one: Option<Held<'c, SyncHold>>,
    own: Own,
    key: bool,
    up: Upstream,
    report: Report,
    ask: Ask,
    /// The commits that were the head here since the sync began: what they hold is this machine's own.
    heads: Vec<String>,
}

impl Run<'_, '_> {
    fn command(&self, words: &str) -> String {
        format!("git -C {} {words}", shown_dir(&self.f.top))
    }

    fn restore(&self, path: &str) -> R<String> {
        let held = self.f.blob("HEAD", path)?.is_some();
        let words = if held {
            "restore --source=HEAD --staged --worktree --"
        } else {
            "clean -f --"
        };
        Ok(self.command(&format!("{words} {}", shown_dir(path.as_ref()))))
    }

    /// How many lines of the log here the commit lacks.
    fn only_here(&self, path: &str, commit: &str) -> R<usize> {
        let here = fs::read(self.f.top.join(path)).unwrap_or_default();
        let here = String::from_utf8_lossy(&here).into_owned();
        let known = self.f.blob(commit, path)?;
        let known: BTreeSet<&str> = lines(known.as_deref()).into_iter().collect();
        let own = lines(Some(&here));
        Ok(own.iter().filter(|l| !known.contains(*l)).count())
    }

    /// The "no" for a changed log on a machine without the key. `back` takes the change out. When the file holds lines that
    /// `commit` lacks, `whole` does it, behind a copy of the file, and the key is the way that loses nothing.
    fn log_keyless(&self, path: &str, commit: &str, back: &str, whole: &str) -> R<Fail> {
        let own = self.only_here(path, commit)?;
        if own == 0 {
            let of = [("path", path), ("command", back)];
            return Ok(from_key("sync.refuse.log_keyless", &of));
        }
        let (keep, copy) = copy_first(&self.f, path)?;
        Ok(from_key(
            "sync.refuse.log_keyless_only_here",
            &[
                ("path", path),
                ("n", &own.to_string()),
                ("copy", &copy),
                ("command", &format!("{keep} && {whole}")),
            ],
        ))
    }

    /// The logs among the changes that may not be committed: none may on a machine without the key, and
    /// with the key only one that grew from the last commit. The remote's is looked at after the fetch, when
    /// it is known as it is now (`guard_fetched`).
    fn guard_logs(&mut self, changes: &mut BTreeMap<String, Kind>) -> R<()> {
        let logs: Vec<String> = changes
            .iter()
            .filter(|(_, k)| **k == Kind::Log)
            .map(|(p, _)| p.clone())
            .collect();
        for path in logs {
            if !self.key {
                changes.remove(&path);
                let restore = self.restore(&path)?;
                let own = self.only_here(&path, "HEAD")?;
                self.report.left_out.push(LeftOut { path, restore, own });
                continue;
            }
            // Bytes that are no text must not hide which line holds them.
            let here_text = fs::read(self.f.top.join(&path)).ok();
            let here_text = here_text.map(|b| String::from_utf8_lossy(&b).into_owned());
            let head_text = self.f.blob("HEAD", &path)?;
            let tip = self.f.blob(&self.up.tracking, &path)?;
            let (was, now) = (head_text.as_deref(), here_text.as_deref());
            if !begins(&lines(was), &lines(now))
                && !self.came_back(&path, was, tip.as_deref(), now)
                && !taken::here(&self.f, &path, head_text.as_deref(), here_text.as_deref())?
            {
                // The log was mended after a line with a bad seal went into a commit: that commit is in the way.
                let tip = self.f.commit_of(&self.up.tracking)?;
                if let Some(base) = self.unsent_from(tip.as_deref())? {
                    self.guard_committed(&base, &path)?;
                }
                return Err(self.log_cut(&path));
            }
            let text = here_text.as_deref().unwrap_or("");
            let all: Vec<&str> = text.lines().collect();
            let old = head_text.is_none()
                && log_at(&self.f, &path).is_some_and(|(_, place)| is_history(place, &all));
            // What a commit holds already was odd before, and it stops nobody.
            let was_odd = self
                .f
                .blob_whole(&format!("HEAD:{path}"))?
                .is_some_and(|text| join::odd_end(&text).is_some());
            if !old && !was_odd {
                // git may write the breaks of another system into the files here, and store plain ones.
                let stored = match text.contains("\r\n") {
                    true => self.stored(&path)?,
                    false => None,
                };
                self.guard_ends(&path, stored.as_deref().unwrap_or(text))?;
            }
            // Before the commit, so that the log can still be mended without touching a commit.
            if let Some(seq) = self.bad_new(&path, head_text.as_deref(), here_text.as_deref()) {
                return Err(from_key(
                    "join.refuse.seal_here",
                    &[("path", &path), ("seq", &seq.to_string())],
                ));
            }
        }
        Ok(())
    }

    /// Whether the log at `path` came back at the remote in its joined form while `base` holds the older one. `there` is the
    /// remote's text and `here` the one on this side. Every line of all three has a good seal, and each is known by its
    /// first one. The remote's holds all of `base` in its order. So does the one here, and all that only it has stands behind
    /// everything that both have: put after the remote's lines, each line still comes after those that it knew.
    fn came_back(
        &self,
        path: &str,
        base: Option<&str>,
        there: Option<&str>,
        here: Option<&str>,
    ) -> bool {
        let Some(((p, place), key)) = log_at(&self.f, path).zip(self.f.p.read_key()) else {
            return false;
        };
        let read = |text: Option<&str>| -> Option<Vec<String>> {
            let all = lines(text);
            if all.is_empty()
                || is_history(place, &all)
                || join::bad_seal(&key, place.seal_name(&p).as_deref(), &all, 0).is_some()
            {
                return None;
            }
            let first = |l: &&str| {
                let e: serde_json::Value = serde_json::from_str(l).ok()?;
                let seal = e[events::FIRST_SEAL].as_str().or(e["h"].as_str())?;
                Some(seal.to_string())
            };
            let seals: Vec<String> = all.iter().filter_map(first).collect();
            let each: BTreeSet<&String> = seals.iter().collect();
            (each.len() == all.len()).then_some(seals)
        };
        let (Some(base), Some(there), Some(here)) = (read(base), read(there), read(here)) else {
            return false;
        };
        let in_order = |some: &[String], all: &[String]| {
            let mut rest = all.iter();
            some.iter().all(|seal| rest.any(|one| one == seal))
        };
        let both = here.iter().take_while(|seal| there.contains(seal)).count();
        let (both, own) = here.split_at(both);
        in_order(&base, &there)
            && in_order(&base, &here)
            && in_order(both, &there)
            && !own.iter().any(|seal| there.contains(seal))
    }

    /// The "no" for a log here that no longer begins with what it held.
    fn log_cut(&self, path: &str) -> Fail {
        let words = format!("diff HEAD -- {}", shown_dir(path.as_ref()));
        let of = [("path", path), ("command", &self.command(&words))];
        from_key("sync.refuse.log_cut", &of)
    }

    /// The text that a commit would hold of the file at `path`.
    fn stored(&self, path: &str) -> R<Option<String>> {
        let blob = self.f.must(&["hash-object", "-w", "--", path])?;
        self.f.blob_whole(&blob)
    }

    /// The "no" for a log here with a line that does not end with one plain line break.
    fn guard_ends(&self, path: &str, text: &str) -> R<()> {
        let Some(line) = join::odd_end(text) else {
            return Ok(());
        };
        Err(from_key(
            "join.refuse.line_end",
            &[("path", path), ("line", &line.to_string())],
        ))
    }

    /// The first line that does not end as it should in the log at `path` of a commit, when the log of `base` had no
    /// such line. The engine would not read what stands after the last line break.
    fn odd_since(&self, base: &str, commit: &str, path: &str) -> R<Option<u64>> {
        let odd = |of: &str| -> R<Option<u64>> {
            let text = self
                .f
                .blob_whole(&format!("{of}:{path}"))?
                .unwrap_or_default();
            let all: Vec<&str> = text.lines().collect();
            let old = log_at(&self.f, path).is_some_and(|(_, place)| is_history(place, &all));
            Ok(join::odd_end(&text).filter(|_| !old))
        };
        match odd(commit)? {
            Some(line) if odd(base)?.is_none() => Ok(Some(line)),
            _ => Ok(None),
        }
    }

    /// Where the commits begin that `tip` of the remote does not have: the empty tree when the remote holds nothing, and
    /// none when the two have nothing in common.
    fn unsent_from(&self, tip: Option<&str>) -> R<Option<String>> {
        let Some(tip) = tip else {
            return self.empty().map(Some);
        };
        let o = self.f.git(&["merge-base", tip, "HEAD"])?;
        Ok(o.ok.then(|| o.stdout.trim().to_string()))
    }

    /// The tree with nothing in it.
    fn empty(&self) -> R<String> {
        self.f.must(&["hash-object", "-t", "tree", "/dev/null"])
    }

    /// Take the end of a log away that a killed process never finished: the bytes after the last line break, as the next
    /// append would. The report names each such log. A line that this machine's head counts was finished once, so it
    /// is not dropped: the sync stops. The locks of the logs are held. Whether anything was taken away.
    fn drop_unfinished(&mut self, changes: &BTreeMap<String, Kind>) -> R<bool> {
        let mut dropped = false;
        for (path, _) in changes.iter().filter(|(_, kind)| **kind == Kind::Log) {
            let file = self.f.top.join(path);
            let Ok(bytes) = fs::read(&file) else {
                continue;
            };
            let whole = bytes
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(0, |at| at + 1);
            let text = String::from_utf8_lossy(&bytes[..whole]);
            let last = text
                .lines()
                .rfind(|l| !l.trim().is_empty())
                .map(serde_json::from_str::<serde_json::Value>);
            // Lines that a commit holds are gone: that has a "no" of its own.
            let held = self.f.blob("HEAD", path)?;
            let tip = self.f.blob(&self.up.tracking, path)?;
            if !begins(&lines(held.as_deref()), &lines(Some(&text)))
                && !self.came_back(path, held.as_deref(), tip.as_deref(), Some(&text))
                && !taken::here(&self.f, path, held.as_deref(), Some(&text))?
            {
                continue;
            }
            // A whole line that lost only its line break is no line that was never finished.
            if whole < bytes.len()
                && serde_json::from_slice::<serde_json::Value>(&bytes[whole..]).is_ok()
            {
                continue;
            }
            // A last finished line that does not read is looked at with the seals.
            let count = match last {
                Some(Err(_)) => continue,
                Some(Ok(line)) => line["seq"].as_u64().unwrap_or(0),
                None => 0,
            };
            let head = log_at(&self.f, path).and_then(|(p, place)| events::read_head_at(&p, place));
            if head.is_some_and(|h| h.count > count) {
                return Err(from_key(
                    "join.refuse.seal_here",
                    &[("path", path), ("seq", &(count + 1).to_string())],
                ));
            }
            if whole < bytes.len() {
                fs::OpenOptions::new()
                    .write(true)
                    .open(&file)?
                    .set_len(whole as u64)?;
                self.report.unfinished.push(path.clone());
                dropped = true;
            }
        }
        Ok(dropped)
    }

    /// Commit under the locks of every log, so that no line goes along that names a line of another log that does not.
    fn commit_first(&mut self) -> R<()> {
        if !self.key {
            return self.commit_own();
        }
        self.with_every_log(|run| run.commit_own())
    }

    /// Hold the lock of every log while `act` runs. No session may append to a log then: a line written in between
    /// would stand in the way of the files that come.
    fn with_every_log<T>(&mut self, act: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        // The guard borrows the lock of the sync, which nothing else of the run asks while it lives.
        let mut one = self.one.take().expect("the lock of the sync is held");
        let what = t("sync.lock.what", &[]);
        let done = one.every_log(&what).and_then(|_logs| act(self));
        self.one = Some(one);
        done
    }

    /// Commit the factory's own files as they are now, but the logs that may not be.
    fn commit_own(&mut self) -> R<()> {
        self.report.left_out.clear();
        let mut changes = uncommitted(&self.f, &self.own)?;
        if self.key && self.drop_unfinished(&changes)? {
            changes = uncommitted(&self.f, &self.own)?;
        }
        self.guard_logs(&mut changes)?;
        let theirs = self.solved_for_theirs()?;
        self.report.rules_held = carry::held(self.f.p, changes.keys())?;
        self.report.rules_held.retain(|path| !theirs.contains(path));
        changes.retain(|path, _| !self.report.rules_held.contains(path));
        let paths: Vec<String> = changes.into_keys().collect();
        self.commit(&paths)?;
        self.commit_part()
    }

    /// Commit the part of a held rule file that needs no verdict. The file itself stays as it is.
    fn commit_part(&mut self) -> R<()> {
        let Some((path, text)) = carry::part(self.f.p)? else {
            return Ok(());
        };
        let Some(head) = self.f.commit_of("HEAD")? else {
            return Ok(());
        };
        let at = std::env::temp_dir().join(format!("bf-sync-{}", util::random_hex(8)?));
        fs::create_dir(&at)?;
        // What somebody staged of the file stays staged.
        let staged = self.staged(std::slice::from_ref(&path))?;
        let done = self.commit_text(&at, &head, &path, &text);
        let _ = fs::remove_dir_all(&at);
        if done? {
            self.stage(staged)?;
            self.report.rules_part = Some(path);
        }
        Ok(())
    }

    /// Put a commit on `head` in which the file at `path` holds `text`, and nothing else is new. `at` is a folder for
    /// this alone. Gives whether there was something to commit.
    fn commit_text(&self, at: &Path, head: &str, path: &str, text: &str) -> R<bool> {
        let (file, index) = (at.join("text"), at.join("index"));
        fs::write(&file, text)?;
        let blob = ["hash-object", "-w", "--path", path, &file.to_string_lossy()].map(String::from);
        let blob = self.f.must(&blob.each_ref().map(String::as_str))?;
        let held = self
            .f
            .must(&["--literal-pathspecs", "ls-tree", head, "--", path])?;
        let mode = held.split(' ').next().filter(|m| m.starts_with("100"));
        let entry = format!("{},{blob},{path}", mode.unwrap_or("100644"));
        let add = ["update-index", "--add", "--cacheinfo", &entry];
        let own = |args: &[&str]| -> R<String> {
            let o = gitx::run_at_index(&self.f.top, &index, args)?;
            match o.ok {
                true => Ok(o.stdout),
                false => Err(crate::refusal::err(t(
                    "sync.git_failed",
                    &[("args", &args.join(" ")), ("why", &o.stderr)],
                ))),
            }
        };
        own(&["read-tree", head])?;
        own(&add)?;
        let tree = own(&["write-tree"])?;
        if tree == self.f.must(&["rev-parse", &format!("{head}^{{tree}}")])? {
            return Ok(false);
        }
        let message = t("sync.commit.message", &[]);
        let new = self
            .f
            .must(&["commit-tree", &tree, "-p", head, "-m", &message])?;
        // The note in the history of the head says that it was made here, as for any commit (`carry::came_by_git`).
        // A commit that somebody made meanwhile is not taken off the branch: git refuses then.
        self.f.must(&[
            "update-ref",
            "-m",
            &["commit", &message].join(": "),
            "HEAD",
            &new,
            head,
        ])?;
        self.f.must(&add)?;
        Ok(true)
    }

    /// Commit exactly these paths. Whatever else is changed or staged stays as it is.
    fn commit(&self, paths: &[String]) -> R<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let list = std::env::temp_dir().join(format!("bf-sync-{}", util::random_hex(8)?));
        let done = self.commit_from(&list, paths);
        let _ = fs::remove_file(&list);
        done
    }

    fn commit_from(&self, list: &PathBuf, paths: &[String]) -> R<()> {
        let from = format!("--pathspec-from-file={}", list.display());
        let write = |paths: &[&String]| -> R<()> {
            let text: String = paths.iter().map(|p| format!("{p}\0")).collect();
            fs::write(list, text)?;
            Ok(())
        };
        let index = self
            .f
            .list(&over(&["ls-files", "-z", "--cached"], &self.own.roots()))?;
        // A path already taken out of the index and gone from disk has nothing to add.
        let present: Vec<&String> = paths
            .iter()
            .filter(|p| index.contains(p) || self.f.top.join(p).symlink_metadata().is_ok())
            .collect();
        let pathspec = ["--literal-pathspecs", "add", "-A"];
        if !present.is_empty() {
            write(&present)?;
            let mut args = pathspec.to_vec();
            args.extend([from.as_str(), "--pathspec-file-nul"]);
            self.f.must(&args)?;
        }
        let all: Vec<&String> = paths.iter().collect();
        write(&all)?;
        let message = t("sync.commit.message", &[]);
        self.f.must(&[
            "--literal-pathspecs",
            "commit",
            "--quiet",
            "--no-verify",
            "--only",
            "-m",
            &message,
            &from,
            "--pathspec-file-nul",
        ])?;
        Ok(())
    }

    /// What the remote holds of the state branch and of the waiting ones, asked of the remote.
    fn listing(&self) -> R<Out> {
        let waiting = waiting::pattern(&self.up);
        self.f
            .git_remote(&["ls-remote", &self.up.remote, &self.up.merge, &waiting])
    }

    /// The remote's branch as it is now: fetched, or `None` when the remote holds no such branch. The waiting
    /// branches come along.
    fn fetch(&self) -> R<Option<String>> {
        let refuse = |why: &str| {
            from_key(
                "sync.refuse.fetch",
                &[("remote", &self.up.remote), ("why", why)],
            )
        };
        let seen = self.listing()?;
        if !seen.ok {
            return Err(refuse(&seen.stderr));
        }
        let refs = waiting::refs(&seen.stdout);
        let Some(_) = refs.get(&self.up.merge) else {
            return Ok(None);
        };
        let spec = format!("+{}:{}", self.up.merge, self.up.tracking);
        let mut args = vec!["fetch", "--quiet", &self.up.remote, &spec];
        let waiting = waiting::refspec(&self.up);
        let any = refs.len() > 1 || !waiting::known(&self.f, &self.up)?.is_empty();
        if any {
            args.insert(2, "--prune");
            args.push(&waiting);
        }
        let got = self.f.git_remote(&args)?;
        if !got.ok {
            return Err(refuse(&got.stderr));
        }
        self.f.commit_of(&self.up.tracking)
    }

    /// The files two commits differ in.
    fn between(&self, a: &str, b: &str) -> R<Vec<String>> {
        self.f
            .list(&["diff", "--name-only", "-z", "--no-renames", a, b])
    }

    /// Count what changed from `a` to `b` by kind: a file once, a log by the lines it gained.
    fn count(&self, a: &str, b: &str) -> R<BTreeMap<Kind, usize>> {
        let mut out = BTreeMap::new();
        let rows = self
            .f
            .list(&["diff", "--numstat", "-z", "--no-renames", a, b])?;
        for row in rows {
            let mut cols = row.splitn(3, '\t');
            let (Some(added), _, Some(path)) = (cols.next(), cols.next(), cols.next()) else {
                continue;
            };
            let kind = self.own.kind(path).unwrap_or(Kind::Other);
            let n = match kind {
                Kind::Log => added.parse().unwrap_or(0),
                _ => 1,
            };
            if n > 0 {
                *out.entry(kind).or_insert(0) += n;
            }
        }
        Ok(out)
    }

    /// The "no" for a new line of the remote that this project's key did not seal. A machine without the key cannot
    /// tell.
    fn guard_seals(&self, base: &str, tip: &str, path: &str) -> R<()> {
        let (was, now) = (self.f.blob(base, path)?, self.f.blob(tip, path)?);
        let (key, seq) = match self.bad_new(path, was.as_deref(), now.as_deref()) {
            Some(seq) => ("join.refuse.seal_there", seq),
            None => match self.odd_since(base, tip, path)? {
                Some(line) => ("join.refuse.line_end_there", line),
                None => return Ok(()),
            },
        };
        let file = shown_dir(path.as_ref());
        let command = self.command(&format!("diff {base} {tip} -- {file}"));
        Err(from_key(
            key,
            &[
                ("path", path),
                ("seq", &seq.to_string()),
                ("remote", &self.up.remote),
                ("command", &command),
            ],
        ))
    }

    /// The number of the first line of the log at `path` that is new in `now` and that this project's key did not
    /// seal. A machine without the key cannot tell, and a run of the old flow that comes as a whole is history.
    fn bad_new(&self, path: &str, was: Option<&str>, now: Option<&str>) -> Option<u64> {
        let ((p, place), key) = (log_at(&self.f, path)?, self.f.p.read_key()?);
        // Every line counts here, a last one that does not parse too.
        // When the human took the log, each of its lines was sealed anew.
        let from = match taken::any(&self.f, path, was, now) {
            true => 0,
            false => lines(was).len(),
        };
        let now: Vec<&str> = now.unwrap_or("").lines().collect();
        let now: Vec<&str> = now.into_iter().filter(|l| !l.trim().is_empty()).collect();
        if from == 0 && is_history(place, &now) {
            return None;
        }
        join::bad_seal(&key, place.seal_name(&p).as_deref(), &now, from)
    }

    /// The "no" for a new line in a commit made here that this project's key did not seal: it does not travel.
    fn guard_new(&self, base: &str) -> R<()> {
        for path in self.between(base, "HEAD")? {
            if self.own.kind(&path) == Some(Kind::Log) {
                self.guard_committed(base, &path)?;
                // Put right in the file, it is right in the next commit.
                if self.odd_since(base, "HEAD", &path)?.is_some() {
                    let text = self.f.blob_whole(&format!("HEAD:{path}"))?;
                    self.guard_ends(&path, &text.unwrap_or_default())?;
                }
            }
        }
        Ok(())
    }

    /// The "no" for a log that the human took here, when a commit that would be pushed holds lines of the older one that
    /// no taking names. Once the remote has that commit, each new machine misses those lines in the log.
    fn guard_between(&self, base: &str, path: &str) -> R<()> {
        let now = self.f.blob("HEAD", path)?;
        let sent = self.f.commit_of(base)?;
        let range = match &sent {
            Some(base) => format!("{base}..HEAD"),
            None => "HEAD".to_string(),
        };
        let made = ["--literal-pathspecs", "rev-list", &range, "--", path];
        for commit in self.f.must(&made)?.lines() {
            let held = self.f.blob(commit, path)?;
            if !taken::any(&self.f, path, held.as_deref(), now.as_deref())
                || taken::since(&self.f, path, held.as_deref(), now.as_deref())?
            {
                continue;
            }
            let command = match &sent {
                Some(base) => self.command(&format!("reset {base}")),
                None => [self.command("update-ref -d HEAD"), self.command("reset")].join(" && "),
            };
            let list = self
                .f
                .must(&["log", "--reverse", "--format=%h %s", &range])?;
            return Err(from_key(
                "sync.refuse.log_between",
                &[
                    ("path", path),
                    ("commit", commit.get(..10).unwrap_or(commit)),
                    ("command", &command),
                    ("commits", &list.lines().collect::<Vec<_>>().join("; ")),
                ],
            ));
        }
        Ok(())
    }

    /// The "no" of [`Run::guard_new`] for one log. It names the command that takes the commits since then back, or none of
    /// it helps.
    fn guard_committed(&self, base: &str, path: &str) -> R<()> {
        let was = self.f.blob(base, path)?;
        let bad = |commit: &str| -> R<Option<u64>> {
            let now = self.f.blob(commit, path)?;
            Ok(self.bad_new(path, was.as_deref(), now.as_deref()))
        };
        let Some(seq) = bad("HEAD")? else {
            return Ok(());
        };
        let seq = seq.to_string();
        let range = match self.f.commit_of(base)? {
            Some(base) => format!("{base}..HEAD"),
            None => "HEAD".to_string(),
        };
        // The commit before the first one that holds such a line.
        let made = [
            "--literal-pathspecs",
            "rev-list",
            "--reverse",
            &range,
            "--",
            path,
        ];
        let mut first = None;
        for commit in self.f.must(&made)?.lines() {
            if bad(commit)?.is_some() {
                first = Some(commit.to_string());
                break;
            }
        }
        let first = first.unwrap_or_else(|| "HEAD".to_string());
        // The index goes back too, so that the line is not in the next commit again.
        let (command, since) = match self.f.commit_of(&format!("{first}^"))? {
            Some(before) => (
                self.command(&format!("reset {before}")),
                format!("{before}..HEAD"),
            ),
            None => (
                [self.command("update-ref -d HEAD"), self.command("reset")].join(" && "),
                "HEAD".to_string(),
            ),
        };
        // After a merge made by hand the remote's own commits are among them. Nobody has to
        // write those again, but the files they brought are left over, as the steps say.
        let mut list = vec!["log", "--reverse", "--format=%h %s", &since];
        let theirs = format!("^{base}");
        if self.f.commit_of(base)?.is_some() {
            list.push(&theirs);
        }
        let commits = self.f.must(&list)?;
        let commits = commits.lines().collect::<Vec<_>>().join("; ");
        Err(from_key(
            "join.refuse.seal_committed",
            &[
                ("path", path),
                ("seq", &seq),
                ("command", &command),
                ("commits", &commits),
            ],
        ))
    }

    /// Check the logs of the two lines of commits before anything is moved or sent.
    fn guard_fetched(&self, base: &str, head: &str, tip: &str) -> R<()> {
        let logs = |paths: Vec<String>| -> Vec<String> {
            paths
                .into_iter()
                .filter(|p| self.own.kind(p) == Some(Kind::Log))
                .collect()
        };
        let ours = logs(self.between(base, head)?);
        let theirs = logs(self.between(base, tip)?);
        // A log the remote cut or edited is stopped on every machine, whoever changed it here.
        for path in &theirs {
            let at_base = self.f.blob(base, path)?;
            let at_tip = self.f.blob(tip, path)?;
            // The log that the human took here goes in its place.
            if self.key && ours.contains(path) {
                let at_head = self.f.blob(head, path)?;
                if taken::since(&self.f, path, at_tip.as_deref(), at_head.as_deref())? {
                    continue;
                }
            }
            let (was, now) = (at_base.as_deref(), at_tip.as_deref());
            if !begins(&lines(was), &lines(now))
                && !self.came_back(path, was, now, self.f.blob(head, path)?.as_deref())
                && !taken::since(&self.f, path, at_base.as_deref(), at_tip.as_deref())?
            {
                self.guard_history(path, at_base.as_deref(), at_tip.as_deref())?;
                let file = shown_dir(path.as_ref());
                let diff = self.command(&format!("diff {base} {tip} -- {file}"));
                let log = self.command(&format!("log {base}..{tip} -- {file}"));
                return Err(from_key(
                    "sync.refuse.log_cut_there",
                    &[
                        ("path", path),
                        ("remote", &self.up.remote),
                        ("diff", &diff),
                        ("log", &log),
                    ],
                ));
            }
            self.guard_seals(base, tip, path)?;
        }
        for path in &ours {
            if !self.key {
                let shown = shown_dir(path.as_ref());
                let reset = self.command(&format!("reset {base} -- {shown}"));
                let back = match self.f.blob(base, path)? {
                    Some(_) => format!("restore --source={base} --staged --worktree -- {shown}"),
                    None => format!("rm -f -q -- {shown}"),
                };
                let message = shown_name(&t("sync.commit.log_back", &[]));
                let commit = self.command(&format!("commit -m {message} -- {shown}"));
                let whole = format!("{} && {commit}", self.command(&back));
                return Err(self.log_keyless(path, base, &reset, &whole)?);
            }
            let at_base = self.f.blob(base, path)?;
            let at_head = self.f.blob(head, path)?;
            let here = lines(at_head.as_deref());
            let taken = taken::since(&self.f, path, at_base.as_deref(), at_head.as_deref())?;
            if theirs.contains(path) {
                let at_tip = self.f.blob(tip, path)?;
                let there = lines(at_tip.as_deref());
                if taken::since(&self.f, path, at_tip.as_deref(), at_head.as_deref())? {
                    continue;
                }
                self.guard_history(path, at_tip.as_deref(), at_head.as_deref())?;
                // Lines that the human did not know of when they took the log would be lost.
                if taken && !begins(&there, &here) && !begins(&here, &there) {
                    let file = shown_dir(path.as_ref());
                    let diff = self.command(&format!("diff {tip} -- {file}"));
                    let restore =
                        self.command(&format!("restore --source={tip} --worktree -- {file}"));
                    return Err(from_key(
                        "sync.refuse.log_taken",
                        &[
                            ("path", path),
                            ("remote", &self.up.remote),
                            ("diff", &diff),
                            ("restore", &restore),
                        ],
                    ));
                }
                let joinable = log_at(&self.f, path).is_some_and(|(_, place)| {
                    !is_history(place, &here) && !is_history(place, &there)
                });
                if !joinable && !begins(&there, &here) && !begins(&here, &there) {
                    let words = format!("diff {tip} {head} -- {}", shown_dir(path.as_ref()));
                    return Err(parted(path, &here, &there, &self.command(&words)));
                }
            }
            let (was, now) = (at_base.as_deref(), at_head.as_deref());
            let tip_text = self.f.blob(tip, path)?;
            if !begins(&lines(was), &here)
                && !taken
                && !self.came_back(path, was, tip_text.as_deref(), now)
            {
                self.guard_history(path, at_base.as_deref(), at_head.as_deref())?;
                let words = format!("diff {base} -- {}", shown_dir(path.as_ref()));
                return Err(from_key(
                    "sync.refuse.log_cut",
                    &[("path", path), ("command", &self.command(&words))],
                ));
            }
        }
        Ok(())
    }

    /// The "no" for a taken log in a shallow clone, which lacks the commit that says what the log replaced.
    fn guard_history(&self, path: &str, was: Option<&str>, now: Option<&str>) -> R<()> {
        if !taken::needs_history(&self.f, path, was, now)? {
            return Ok(());
        }
        let command = self.command(&format!(
            "fetch --unshallow {}",
            shown_name(&self.up.remote)
        ));
        Err(from_key(
            "sync.refuse.log_shallow",
            &[("path", path), ("command", &command)],
        ))
    }

    /// Bring the remote's commits in: the local commits go on top of them.
    fn bring_in(&mut self, tip: &str) -> R<()> {
        for _ in 0..MOVED_TRIES {
            if self.bring_in_once(tip)? {
                return Ok(());
            }
        }
        Err(from_key("join.refuse.busy", &[]))
    }

    /// The same, or false when a session committed here meanwhile: nothing was moved then.
    fn bring_in_once(&mut self, tip: &str) -> R<bool> {
        let Some(head) = self.f.commit_of("HEAD")? else {
            return Err(from_key("sync.refuse.unrelated", &[]));
        };
        if head == tip {
            return Ok(true);
        }
        let meet = self.f.git(&["merge-base", &head, tip])?;
        if !meet.ok {
            return Err(from_key("sync.refuse.unrelated", &[]));
        }
        let base = meet.stdout;
        self.guard_fetched(&base, &head, tip)?;
        if base == tip {
            return Ok(true);
        }
        gitx::time_for(MOVE_MS)?;
        let Some(logs) = self.with_every_log(|run| run.move_onto(&base, tip))? else {
            return Ok(false);
        };
        if !logs.is_empty() {
            self.told_of(&logs);
            // The table of the guard holds what the logs say.
            self.f.p.write_guard()?;
        }
        Ok(true)
    }

    /// Note what the join did to the logs written here, for the report.
    fn told_of(&mut self, logs: &Rewritten) {
        for log in logs.values().filter(|l| l.moved > 0 || !l.ids.is_empty()) {
            let mut one = Joined {
                log: log.name.clone(),
                lines: log.moved,
                ids: log.ids.clone(),
                sessions: log.sessions.clone(),
                ..Joined::default()
            };
            if log.name != join::WORKSPACE {
                (one.verifications, one.gate) = counts_no_more(self.f.p, &log.text);
            }
            // One sync may join a log more than once: with the remote's lines, then with those of a waiting branch.
            match self.report.joined.iter_mut().find(|j| j.log == one.log) {
                Some(j) => {
                    j.lines += one.lines;
                    j.ids.append(&mut one.ids);
                    (j.verifications, j.gate) = (one.verifications, one.gate);
                    for session in one.sessions {
                        if !j.sessions.contains(&session) {
                            j.sessions.push(session);
                        }
                    }
                }
                None => self.report.joined.push(one),
            }
        }
    }

    /// Put the local commits on top of `tip`. The locks of every log are held.
    fn move_onto(&mut self, base: &str, tip: &str) -> R<Option<Rewritten>> {
        // What was written since the first commit goes along: a line a session added to a log meanwhile
        // would stand in the way.
        self.commit_own()?;
        let on = self.f.current_branch()?;
        let head = self.f.must(&["rev-parse", "HEAD"])?;
        self.guard_fetched(base, &head, tip)?;
        let mut dirty = self
            .f
            .list(&["diff", "--name-only", "-z", "--no-renames", "HEAD"])?;
        // What is staged is lost when the files move, also where the file itself is as in the last commit.
        for path in self.f.list(&[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--no-renames",
            "HEAD",
        ])? {
            if !dirty.contains(&path) {
                dirty.push(path);
            }
        }
        // A rule file that was left out stays as it is. git itself refuses when what comes touches it, and what is
        // staged of it is staged again after the move.
        let staged = self.staged(&self.report.rules_held)?;
        dirty.retain(|path| !self.report.rules_held.contains(path));
        // A log this machine may not commit has one way out, which the general "no" does not give.
        if let Some(path) = dirty
            .iter()
            .find(|p| !self.key && self.own.kind(p) == Some(Kind::Log))
        {
            let restore = self.restore(path)?;
            return Err(self.log_keyless(path, "HEAD", &restore, &restore)?);
        }
        if !dirty.is_empty() {
            return Err(refuse_listing("sync.refuse.in_the_way", &[], &dirty));
        }
        let came = self.count(base, tip)?;
        let came_files = self.between(base, tip)?;
        let rules: Vec<String> = came_files
            .iter()
            .filter(|p| self.own.kind(p) == Some(Kind::Rules))
            .cloned()
            .collect();
        let Onto {
            aim,
            mut logs,
            solved,
        } = if base == head {
            Onto {
                aim: tip.to_string(),
                logs: Rewritten::new(),
                solved: BTreeSet::new(),
            }
        } else {
            self.guard_solved()?;
            let done = self.rebased(base, &head, tip, None);
            if let Err(Fail::Refused(no)) = &done {
                let files = conflicts_of(no);
                if !files.is_empty() {
                    let tip = tip.to_string();
                    Listed { tip, files }.write(self.f.p)?;
                }
            }
            done?
        };
        self.with_taken_there(&mut logs, &head, &aim, &came_files)?;
        let kept = self.written_over(&head, &aim)?;
        if !kept.is_empty() {
            return Err(from_key(
                "sync.refuse.written_over",
                &[("files", &kept.join(", "))],
            ));
        }
        // The head of a log says how many of its lines this machine has seen. While the files change it goes back to
        // what both sides began with: the log fits it before and after, whenever the process ends. It stays there,
        // and the lines after it are taken in with their quick copies (`events::takein`).
        let old = self.heads_of(&logs);
        self.put_heads(&logs, |l| &l.common)?;
        // A session may have committed while the rebase ran. Its commit would be taken off the branch.
        let now = (
            self.f.current_branch()?,
            self.f.must(&["rev-parse", "HEAD"])?,
        );
        if now != (on, head.clone()) {
            self.put_back(&old)?;
            return Ok(None);
        }
        // The files go from what they are to what they become in one step, and a file that is the same in
        // both is not touched. git refuses over a changed or an untracked file and then moves nothing.
        // What comes is noted first: when the process ends right after, a rule file among it is still no edit by hand.
        // One that stays as the last commit here has it does not come, and an edit of it by hand is still one.
        let changes = self.between(&head, &aim)?;
        let coming = came_files.iter().filter(|path| changes.contains(path));
        let before = carry::expected(self.f.p);
        let expected: Vec<String> = before.iter().chain(coming).cloned().collect();
        carry::expect(self.f.p, &expected)?;
        let moved = self.f.git_tree(&["reset", "--quiet", "--keep", &aim])?;
        if !moved.ok {
            carry::expect(self.f.p, &before)?;
            self.put_back(&old)?;
            return Err(from_key("sync.refuse.blocked", &[("why", &moved.stderr)]));
        }
        for (kind, n) in came {
            *self.report.came.entry(kind).or_insert(0) += n;
        }
        self.move_ended(&logs)?;
        // A held file was left out, and the report says so.
        let held = &self.report.rules_held;
        let solved = solved.into_iter().filter(|path| !held.contains(path));
        self.report.solved.extend(solved);
        self.report.rules_came.extend(rules);
        self.stage(staged)?;
        Ok(Some(logs))
    }

    /// Name the logs too that come as the human took them on another machine, or in the joined form after an older one: this machine's head goes back to the lines
    /// that both begin with, and what follows is taken in.
    fn with_taken_there(
        &self,
        logs: &mut Rewritten,
        head: &str,
        aim: &str,
        came: &[String],
    ) -> R<()> {
        for path in came.iter().filter(|_| self.key) {
            let Some((p, place)) = log_at(&self.f, path).filter(|_| !logs.contains_key(path))
            else {
                continue;
            };
            let (here, new) = (self.f.blob(head, path)?, self.f.blob(aim, path)?);
            let (was, now) = (here.as_deref(), new.as_deref());
            if taken::since(&self.f, path, was, now)? || self.came_back(path, was, now, was) {
                let log = join::instead(
                    &place.show(&p),
                    here.as_deref().unwrap_or(""),
                    new.as_deref().unwrap_or(""),
                );
                logs.insert(path.clone(), log);
            }
        }
        Ok(())
    }

    /// What is staged of these files and differs from the last commit: the mode and the object of each, or none for one
    /// that is staged as gone.
    fn staged(&self, paths: &[String]) -> R<Vec<(String, Option<String>)>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        let raw = self.f.list(&over(
            &[
                "diff",
                "--cached",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                "HEAD",
            ],
            paths,
        ))?;
        let mut out = Vec::new();
        for [cols, path] in raw.as_chunks::<2>().0 {
            let cols: Vec<&str> = cols.split(' ').collect();
            let [_, mode, _, id, status] = cols[..] else {
                continue;
            };
            let entry = (status != "D").then(|| format!("{mode},{id}"));
            out.push((path.clone(), entry));
        }
        Ok(out)
    }

    /// Stage what was staged before ([`Run::staged`]).
    fn stage(&self, staged: Vec<(String, Option<String>)>) -> R<()> {
        for (path, entry) in staged {
            match entry {
                Some(entry) => {
                    let info = format!("{entry},{path}");
                    self.f
                        .must(&["update-index", "--add", "--cacheinfo", &info])?;
                }
                None => {
                    self.f
                        .must(&["update-index", "--force-remove", "--", &path])?;
                }
            }
        }
        Ok(())
    }

    /// The files here that the last commit does not hold and that a move from `head` to `aim` would write over or take
    /// away. git keeps such a file only while it does not ignore it.
    fn written_over(&self, head: &str, aim: &str) -> R<Vec<String>> {
        let raw = self.f.list(&[
            "diff",
            "--raw",
            "-z",
            "--no-abbrev",
            "--no-renames",
            head,
            aim,
        ])?;
        let (mut gone, mut new) = (BTreeSet::new(), Vec::new());
        for pair in raw.as_chunks::<2>().0 {
            let cols: Vec<&str> = pair[0].split(' ').collect();
            let [_, mode, _, id, status] = cols[..] else {
                continue;
            };
            match status {
                "D" => {
                    gone.insert(pair[1].as_str());
                }
                "A" => new.push((pair[1].as_str(), mode, id)),
                _ => {}
            }
        }
        let mut out = BTreeSet::new();
        for (path, mode, id) in new {
            // A file or a link that stands where a folder has to be.
            let mut above = Path::new(path).parent();
            while let Some(dir) = above.filter(|d| !d.as_os_str().is_empty()) {
                let name = dir.to_string_lossy();
                let there = self.f.top.join(dir).symlink_metadata();
                if there.is_ok_and(|m| !m.is_dir()) && !gone.contains(&*name) {
                    out.insert(name.into_owned());
                }
                above = dir.parent();
            }
            let file = self.f.top.join(path);
            let Ok(there) = file.symlink_metadata() else {
                continue;
            };
            if there.is_dir() {
                // A folder of another repository stays where it is.
                if mode != "160000" {
                    let below = format!("{path}/");
                    let args = ["--literal-pathspecs", "ls-files", "-z", "--others", "--"];
                    out.extend(self.f.list(&[&args[..], &[&below]].concat())?);
                }
                continue;
            }
            // On a disk that takes `A` and `a` for one name, the file may be one the last commit holds.
            let renamed = gone.iter().any(|g| {
                g.eq_ignore_ascii_case(path)
                    && self.f.top.join(g).symlink_metadata().is_ok_and(|m| {
                        (m.dev(), m.ino()) == (there.dev(), there.ino()) && there.nlink() == 1
                    })
            });
            if !renamed && !self.same_as(path, &file, &there, id)? {
                out.insert(path.to_string());
            }
        }
        Ok(out.into_iter().collect())
    }

    /// Whether the file at `path` holds what the object `id` holds.
    fn same_as(&self, path: &str, file: &Path, there: &fs::Metadata, id: &str) -> R<bool> {
        if there.is_symlink() {
            let to = fs::read_link(file)?;
            let o = self.f.git(&["cat-file", "blob", id])?;
            return Ok(o.ok && to.to_string_lossy() == o.stdout);
        }
        Ok(there.is_file() && self.f.must(&["hash-object", "--", path])? == id)
    }

    /// The marks of the entries of the hook table that ended here follow the ids that a join changed. The lock of the
    /// workspace log is held.
    fn move_ended(&self, logs: &Rewritten) -> R<()> {
        let Some(log) = logs.values().find(|l| l.name == join::WORKSPACE) else {
            return Ok(());
        };
        let state = self.f.p.state_dir();
        let Some(mut copy) = hooktable::read_copy(&state).filter(|c| !c.ended.is_empty()) else {
            return Ok(());
        };
        let ended = std::mem::take(&mut copy.ended);
        for (id, why) in ended {
            let new = log.ids.iter().find(|(was, _)| *was == id);
            copy.ended.insert(new.map_or(id, |(_, is)| is.clone()), why);
        }
        hooktable::write_copy(&state, &copy)?;
        Ok(())
    }

    /// The heads of these logs as they are.
    fn heads_of(&self, logs: &Rewritten) -> Vec<(Project, Place, Head)> {
        logs.keys()
            .filter_map(|path| log_at(&self.f, path))
            .filter_map(|(p, place)| {
                let head = events::read_head_at(&p, place)?;
                Some((p, place, head))
            })
            .collect()
    }

    fn put_back(&self, heads: &[(Project, Place, Head)]) -> R<()> {
        for (p, place, head) in heads {
            events::write_head_at(p, *place, head)?;
        }
        Ok(())
    }

    /// Write the heads of the logs that a join wrote anew. The locks of the logs are held.
    fn put_heads(&self, logs: &Rewritten, of: fn(&join::Log) -> &(u64, String)) -> R<()> {
        for (path, log) in logs {
            let Some((p, place)) = log_at(&self.f, path) else {
                continue;
            };
            let (count, last_hash) = of(log).clone();
            // A state folder that has to be made again holds no head yet, and gets none here.
            let Some(old) = events::read_head_at(&p, place) else {
                continue;
            };
            let head = Head {
                count,
                last_hash,
                input_seq: None,
                input_hash: None,
                ..old
            };
            events::write_head_at(&p, place, &head)?;
        }
        Ok(())
    }

    /// The logs that both the commits up to `head` and those up to `tip` hold, joined. A log is named here only when
    /// its text is neither the one of `head` nor the one of `tip`, or when it has to be the one of `tip`.
    fn joined(&self, base: &str, head: &str, tip: &str) -> R<Rewritten> {
        let Some(key) = self.f.p.read_key() else {
            return Ok(Rewritten::new());
        };
        let mut paths = self.between(base, head)?;
        paths.retain(|p| log_at(&self.f, p).is_some());
        if paths.is_empty() {
            return Ok(Rewritten::new());
        }
        let (mut pairs, mut by_name) = (Vec::new(), BTreeMap::new());
        let mut whole = Rewritten::new();
        for path in paths {
            let Some((p, place)) = log_at(&self.f, &path) else {
                continue;
            };
            let (there, here) = (self.f.blob(tip, &path)?, self.f.blob(head, &path)?);
            if [&there, &here]
                .iter()
                .any(|x| is_history(place, &lines(x.as_deref())))
            {
                continue;
            }
            let at_base = self.f.blob(base, &path)?;
            if taken::since(&self.f, &path, there.as_deref(), here.as_deref())? {
                let text = |t: &Option<String>| t.clone().unwrap_or_default();
                let log = join::instead(&place.show(&p), &text(&there), &text(&here));
                whole.insert(path, log);
                continue;
            }
            let taken = taken::since(&self.f, &path, at_base.as_deref(), there.as_deref())?
                && !begins(&lines(there.as_deref()), &lines(here.as_deref()));
            by_name.insert(place.show(&p), path);
            pairs.push(Pair {
                name: place.show(&p),
                sealed_as: place.seal_name(&p),
                replaced: at_base.filter(|_| taken),
                there,
                here,
            });
        }
        match join::join(&key, &pairs)? {
            Ok(logs) => {
                let theirs = self.between(base, tip)?;
                let mut out: Rewritten = logs
                    .into_iter()
                    .filter_map(|l| Some((by_name.get(&l.name)?.clone(), l)))
                    .collect();
                for pair in &pairs {
                    let path = &by_name[&pair.name];
                    if out.contains_key(path) || !theirs.contains(path) {
                        continue;
                    }
                    let text = |t: &Option<String>| t.clone().unwrap_or_default();
                    let longer = join::longer(&pair.name, &text(&pair.there), &text(&pair.here));
                    out.extend(longer.map(|l| (path.clone(), l)));
                }
                out.append(&mut whole);
                Ok(out)
            }
            Err(Stop::Seal { log, seq }) => {
                let path = by_name.get(&log).cloned().unwrap_or(log);
                Err(from_key(
                    "join.refuse.seal_here",
                    &[("path", &path), ("seq", &seq.to_string())],
                ))
            }
            Err(Stop::Kind { log, seq, kind }) => {
                let path = by_name.get(&log).cloned().unwrap_or(log);
                Err(from_key(
                    "join.refuse.kind",
                    &[("path", &path), ("seq", &seq.to_string()), ("kind", &kind)],
                ))
            }
        }
    }

    /// The commits from `base` up to `head` on top of `tip`, as a commit nothing points at yet. A rebase takes the
    /// files back to the remote's and forward again, and a log or the configuration must never be short or
    /// gone where a session reads it. So it runs in a working copy of its own inside git's folder. `taken` is the
    /// waiting branch that these commits are: a sealed line of the workspace log then says that it was taken in.
    fn rebased(&self, base: &str, head: &str, tip: &str, taken: Option<&Branch>) -> R<Onto> {
        let mut logs = self.joined(base, head, tip)?;
        if let Some(branch) = taken {
            self.note_taken(&mut logs, branch, tip)?;
        }
        let copy = self.copy_place()?;
        let at = copy.to_string_lossy().to_string();
        let done = self
            .f
            .git_tree(&[
                "worktree", "add", "--force", "--quiet", "--detach", &at, head,
            ])
            .and_then(|made| {
                if made.ok {
                    // What waits is never solved here: a conflict with it leaves it as it is.
                    let solved = match taken {
                        Some(_) => BTreeSet::new(),
                        None => self.solved_for(tip)?,
                    };
                    let solved = self.rebase_in(&copy, base, head, tip, &logs, &solved)?;
                    let aim = self.put_logs(&copy, head, tip, &logs, &solved)?;
                    self.guard_merges(&copy, [base, head, tip], &aim, &logs, &solved)?;
                    Ok((aim, solved))
                } else {
                    Err(from_key("sync.refuse.blocked", &[("why", &made.stderr)]))
                }
            });
        self.drop_copy(&copy);
        done.map(|(aim, solved)| Onto { aim, logs, solved })
    }

    /// The "no" for a merge commit whose own content the rebase does not carry. A rebase takes a merge apart, and
    /// what stands only in the merge commit is gone. So the outcome is held against the one that a merge of both sides
    /// gives. A log that the join wrote anew and a file that was solved are what they have to be.
    fn guard_merges(
        &self,
        copy: &Path,
        [base, head, tip]: [&str; 3],
        aim: &str,
        logs: &Rewritten,
        solved: &BTreeSet<String>,
    ) -> R<()> {
        let range = format!("{tip}..{head}");
        if must_in(copy, &["rev-list", "--merges", "--count", &range])? == "0" {
            return Ok(());
        }
        must_in(copy, &["reset", "--quiet", "--hard", tip])?;
        // It ends without success on a conflict, and what conflicts then differs from the outcome.
        let merged = git_in(
            copy,
            &[
                "-c",
                "rerere.enabled=false",
                "merge",
                "--quiet",
                "--no-commit",
                "--no-ff",
                head,
            ],
        )?;
        let started = git_in(copy, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"])?;
        if !merged.ok && !started.ok {
            return Err(from_key("sync.refuse.blocked", &[("why", &merged.stderr)]));
        }
        let mut lost: Vec<String> = must_in(
            copy,
            &["diff", "--cached", "--name-only", "-z", "--no-renames", aim],
        )?
        .split('\0')
        .filter(|p| !p.is_empty() && !logs.contains_key(*p) && !solved.contains(*p))
        .map(str::to_string)
        .collect();
        lost.dedup();
        if lost.is_empty() {
            return Ok(());
        }
        let command = self.command(&format!("reset --soft {base}"));
        Err(from_key(
            "sync.refuse.merge",
            &[("files", &lost.join(", ")), ("command", &command)],
        ))
    }

    /// The path of the workspace log in the repository.
    fn workspace_path(&self) -> String {
        let log = layout::workspace_log(&self.f.p.root);
        let rel = log.strip_prefix(&self.f.p.root).unwrap_or(&log);
        format!("{}{}", self.f.prefix, rel.to_string_lossy())
    }

    /// Put the line that a waiting branch was taken in at the end of the workspace log as these commits leave it.
    fn note_taken(&self, logs: &mut Rewritten, branch: &Branch, tip: &str) -> R<()> {
        let Some(key) = self.f.p.read_key() else {
            return Err(crate::reader::no_write(self.f.p));
        };
        let path = self.workspace_path();
        let (here, there) = (
            self.f.blob(&branch.commit, &path)?,
            self.f.blob(tip, &path)?,
        );
        let longer = match begins(&lines(there.as_deref()), &lines(here.as_deref())) {
            true => here,
            false => there,
        };
        let log = logs.entry(path).or_insert_with(|| join::Log {
            name: join::WORKSPACE.to_string(),
            text: longer.unwrap_or_default(),
            ..join::Log::default()
        });
        let line = serde_json::json!({"branch": branch.name, "commit": branch.commit});
        let place = Place::Workspace.seal_name(self.f.p);
        (log.text, log.head) = join::with_line(
            &key,
            place.as_deref(),
            &log.text,
            events::WAITING_TAKEN,
            line,
        )?;
        Ok(())
    }

    /// The commits of waiting branches that the workspace log of a commit says were taken in. A machine without the
    /// key cannot check that line, so it takes none for true.
    fn taken_at(&self, commit: &str) -> R<Vec<String>> {
        let Some(key) = self.f.p.read_key() else {
            return Ok(Vec::new());
        };
        let log = self.f.blob(commit, &self.workspace_path())?;
        Ok(waiting::taken_in(&key, &log.unwrap_or_default()))
    }

    /// The files of the last "no" that were solved for the remote's own text. A rule file among them may be accepted
    /// only by the lines that this sync brings, and the remote holds its text already. The check before the push looks
    /// at it again.
    fn solved_for_theirs(&self) -> R<BTreeSet<String>> {
        let mut out = BTreeSet::new();
        let (Some(of), Some(named)) = (&self.ask.solved, Listed::read(self.f.p)) else {
            return Ok(out);
        };
        for path in named.files.into_iter().filter(|_| named.tip == *of) {
            // A text that the remote has replaced since is not its own any more.
            let there = self.f.blob(of, &path)?;
            if self.f.blob(&self.up.tracking, &path)? != there {
                continue;
            }
            let is_theirs = match self.f.top.join(&path).symlink_metadata() {
                Ok(m) => m.is_file() && carry::holds_the_same(&self.f, of, &path)?,
                // The remote removed the file, and so did whoever solved it here.
                Err(_) => there.is_none(),
            };
            if is_theirs {
                out.insert(path);
            }
        }
        Ok(out)
    }

    /// The "no" for a rule file that was solved here with a text that nobody accepted: neither that text nor the older
    /// one of the last commit may take the place of the remote's.
    fn guard_solved(&self) -> R<()> {
        let (Some(of), Some(named)) = (&self.ask.solved, Listed::read(self.f.p)) else {
            return Ok(());
        };
        let held = &self.report.rules_held;
        let mut files = Vec::new();
        for path in named.files {
            // The last commit holds the solved section, and beside it the text that the remote has too.
            if named.tip == *of
                && held.contains(&path)
                && !carry::differs_in_the_section_alone(&self.f, "HEAD", of, &path)?
            {
                files.push(path);
            }
        }
        if files.is_empty() {
            return Ok(());
        }
        let mut steps: Vec<String> = files
            .iter()
            .map(|path| t("rulefiles.push.ask", &[("path", &shown_dir(path.as_ref()))]))
            .collect();
        let command = self.command(&format!("show {of}:"));
        let (mut texts, mut gone) = (false, Vec::new());
        for path in &files {
            match self.f.blob(of, path)? {
                Some(_) => texts = true,
                None => gone.push(shown_dir(&self.f.top.join(path))),
            }
        }
        if texts {
            steps.push(t(
                "join.refuse.solved_held.theirs",
                &[("command", &command)],
            ));
        }
        for file in &gone {
            steps.push(t("join.refuse.solved_held.gone", &[("file", file)]));
        }
        steps.push(t("join.refuse.solved_held.again", &[("tip", of)]));
        Err(crate::refusal::refuse_owned(
            t("join.refuse.solved_held.refused", &[]),
            t(
                "join.refuse.solved_held.because",
                &[("files", &files.join(", "))],
            ),
            steps,
            t("join.refuse.solved_held.worked_when", &[]),
        ))
    }

    /// The files that were solved here: the ones the last "no" listed, when the sync is asked for with the commit it
    /// named and the remote's text of the file is still the one of that commit.
    fn solved_for(&self, tip: &str) -> R<BTreeSet<String>> {
        let named = Listed::read(self.f.p);
        let (Some(of), Some(named)) = (&self.ask.solved, named) else {
            return Ok(BTreeSet::new());
        };
        let known = self.f.git(&["merge-base", "--is-ancestor", of, tip])?.ok;
        let mut out = BTreeSet::new();
        for path in named.files {
            if known && named.tip == *of && self.f.blob(of, &path)? == self.f.blob(tip, &path)? {
                out.insert(path);
            }
        }
        Ok(out)
    }

    /// Rebase what the working copy stands on onto `tip`. A conflict in a log that the join wrote anew is settled
    /// with the remote's text, because the joined one goes in at the end. One in a file of `solved`
    /// is settled with the text of `head`, and the answer names it. Any other one stops the sync, with the files of
    /// every commit that conflicts.
    fn rebase_in(
        &self,
        copy: &Path,
        base: &str,
        head: &str,
        tip: &str,
        logs: &Rewritten,
        solved: &BTreeSet<String>,
    ) -> R<BTreeSet<String>> {
        // What a waiting branch brought is in the remote's commits already, under other numbers. What was committed
        // here up to that commit is not put on top a second time.
        let mut from = tip.to_string();
        for commit in self.taken_at(tip)? {
            let held_by = |of: &str| git_in(copy, &["merge-base", "--is-ancestor", &commit, of]);
            if held_by(head)?.ok && !held_by(base)?.ok {
                from = commit;
                break;
            }
        }
        let mut moved = git_in(
            copy,
            &[
                "-c",
                "rebase.autoStash=false",
                "-c",
                "rebase.updateRefs=false",
                "-c",
                "rerere.enabled=false",
                "rebase",
                "--quiet",
                "--onto",
                tip,
                &from,
            ],
        )?;
        // Every conflict is settled with the text here for now, so that the later commits show theirs too.
        let mut others = BTreeSet::new();
        while !moved.ok {
            let conflicts = conflicts_in(copy)?;
            if conflicts.is_empty() {
                return Err(from_key("sync.refuse.blocked", &[("why", &moved.stderr)]));
            }
            let (settled, mine): (Vec<String>, Vec<String>) =
                conflicts.into_iter().partition(|f| logs.contains_key(f));
            self.take_files(copy, tip, settled.iter())?;
            self.take_files(copy, head, mine.iter())?;
            others.extend(mine);
            let nothing = git_in(copy, &["diff", "--cached", "--quiet", "HEAD"])?.ok;
            let on = if nothing { "--skip" } else { "--continue" };
            moved = git_in(copy, &["-c", "core.editor=true", "rebase", on])?;
        }
        if !others.is_subset(solved) {
            let there = self.command(&format!("show {tip}:"));
            let all: Vec<String> = others.into_iter().collect();
            let mut no = refuse_listing(
                "sync.refuse.conflict",
                &[("command", &there), ("tip", tip)],
                &all,
            );
            if let Fail::Refused(no) = &mut no {
                no.do_this.extend(self.removed_steps(head, tip, &all)?);
            }
            return Err(no);
        }
        Ok(others)
    }

    /// The two ways on for each rule file among `files` that one side removed while the other holds a text of it: the
    /// remote's text cannot be read then, and no text holds what both sides say.
    fn removed_steps(&self, head: &str, tip: &str, files: &[String]) -> R<Vec<String>> {
        let mut out = Vec::new();
        for path in files {
            if self.own.kind(path) != Some(Kind::Rules) {
                continue;
            }
            let key = match (self.f.blob(head, path)?, self.f.blob(tip, path)?) {
                (Some(_), None) => "sync.removed.there",
                (None, Some(_)) => "sync.removed.here",
                _ => continue,
            };
            let (shown, file) = (shown_dir(path.as_ref()), shown_dir(&self.f.top.join(path)));
            let show = self.command(&format!("show {tip}:"));
            let places = [
                ("path", &*shown),
                ("file", &file),
                ("show", &show),
                ("tip", tip),
            ];
            out.push(t(key, &places));
        }
        Ok(out)
    }

    /// Put these files into the working copy as the commit `tip` has them.
    fn take_files<'l>(
        &self,
        copy: &Path,
        tip: &str,
        logs: impl Iterator<Item = &'l String>,
    ) -> R<()> {
        for path in logs {
            let args = match self.f.blob(tip, path)? {
                Some(_) => vec!["--literal-pathspecs", "checkout", tip, "--", path],
                None => vec![
                    "--literal-pathspecs",
                    "rm",
                    "-f",
                    "-q",
                    "--ignore-unmatch",
                    "--",
                    path,
                ],
            };
            must_in(copy, &args)?;
        }
        Ok(())
    }

    /// End the commits of the working copy with one that holds the joined logs, and give that commit. The commits
    /// before it hold those logs as the remote has them: every version of a log in the history of the state branch is
    /// the beginning of the next one.
    fn put_logs(
        &self,
        copy: &Path,
        head: &str,
        tip: &str,
        logs: &Rewritten,
        solved: &BTreeSet<String>,
    ) -> R<String> {
        if !logs.is_empty() {
            let range = format!("{tip}..HEAD");
            let commits = must_in(copy, &["rev-list", "--reverse", &range])?;
            must_in(copy, &["reset", "--quiet", "--hard", tip])?;
            for commit in commits.lines() {
                must_in(copy, &["read-tree", "--reset", "-u", commit])?;
                self.take_files(copy, tip, logs.keys())?;
                if !git_in(copy, &["diff", "--cached", "--quiet", "HEAD"])?.ok {
                    must_in(
                        copy,
                        &[
                            "commit",
                            "--quiet",
                            "--no-verify",
                            "--allow-empty-message",
                            "-C",
                            commit,
                        ],
                    )?;
                }
            }
            for (path, log) in logs {
                let file = copy.join(path);
                if let Some(dir) = file.parent() {
                    fs::create_dir_all(dir)?;
                }
                fs::write(&file, &log.text)?;
                must_in(copy, &["--literal-pathspecs", "add", "-f", "--", path])?;
            }
        }
        self.take_files(copy, head, solved.iter())?;
        if !git_in(copy, &["diff", "--cached", "--quiet", "HEAD"])?.ok {
            let message = t("sync.commit.message", &[]);
            must_in(copy, &["commit", "--quiet", "--no-verify", "-m", &message])?;
        }
        must_in(copy, &["rev-parse", "HEAD"])
    }

    /// Put the commits of the waiting branches on top of the commits here, the oldest branch first. One that does not go
    /// is left as it is and named: what waits never stands in the way of what this machine sends. Gives the commit they
    /// end on and the branches taken.
    fn take_waiting(&mut self, tip: &str) -> R<(String, Vec<Branch>)> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let (mut aim, mut taken) = (tip.to_string(), Vec::new());
        self.report.skipped.clear();
        for branch in waiting::known(&self.f, &self.up)? {
            // What this machine sent there itself is in its own commits.
            if branch.name == own && self.is_ours(&branch.commit)? {
                continue;
            }
            // One that an earlier sync took and did not delete.
            if self.is_in(&branch.commit, &aim)? {
                taken.push(branch);
                continue;
            }
            match self.take_one(&branch, &aim) {
                Ok(on) => {
                    aim = on;
                    taken.push(branch);
                }
                Err(Fail::Refused(no)) => {
                    let files = conflicts_of(&no);
                    let why = match files.is_empty() {
                        true => no.because,
                        false => t("join.skipped.conflict", &[("files", &files.join(", "))]),
                    };
                    self.report.skipped.push((branch.name, why));
                }
                Err(broken) => return Err(broken),
            }
        }
        Ok((aim, taken))
    }

    fn take_one(&mut self, branch: &Branch, tip: &str) -> R<String> {
        gitx::time_for(MOVE_MS)?;
        let meet = self.f.git(&["merge-base", &branch.commit, tip])?;
        if !meet.ok {
            return Err(from_key("sync.refuse.unrelated", &[]));
        }
        let base = meet.stdout;
        // Its new lines are lines from elsewhere: a log may only have grown, and each line has to carry a good seal.
        self.guard_fetched(&base, &base, &branch.commit)?;
        let paths = self.between(&base, &branch.commit)?;
        let stay = carry::not_taken_back(&self.f, &branch.commit, &paths)?;
        if !stay.is_empty() {
            let files = stay.join(", ");
            return Err(from_key("join.refuse.rule_file", &[("files", &files)]));
        }
        self.guard_taken_waiting(&base, branch, tip, &paths)?;
        let Onto { aim, logs, .. } = self.rebased(&base, &branch.commit, tip, Some(branch))?;
        self.told_of(&logs);
        Ok(aim)
    }

    /// The "no" for a waiting branch with a log that the human took, when the log on `tip` has lines that they did not know
    /// of then.
    fn guard_taken_waiting(
        &self,
        base: &str,
        branch: &Branch,
        tip: &str,
        paths: &[String],
    ) -> R<()> {
        for path in paths {
            if self.own.kind(path) != Some(Kind::Log) {
                continue;
            }
            let of = |commit: &str| self.f.blob(commit, path);
            let (was, there, waits) = (of(base)?, of(tip)?, of(&branch.commit)?);
            let (tip_lines, wait_lines) = (lines(there.as_deref()), lines(waits.as_deref()));
            if !begins(&tip_lines, &wait_lines)
                && !begins(&wait_lines, &tip_lines)
                && taken::since(&self.f, path, was.as_deref(), waits.as_deref())?
                && !taken::since(&self.f, path, there.as_deref(), waits.as_deref())?
            {
                let commit = &branch.commit;
                let diff = self.command(&format!("diff HEAD {commit}"));
                let restore = self.command(&format!("restore --source={commit} -- <file>"));
                let words = format!(
                    "push {} --delete {}",
                    shown_name(&self.up.remote),
                    shown_name(&branch.name)
                );
                return Err(from_key(
                    "join.refuse.taken_waits",
                    &[
                        ("path", path),
                        ("diff", &diff),
                        ("restore", &restore),
                        ("delete", &self.command(&words)),
                    ],
                ));
            }
        }
        Ok(())
    }

    /// Whether the commits up to `head` took in the commit of a waiting branch.
    fn is_in(&self, commit: &str, head: &str) -> R<bool> {
        Ok(self.taken_at(head)?.iter().any(|c| c == commit))
    }

    /// Whether a commit is one this machine had before the sync moved its commits.
    fn is_ours(&self, commit: &str) -> R<bool> {
        for head in &self.heads {
            if self
                .f
                .git(&["merge-base", "--is-ancestor", commit, head])?
                .ok
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Delete the waiting branches whose commits are on the state branch now, each only while it still stands at the
    /// commit that was taken.
    fn delete_waiting(&mut self, taken: Vec<Branch>) -> R<()> {
        let own = waiting::own_name(self.f.p, &self.up)?;
        let mut gone = taken.clone();
        for branch in waiting::known(&self.f, &self.up)? {
            if branch.name == own && !gone.contains(&branch) && self.is_ours(&branch.commit)? {
                gone.push(branch);
            }
        }
        for branch in gone {
            let name = branch.on_remote();
            let lease = format!("--force-with-lease={name}:{}", branch.commit);
            let spec = format!(":{name}");
            let done = self.f.git_remote(&[
                "push",
                "--quiet",
                "--no-verify",
                &lease,
                &self.up.remote,
                &spec,
            ])?;
            if done.ok {
                let tracking = waiting::tracking(&self.up, &branch.name);
                self.f.git(&["update-ref", "-d", &tracking])?;
            }
            if taken.contains(&branch) {
                let why = (!done.ok).then_some(done.stderr);
                self.report.taken.push((branch.name, why));
            }
        }
        Ok(())
    }

    /// Push the commits up to `head` to this machine's own waiting branch. `why` is git's reason when the state branch did not
    /// take them.
    fn push_waiting(&mut self, head: &str, why: Option<String>) -> R<()> {
        let branch = waiting::own_name(self.f.p, &self.up)?;
        let (replaced, was) = self.replaced_by(head, &branch)?;
        let spec = format!("+{head}:refs/heads/{branch}");
        let pushed = self.f.git_remote(&[
            "push",
            "--quiet",
            "--no-verify",
            "--no-follow-tags",
            "--no-signed",
            &self.up.remote,
            &spec,
        ])?;
        if !pushed.ok {
            let mut values = vec![
                ("remote", self.up.remote.as_str()),
                ("branch", &branch),
                ("also", &pushed.stderr),
            ];
            return Err(match &why {
                Some(why) => {
                    values.push(("why", why));
                    from_key("join.refuse.nowhere", &values)
                }
                None => from_key("join.refuse.only_waiting", &values),
            });
        }
        let tracking = waiting::tracking(&self.up, &branch);
        self.f.must(&["update-ref", &tracking, head])?;
        self.report.waits = Some(Waits {
            replaced,
            was,
            branch,
            why,
        });
        Ok(())
    }

    /// Note the first push to a remote, and what went.
    fn pushed(&mut self, went: BTreeMap<Kind, usize>, url: &str) -> R<()> {
        self.report.went = went;
        if !notice::pushed_before(self.f.p, url) {
            notice::remember_push(self.f.p, url)?;
        }
        Ok(())
    }

    /// Where the working copy of the rebase is made.
    fn copy_place(&self) -> R<PathBuf> {
        let common = self.f.must(&["rev-parse", "--git-common-dir"])?;
        Ok(self.f.top.join(common).join(REBASE_COPY))
    }

    /// Take the working copy of the rebase away, with what git noted of it. A sync that was killed while git made it
    /// leaves a note without a commit, and git then fetches nothing. Each sync starts with this, and holds the lock.
    fn drop_copy(&self, copy: &Path) {
        if copy.exists() {
            let at = copy.to_string_lossy();
            let _ = self
                .f
                .git_tree(&["worktree", "remove", "--force", "--force", &at]);
            let _ = fs::remove_dir_all(copy);
        }
        let notes = copy.parent().map(|git| git.join("worktrees"));
        for note in notes.iter().filter_map(|d| fs::read_dir(d).ok()).flatten() {
            let Ok(note) = note.map(|n| n.path()) else {
                continue;
            };
            let place = fs::read_to_string(note.join("gitdir")).unwrap_or_default();
            let ours = match place.trim() {
                // Killed before git wrote the place: only the name tells.
                "" => note.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    let rest = name.strip_prefix(REBASE_COPY);
                    rest.is_some_and(|n| n.chars().all(|c| c.is_ascii_digit()))
                }),
                place => {
                    let near = Path::new("../..").join(REBASE_COPY).join(".git");
                    let git = copy.parent().and_then(|git| git.canonicalize().ok());
                    let real = git.map(|git| git.join(REBASE_COPY).join(".git"));
                    let place = Path::new(place);
                    place == near || place == copy.join(".git") || Some(place) == real.as_deref()
                }
            };
            if ours {
                let _ = fs::remove_dir_all(&note);
            }
        }
    }

    /// A rule change that came without a verdict waits as a proposal. The accepted text goes back and travels with
    /// this sync.
    /// So does one that was accepted here on words which the human took back later on another machine; `before` are the
    /// files that held their accepted text.
    fn judge_what_came(&mut self, before: &BTreeMap<String, String>) -> R<()> {
        let mut came = carry::expected(self.f.p);
        if self.key {
            for path in carry::closed_since(self.f.p, before)? {
                if !came.contains(&path) {
                    came.push(path);
                }
            }
        }
        if came.is_empty() {
            return Ok(());
        }
        carry::expect(self.f.p, &came)?;
        let back = carry::brought(self.f.p, &came)?;
        if !back.is_empty() {
            for (path, is_closed) in back {
                match is_closed {
                    true => self.report.rules_closed.push(path),
                    false => self.report.rules_back.push(path),
                }
            }
            self.commit_first()?;
        }
        carry::expect(self.f.p, &[])
    }

    /// Push, and once more after a fetch when the remote moved in between.
    fn exchange(&mut self, say: &mut dyn FnMut(&[String])) -> R<()> {
        let empty = self.empty()?;
        let url = notice::push_url(&self.f, &self.up.remote)?;
        let ours = t("sync.commit.message", &[]);
        let mut tries = 0;
        loop {
            let tip = self.fetch()?;
            self.heads.extend(self.f.commit_of("HEAD")?);
            let mut taken = Vec::new();
            // Before anything comes in: the way back would take what came back too.
            if self.key && self.f.commit_of("HEAD")?.is_some() {
                if let Some(base) = self.unsent_from(tip.as_deref())? {
                    self.guard_new(&base)?;
                }
            }
            if let Some(tip) = &tip {
                if !self.key {
                    let known = waiting::known(&self.f, &self.up)?;
                    self.report.known = known.into_iter().map(|b| b.name).collect();
                }
                let before = match self.key {
                    true => carry::standing(self.f.p)?,
                    false => BTreeMap::new(),
                };
                self.bring_in(tip)?;
                if self.key && !self.ask.waiting {
                    let head = self.f.must(&["rev-parse", "HEAD"])?;
                    let joined = self.report.joined.clone();
                    let (aim, branches) = self.take_waiting(&head)?;
                    match self.bring_in(&aim) {
                        Ok(()) => taken = branches,
                        // What waits does not hold up the commits of this machine.
                        Err(Fail::Refused(no)) => {
                            self.report.joined = joined;
                            for b in branches {
                                self.report.skipped.push((b.name, no.because.clone()));
                            }
                        }
                        Err(broken) => return Err(broken),
                    }
                }
                self.judge_what_came(&before)?;
            }
            if self.f.commit_of("HEAD")?.is_none() {
                return Ok(());
            }
            let range = match &tip {
                Some(tip) => format!("{tip}..HEAD"),
                None => "HEAD".to_string(),
            };
            let ahead = self.f.must(&["log", "--format=%h %s", &range])?;
            if ahead.is_empty() {
                return self.delete_waiting(taken);
            }
            carry::check_push(&self.f, tip.as_deref())?;
            if self.key {
                let from = tip.as_deref().unwrap_or(&empty);
                for path in self.between(from, "HEAD")? {
                    if self.own.kind(&path) == Some(Kind::Log) {
                        self.guard_between(from, &path)?;
                    }
                }
            }
            let others: Vec<String> = ahead
                .lines()
                .filter(|l| l.split_once(' ').map_or("", |x| x.1) != ours)
                .map(str::to_string)
                .collect();
            if !others.is_empty() {
                say(&others);
            }
            let went = self.count(tip.as_deref().unwrap_or(&empty), "HEAD")?;
            self.report.first_push = !notice::told_before(&self.f, &self.up, &url)?;
            if self.ask.waiting {
                let head = self.f.must(&["rev-parse", "HEAD"])?;
                if !waiting::holds(&self.f, &self.up, &head)? {
                    self.push_waiting(&head, None)?;
                    self.pushed(went, &url)?;
                }
                return Ok(());
            }
            let spec = format!("HEAD:{}", self.up.merge);
            let pushed = self.f.git_remote(&[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--no-signed",
                &self.up.remote,
                &spec,
            ])?;
            if pushed.ok {
                self.pushed(went, &url)?;
                return self.delete_waiting(taken);
            }
            let refused: Vec<&str> = pushed
                .stdout
                .lines()
                .filter(|l| l.starts_with('!'))
                .collect();
            // Asked of the remote, not read from git's words, which differ with who saw the move first.
            let seen = self.listing()?;
            let there = waiting::refs(&seen.stdout).remove(&self.up.merge);
            let moved = seen.ok && there != tip;
            if !moved || tries >= RETRIES {
                let why = format!("{}\n{}", refused.join("\n"), pushed.stderr);
                // The remote answers and still stands where it stood: it is this push that it does not take.
                if seen.ok && !moved {
                    let head = self.f.must(&["rev-parse", "HEAD"])?;
                    self.push_waiting(&head, Some(why.trim().to_string()))?;
                    return self.pushed(went, &url);
                }
                return Err(from_key(
                    "sync.refuse.push",
                    &[("remote", &self.up.remote), ("why", why.trim())],
                ));
            }
            tries += 1;
        }
    }
}

/// How often the files are tried to be moved while sessions commit here.
const MOVED_TRIES: u32 = 3;

/// How much time the end of a turn needs for moving the files, in milliseconds.
const MOVE_MS: u64 = 10_000;

/// A git call in the working copy of the rebase.
fn git_in(copy: &Path, args: &[&str]) -> R<Out> {
    let how = How {
        writes_factory: true,
        ..How::default()
    };
    gitx::run_how(copy, args, how)
}

fn must_in(copy: &Path, args: &[&str]) -> R<String> {
    let o = git_in(copy, args)?;
    match o.ok {
        true => Ok(o.stdout),
        false => Err(from_key("sync.refuse.blocked", &[("why", &o.stderr)])),
    }
}

/// The files a rebase stopped at.
fn conflicts_in(copy: &Path) -> R<Vec<String>> {
    Ok(
        git_in(copy, &["diff", "--name-only", "-z", "--diff-filter=U"])?
            .stdout
            .split('\0')
            .filter(|f| !f.is_empty())
            .map(str::to_string)
            .collect(),
    )
}

/// The files that the "no" for a conflict lists before its first step, the one that names the command to go on with.
fn conflicts_of(no: &crate::refusal::Refusal) -> Vec<String> {
    let of_conflict = no.because == t("sync.refuse.conflict.because", &[]);
    let is_step = |line: &String| line.contains("`bf sync --solved ");
    let files = no.do_this.iter().position(is_step).unwrap_or(0);
    match of_conflict {
        true => no.do_this[..files].to_vec(),
        false => Vec::new(),
    }
}

/// The verifications of a joined log that count no more, and its final gate when it has to be opened again.
fn counts_no_more(p: &Project, text: &str) -> (Vec<u64>, Option<String>) {
    let lines: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let words = events::Words::of(&p.policy.human);
    let mut fold = events::Fold::new(&words);
    fold.extend(&lines);
    let state = fold.into_state();
    let log = decode_with(&lines, &state.human_words, &state.absent_moves);
    let content = Content {
        repos: Vec::new(),
        clean: false,
    };
    let standing = decide(&Input {
        events: &log.events,
        promises: &[],
        content: &content,
        mode: log.start_mode.unwrap_or(JudgeMode::Normal),
    });
    let gate = standing
        .gates
        .iter()
        .find(|g| g.moved && Some(&g.name) == standing.final_gate.as_ref())
        .map(|g| g.name.clone());
    (standing.joined_away, gate)
}

fn under_way(f: &Factory, marks: &[&str]) -> R<bool> {
    for mark in marks {
        let path = f.must(&["rev-parse", "--git-path", mark])?;
        if f.top.join(path).exists() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// A merge, a rebase or a pick left unfinished: no commit and no rebase can be made over it.
fn unfinished(f: &Factory) -> R<bool> {
    Ok(!f.must(&["ls-files", "--unmerged"])?.is_empty()
        || under_way(
            f,
            &[
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
            ],
        )?)
}

/// The state branch, whether this sync is the one that names it, and what is checked out when that is another one. A
/// machine with the key carries the lines of the logs from there, to the branch that a sealed line names or that none
/// contradicts.
fn branch_to_carry(f: &Factory, key: bool) -> R<(String, bool, Option<Beside>)> {
    let named = f.state_branch();
    if let Some(name) = named.as_deref().filter(|n| !super::is_branch_name(f, n)) {
        return Err(from_key("sync.refuse.branch_name", &[("name", name)]));
    }
    match (f.current_branch()?, named) {
        (Some(now), Some(state)) if now == state => Ok((state, false, None)),
        (Some(now), None) => Ok((now, true, None)),
        (now, Some(state)) => {
            let at = now.unwrap_or_else(|| t("sync.detached", &[]));
            let sealed = super::witness::recorded_branch(f.p)?;
            if key && sealed.is_none_or(|sealed| sealed == state) {
                let beside = Beside {
                    state: state.clone(),
                    now: at,
                };
                return Ok((state, false, Some(beside)));
            }
            let way = super::leave::way(f, &state, false)?;
            let left = match way.left.is_empty() {
                true => String::new(),
                false => format!(" {}", way.left),
            };
            Err(from_key(
                "sync.refuse.other_branch",
                &[
                    ("state", &state),
                    ("now", &at),
                    ("command", &way.command),
                    ("left", &left),
                ],
            ))
        }
        (None, None) => {
            let way = super::leave::on_no_branch(f.p)?;
            let left = match way.left.is_empty() {
                true => String::new(),
                false => format!(" {}", way.left),
            };
            Err(from_key("sync.refuse.detached", &[("left", &left)]))
        }
    }
}

/// How many commits a "no" names before it counts the rest.
const NAMED_COMMITS: usize = 20;

/// The commits that a first push of the branch would publish, in words: those that no branch of a remote holds, the newest
/// first.
fn not_on_a_remote(f: &Factory, branch: &str) -> R<String> {
    let local = format!("refs/heads/{branch}");
    if f.commit_of(&local)?.is_none() {
        return Ok(t("sync.commits.none", &[]));
    }
    let all = f.must(&["log", "--format=%h %s", &local, "--not", "--remotes", "--"])?;
    let all: Vec<&str> = all.lines().collect();
    let named = all[..all.len().min(NAMED_COMMITS)].join("; ");
    Ok(match all.len() {
        0 => t("sync.commits.none", &[]),
        n if n > NAMED_COMMITS => {
            let more = (n - NAMED_COMMITS).to_string();
            t("sync.commits.more", &[("commits", &named), ("n", &more)])
        }
        _ => named,
    })
}

/// Write the state branch into the factory's configuration file, leaving the rest of it as it is.
fn name_state_branch(p: &Project, branch: &str) -> R<()> {
    let file = layout::config_file(&p.root);
    let text = fs::read_to_string(&file)?;
    let line = format!(
        "state_branch = {}\n",
        toml::Value::String(branch.to_string())
    );
    let mut before = String::new();
    let mut after = String::new();
    let mut in_table = false;
    for l in text.lines() {
        in_table |= l.trim_start().starts_with('[');
        if !in_table && l.trim_start().starts_with("state_branch") {
            continue;
        }
        let out = if in_table { &mut after } else { &mut before };
        out.push_str(l);
        out.push('\n');
    }
    let whole = format!("{before}{line}{after}");
    util::atomic_write(&file, whole.as_bytes())?;
    Ok(())
}

/// Write down which branch carries the state, when the log does not say it yet or names another one. A new machine holds
/// the configuration to that line. A log that does not verify gets none: the sync says "no" to it.
fn record_branch(p: &Project, branch: &str) -> R<()> {
    if crate::reader::is_reader(p) {
        return Ok(());
    }
    let known = super::witness::recorded_branch(p)?;
    if known.as_deref() == Some(branch) || events::workspace_problem(p)?.is_some() {
        return Ok(());
    }
    let line = (
        events::STATE_BRANCH.to_string(),
        serde_json::json!({"branch": branch}),
    );
    events::append_many_at(p, Place::Workspace, vec![line]).map(|_| ())
}

/// Carry the factory's state. `say` is told the subjects of the commits that are not the sync's own and
/// that are about to be pushed.
pub fn run(cx: &mut Cx, say: &mut dyn FnMut(&[String])) -> R<Report> {
    run_to(cx, Ask::default(), say)
}

/// The "no" of a sync that took the unfinished end of a log away before: it says that too.
fn told_with(e: Fail, unfinished: &[String]) -> Fail {
    if unfinished.is_empty() {
        return e;
    }
    let line = t("join.unfinished", &[("logs", &unfinished.join(", "))]);
    match e {
        Fail::Refused(mut no) => {
            no.because = [no.because, line].join("\n");
            Fail::Refused(no)
        }
        Fail::Error(what) => Fail::Error([what, line].join("\n")),
    }
}

/// The same, as it is asked for.
pub fn run_to(cx: &mut Cx, ask: Ask, say: &mut dyn FnMut(&[String])) -> R<Report> {
    let p = cx.project().clone();
    let what = t("sync.lock.what", &[]);
    let one = guards::sync(cx, &what)?;
    let Some(f) = Factory::open(&p)? else {
        let dir = p.root.display().to_string();
        return Err(from_key("sync.refuse.no_repo", &[("dir", &dir)]));
    };
    if unfinished(&f)? {
        let dir = shown_dir(&f.top);
        return Err(from_key("sync.refuse.unfinished", &[("dir", &dir)]));
    }
    let key = crate::reader::holds_key(&p) || events::rebuild::waits_for_a_sync();
    let (branch, naming, beside) = branch_to_carry(&f, key)?;
    if config_ignored(&f)? {
        let (top, file) = (shown_dir(&f.top), shown_dir(&layout::config_file(&p.root)));
        let command = format!("git -C {top} check-ignore -v {file}");
        return Err(from_key("sync.refuse.ignored", &[("command", &command)]));
    }
    // The name of the state branch counts for the rule files from now on: at once when the configuration names this
    // branch, also where no remote is, and else when the sync went through.
    if !naming {
        crate::rulefiles::watch::keep_branch(&p, Some(&branch));
    }
    let up = match beside {
        Some(_) => beside::upstream(&f, &branch)?,
        None => f.upstream(&branch)?,
    };
    let Some(up) = up else {
        let dir = shown_dir(&f.top);
        let remote = any_remote(&f)?.unwrap_or_else(|| "<remote>".to_string());
        let (to, name) = (shown_name(&remote), shown_name(&branch));
        let command = format!("git -C {dir} push -u {to} {name}");
        let commits = not_on_a_remote(&f, &branch)?;
        // Without a state branch the next sync takes the branch that is checked out for it.
        let key = match naming {
            true => "sync.refuse.no_upstream_unnamed",
            false => "sync.refuse.no_upstream",
        };
        let of = [
            ("branch", branch.as_str()),
            ("command", &command),
            ("commits", &commits),
        ];
        return Err(from_key(key, &of));
    };
    if naming {
        name_state_branch(&p, &branch)?;
    }
    record_branch(&p, &branch)?;
    let own = Own::read(&f)?;
    let report = Report {
        remote: up.remote.clone(),
        branch,
        named: naming,
        beside: beside.as_ref().map(|b| b.now.clone()),
        ..Report::default()
    };
    let mut run = Run {
        key,
        own,
        up,
        report,
        f,
        one: Some(one),
        ask,
        heads: Vec::new(),
    };
    // What a killed sync left behind stands in the way of the fetch too.
    run.drop_copy(&run.copy_place()?);
    run.report.ignored = ignored(&run.f, &run.own)?;
    let before = sessions::standing(run.f.p);
    if beside.is_none() {
        if let Err(e) = run.commit_first() {
            return Err(told_with(e, &run.report.unfinished));
        }
    }
    let exchanged = {
        let _may = crate::gitx::may_fetch();
        match &beside {
            Some(beside) => run.carry_beside(beside),
            None => run.exchange(say),
        }
    };
    // Also after a "no": what came is in the logs. What cannot be taken in now is by the next command.
    let _ = events::rebuild::run(run.f.p);
    let _ = events::takein::run(run.f.p);
    exchanged.map_err(|e| told_with(e, &run.report.unfinished))?;
    sessions::settle(run.f.p, &before, &run.report.joined);
    crate::rulefiles::watch::keep_branch(&p, Some(&run.report.branch));
    let mut report = run.report;
    if report.beside.is_none() {
        report.commit = run.f.must(&["rev-parse", "--short", "HEAD"])?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_only_grows() {
        assert!(begins(&[], &["a"]));
        assert!(begins(&["a"], &["a", "b"]));
        assert!(!begins(&["a", "b"], &["a"]));
        assert!(!begins(&["x"], &["a", "b"]));
    }

    #[test]
    fn the_line_where_two_logs_part_is_named_by_its_number() {
        let here = ["{\"seq\":1}", "{\"seq\":2,\"x\":1}"];
        assert_eq!(seq_of(here.get(1), 1), "2");
        assert_eq!(seq_of(Some(&"no json"), 4), "5");
    }
}
