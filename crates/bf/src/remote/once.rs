//! The files that are written once (`log::once`), held against git before a sync sends anything: git knows what each of
//! them held first.

use super::compare::{over, uncommitted};
use super::own::{Kind, Own};
use super::{behind_a_copy, leave, shown_dir, Factory, Upstream};
use crate::events::{read_head_at, Place};
use crate::hook::shape;
use crate::log::kinds::lead::LET_GO;
use crate::log::once::{is_let_go, name_of, shown_intent, state_of, GONE};
use crate::refusal::{refuse_owned, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A file that is written once and is no longer what it was.
pub struct Changed {
    /// The intent and the name of the file: `main/rc-00012`. Two intents may each have a `rc-00012`.
    pub name: String,
    /// The path in the repository, and the same from the top of the factory's project.
    path: String,
    pub rel: String,
    /// The project on the intent that the file belongs to.
    pub of: Project,
    /// The commit that holds what it was, git's id of that text, and what it said, in words.
    commit: String,
    pub lost: String,
    pub was: String,
    /// What it is now, as `state_of` gives it.
    pub state: String,
    /// For a receipt that a killed process left unfinished: when the file became what it is, in seconds.
    cut_off: Option<u64>,
}

/// What this machine told of such files, in the state folder. Words from before then are not about it: the human could
/// not know what they let go.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Told(BTreeMap<String, Telling>);

#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Telling {
    state: String,
    lost: String,
    /// How many lines each log had then, by the name that a message of the human is found under.
    logs: BTreeMap<String, u64>,
}

impl Told {
    fn file(p: &Project) -> PathBuf {
        p.state_dir().join("once-told.json")
    }

    fn read(p: &Project) -> Told {
        let text = std::fs::read_to_string(Told::file(p)).ok();
        text.and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Keep what is told now. What was told before of the same file as it is now stays, with its time.
    fn write(p: &Project, all: &[Changed]) -> R<()> {
        let before = Told::read(p);
        let logs = lengths(p);
        let now = all.iter().map(|c| {
            let same = before.0.get(&c.path).filter(|t| t.is_of(c)).cloned();
            let telling = same.unwrap_or_else(|| Telling {
                state: c.state.clone(),
                lost: c.lost.clone(),
                logs: logs.clone(),
            });
            (c.path.clone(), telling)
        });
        let now = Told(now.collect());
        // A file that is back is told of no more, and when it goes again, the words of the first time are too old.
        if now.0.is_empty() && before.0.is_empty() {
            return Ok(());
        }
        std::fs::create_dir_all(p.state_dir())?;
        crate::util::atomic_write(&Told::file(p), serde_json::to_string(&now)?.as_bytes())?;
        Ok(())
    }
}

impl Telling {
    fn is_of(&self, c: &Changed) -> bool {
        self.state == c.state && self.lost == c.lost
    }
}

pub(super) fn lengths(p: &Project) -> BTreeMap<String, u64> {
    let count = |p: &Project, place| read_head_at(p, place).map_or(0, |h| h.count);
    let mut out = BTreeMap::from([("workspace".to_string(), count(p, Place::Workspace))]);
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if let Ok(q) = p.clone().with_intent(&space, &intent) {
            out.insert(format!("{space}/{intent}"), count(&q, Place::Intent));
        }
    }
    out
}

impl Changed {
    /// Whether a killed process left it unfinished, so that it never said anything.
    pub fn is_unfinished(&self) -> bool {
        self.cut_off.is_some()
    }

    /// Whether the message of the human at line `turn` of `log` came after this machine told of the file as it is now.
    pub fn was_told_before(&self, p: &Project, log: &str, turn: u64) -> bool {
        if let Some(since) = self.cut_off {
            // The words name the file, and nothing else ever lay there.
            return said_at(p, log, turn).is_some_and(|at| at >= since);
        }
        let told = Told::read(p);
        let telling = told.0.get(&self.path).filter(|t| t.is_of(self));
        telling.is_some_and(|t| turn > t.logs.get(log).copied().unwrap_or(0))
    }
}

/// The files of this machine that are written once and were changed or removed since, but for those that the human let
/// go as they are now. For `bf sync --let-go`.
pub fn changed(p: &Project) -> R<Vec<Changed>> {
    let mut out = unfinished(p);
    let Some(f) = Factory::open(p)? else {
        return Ok(out);
    };
    let branch = f.state_branch().or(f.current_branch()?);
    let up = match branch {
        Some(branch) => f.upstream(&branch)?,
        None => None,
    };
    let own = Own::read(&f)?;
    let changes = uncommitted(&f, &own)?;
    out.extend(since(&f, &own, up.as_ref(), &changes)?);
    Ok(out)
}

/// The receipts that a killed process left unfinished and that the human did not let go yet.
fn unfinished(p: &Project) -> Vec<Changed> {
    let mut out = Vec::new();
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        let Ok(of) = p.clone().with_intent(&space, &intent) else {
            continue;
        };
        if shape::of_log(&of.log_path()).is_closed() {
            continue;
        }
        // Without a log that verifies nobody knows what it names.
        let lines = counted(&of);
        if lines.is_empty() {
            continue;
        }
        let files = std::fs::read_dir(of.receipts_dir()).into_iter().flatten();
        for file in files.flatten().map(|e| e.path()) {
            let rel = of.layout.root_relative(&file);
            let Some(name) = name_of(&rel) else {
                continue;
            };
            let state = state_of(&file);
            if !crate::verify::kept::is_unfinished(&of, &lines, &file)
                || is_let_go(&lines, &rel, &state, None)
            {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&file) else {
                continue;
            };
            let since = meta.modified().ok();
            let since = since.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            out.push(Changed {
                name: format!("{}/{name}", shown_intent(&of)),
                was: t("sync.once.was.unfinished", &[]),
                cut_off: Some(since.map_or(u64::MAX, |d| d.as_secs())),
                lost: String::new(),
                path: String::new(),
                commit: String::new(),
                of: of.clone(),
                rel,
                state,
            });
        }
    }
    out
}

/// When the line `turn` of a log was written, in seconds. `log` is its name as `lengths` has it.
fn said_at(p: &Project, log: &str, turn: u64) -> Option<u64> {
    let (p, place) = match log.split_once('/') {
        Some((space, intent)) => (p.clone().with_intent(space, intent).ok()?, Place::Intent),
        None => (p.clone(), Place::Workspace),
    };
    let all = crate::events::load_whole(&p, place).ok()?.events;
    let line = all.iter().find(|l| l["seq"] == turn)?;
    crate::util::secs_of(line["at"].as_str()?)
}

/// The "no" of a sync for such a file.
pub(super) fn guard(
    f: &Factory,
    own: &Own,
    up: &Upstream,
    changes: &BTreeMap<String, Kind>,
) -> R<()> {
    let all = since(f, own, Some(up), changes)?;
    if crate::reader::holds_key(f.p) {
        Told::write(f.p, &all)?;
    }
    let Some(first) = all.first() else {
        return Ok(());
    };
    let part = |p: &str, of: &[(&str, &str)]| t(&format!("sync.once.{p}"), of);
    let mut said = vec![part("because", &[])];
    said.extend(all.iter().map(|c| {
        let key = if c.state == GONE { "gone" } else { "changed" };
        part(
            key,
            &[("name", &c.name), ("path", &c.path), ("was", &c.was)],
        )
    }));
    let mut steps = vec![part("tell", &[])];
    let mut names = Vec::new();
    for c in &all {
        let back = command_back(f, c, &mut names)?;
        let of = [
            ("name", &*c.name),
            ("command", &back.command),
            ("staged", &back.left),
        ];
        steps.push(part("back", &of));
    }
    steps.push(part("let_go", &[("name", &first.name)]));
    Err(refuse_owned(
        part("refused", &[("remote", &up.remote)]),
        said.join("\n"),
        steps,
        part("worked_when", &[]),
    ))
}

/// What git puts before a file of its index that it is told not to write or read here.
const SKIPPED: &str = "s";

/// What git says of a file in its index: the letter for how it looks at the file here, and the id of the text.
fn in_index(f: &Factory, path: &str) -> R<(String, Option<String>)> {
    let row = f.must(&["--literal-pathspecs", "ls-files", "-v", "-s", "--", path])?;
    let mut words = row.split_whitespace().map(str::to_string);
    Ok((words.next().unwrap_or_default(), words.nth(1)))
}

/// The command that puts a file back. Git does not touch one that it is told to skip, so that is taken off first.
/// `names` are those of the branches that the commands before it make.
fn command_back(f: &Factory, c: &Changed, names: &mut Vec<String>) -> R<leave::Way> {
    let (top, path) = (shown_dir(&f.top), shown_dir(c.path.as_ref()));
    let back = format!(
        "git -C {top} restore --source={} --staged --worktree -- {path}",
        c.commit
    );
    let back = match in_index(f, &c.path)?.0.eq_ignore_ascii_case(SKIPPED) {
        true => format!("git -C {top} update-index --no-skip-worktree -- {path} && {back}"),
        false => back,
    };
    let held = f.blob(&c.commit, &c.path)?;
    let copied = |then: &str| behind_a_copy(f, &c.path, held.as_deref(), then);
    let is_copied = !copied("").is_empty();
    let mut way = leave::in_front(f, &c.path, is_copied, names)?.before(&back);
    way.command = copied(&way.command);
    Ok(way)
}

/// The commits that a file is held against.
struct Sides<'f, 'a> {
    f: &'f Factory<'a>,
    /// The commit of the remote as of the last fetch, and the last one that both sides have.
    tip: Option<String>,
    base: Option<String>,
    /// The commits here that the remote lacks.
    unsent: String,
}

impl Sides<'_, '_> {
    fn of<'f, 'a>(f: &'f Factory<'a>, up: Option<&Upstream>) -> R<Sides<'f, 'a>> {
        let tip = match up {
            Some(up) => f.commit_of(&up.tracking)?,
            None => None,
        };
        let base = match &tip {
            Some(tip) => Some(f.git(&["merge-base", tip, "HEAD"])?)
                .filter(|o| o.ok)
                .map(|o| o.stdout.trim().to_string()),
            None => None,
        };
        let unsent = match &base {
            Some(base) => format!("{base}..HEAD"),
            None => "HEAD".to_string(),
        };
        Ok(Sides {
            f,
            tip,
            base,
            unsent,
        })
    }

    /// Every path that may hold such a change: one that no commit holds, one between the last common commit and the
    /// head, one in any commit between them, a merge too, and a file that both sides wrote under one name.
    fn paths(&self, own: &Own, changes: &BTreeMap<String, Kind>) -> R<BTreeSet<String>> {
        let once = |path: &String| own.kind(path) == Some(Kind::Other) && name_of(path).is_some();
        let names = ["--name-only", "-z", "--no-renames"];
        let list = |words: &[&str], filter: &str, commits: &[&str]| {
            let mut all = words.to_vec();
            all.extend(names);
            all.push(filter);
            all.extend(commits);
            self.f.list(&over(&all, &own.roots()))
        };
        let mut out: BTreeSet<String> = changes.keys().cloned().collect();
        let changed = "--diff-filter=MDT";
        // Without the full history git leaves out a side of a merge that nothing was taken of.
        let log = ["log", "--full-history", "-m", "--format="];
        out.extend(list(&log, changed, &[&self.unsent])?);
        if let Some(base) = &self.base {
            out.extend(list(&["diff"], changed, &[base, "HEAD"])?);
        }
        if let Some(tip) = &self.tip {
            let other = "--diff-filter=MT";
            out.extend(list(&["diff"], other, &[tip])?);
            out.extend(list(&["diff"], other, &[tip, "HEAD"])?);
        }
        out.retain(once);
        Ok(out)
    }

    /// The texts of the file that would be lost, each with a commit that holds it. `now`: the text that would be sent.
    fn lost(&self, path: &str, now: Option<&str>) -> R<Vec<(String, String)>> {
        let short = |c: &String| self.f.must(&["rev-parse", "--short", c]);
        let at_base = match &self.base {
            Some(base) if self.held(base, path)?.is_some() => Some(short(base)?),
            _ => None,
        };
        // Where no common commit holds it, the remote may have another one under the same name.
        let there = match &self.tip {
            Some(tip) if at_base.is_none() => Some(short(tip)?),
            _ => None,
        };
        // Each time a commit here added the file counts: two branches can both have written it before they met. A merge
        // only passes it on when one of its sides had it, and that side may be the remote's.
        let added = [
            "log",
            "--full-history",
            "-m",
            "--reverse",
            "--diff-filter=A",
            "--format=%h",
            &self.unsent,
        ];
        let added = self.f.must(&over(&added, &[path.to_string()]))?;
        let mut own = Vec::new();
        for commit in added.lines().filter(|c| !c.is_empty()) {
            let sides = self.f.must(&["rev-list", "--parents", "-n", "1", commit])?;
            let mut had = false;
            for side in sides.split_whitespace().skip(1) {
                had |= self.held(side, path)?.is_some();
            }
            if !had {
                own.push(commit.to_string());
            }
        }
        let mut out: Vec<(String, String)> = Vec::new();
        for commit in at_base.into_iter().chain(own).chain(there) {
            let Some(id) = self.held(&commit, path)? else {
                continue;
            };
            if Some(id.as_str()) != now && !out.iter().any(|(_, had)| *had == id) {
                out.push((commit, id));
            }
        }
        Ok(out)
    }

    /// The number and the time of each line of the intent's log that let a file go and that the last common commit holds. What they
    /// let go is sent, so they say nothing of a change after it.
    fn spent(&self, of: &Project) -> R<BTreeSet<(u64, String)>> {
        let Some(base) = &self.base else {
            return Ok(BTreeSet::new());
        };
        let log = of.layout.intent_git().join("log");
        let log = format!("{}{}", self.f.prefix, of.layout.root_relative(&log));
        let words = ["--literal-pathspecs", "grep", "-a", "-h", "-F", LET_GO];
        // It ends with a "no" when no line has the word.
        let found = self.f.git(&[&words[..], &[base, "--", &log]].concat())?;
        let lines = found.stdout.lines();
        let lines = lines.filter_map(|l| serde_json::from_str::<Value>(l).ok());
        let lines = lines.filter(|l| l["kind"] == LET_GO);
        Ok(lines.map(|l| numbered(&l)).collect())
    }

    /// The id of the text that a commit holds of the file.
    fn held(&self, commit: &str, path: &str) -> R<Option<String>> {
        let row = ["--literal-pathspecs", "ls-tree", commit, "--", path];
        let row = self.f.must(&row)?;
        Ok(row.split_whitespace().nth(2).map(str::to_string))
    }

    /// The ids of the texts that this sync may send, one of them none where the file may go. What git sees no change of goes
    /// as the last commit holds it, whatever lies here: git may have been told to look away. Any other file goes as it lies
    /// here. Where git was told to look away after a change was staged, its commands take now the text here and now the
    /// one in the index, and none of them may lose anything.
    fn sent(&self, path: &str, changes: &BTreeMap<String, Kind>) -> R<Vec<Option<String>>> {
        if !changes.contains_key(path) {
            return Ok(vec![self.held("HEAD", path)?]);
        }
        let mut out = vec![self.here(path)?];
        let (tag, id) = in_index(self.f, path)?;
        // A small letter says "assume unchanged", and an S "skip the working copy". What is skipped may stay as the last
        // commit has it.
        let is_skipped = tag.eq_ignore_ascii_case(SKIPPED);
        if is_skipped || tag.starts_with(|c: char| c.is_lowercase()) {
            out.push(id);
        }
        if is_skipped {
            out.push(self.held("HEAD", path)?);
        }
        Ok(out)
    }

    /// The id that git would give the text here, or none for what git would not take in. A link is no text of the
    /// engine's, wherever it leads, and neither is what lies behind one or in a repository of its own.
    fn here(&self, path: &str) -> R<Option<String>> {
        let folders = Path::new(path).ancestors().skip(1);
        let mut folders = folders.filter(|x| !x.as_os_str().is_empty());
        let is_file = std::fs::symlink_metadata(self.f.top.join(path)).is_ok_and(|m| m.is_file());
        if !is_file || folders.any(|x| self.is_apart(x)) {
            return Ok(None);
        }
        // A file that the index lacks and git is told to ignore stays out of the commit.
        let known = ["--literal-pathspecs", "ls-files", "--", path];
        if self.f.must(&known)?.is_empty() && self.f.git(&["check-ignore", "-q", "--", path])?.ok {
            return Ok(None);
        }
        self.f.must(&["hash-object", "--", path]).map(Some)
    }

    /// Whether git takes in nothing of what lies in a folder: it is a link, or the index holds it as a repository of its
    /// own.
    fn is_apart(&self, folder: &Path) -> bool {
        let name = folder.to_string_lossy();
        let git = |words: &[&str]| self.f.git(words).ok().filter(|o| o.ok);
        // Only what is an entry itself has an id there, and a folder of files has none.
        let is_entry = || git(&["rev-parse", "--quiet", "--verify", &format!(":{name}")]).is_some();
        let row = || git(&["--literal-pathspecs", "ls-files", "-s", "--", &name]);
        let is_repository = || row().is_some_and(|o| o.stdout.starts_with("160000 "));
        self.f.top.join(folder).is_symlink() || (is_entry() && is_repository())
    }

    /// The state of the file as it is sent, for the line that lets it go.
    fn state(&self, path: &str, sent: Option<&str>) -> R<String> {
        let file = self.f.top.join(path);
        Ok(match sent {
            None if file.is_symlink() => state_of(&file),
            None => GONE.to_string(),
            Some(id) if self.here(path)?.as_deref() == Some(id) => state_of(&file),
            // Only the commit has this text.
            Some(id) => ["git", id].join(":"),
        })
    }
}

fn since(
    f: &Factory,
    own: &Own,
    up: Option<&Upstream>,
    changes: &BTreeMap<String, Kind>,
) -> R<Vec<Changed>> {
    if f.commit_of("HEAD")?.is_none() {
        return Ok(Vec::new());
    }
    let sides = Sides::of(f, up)?;
    let mut out = Vec::new();
    let mut logs: BTreeMap<String, Option<Vec<Value>>> = BTreeMap::new();
    for path in sides.paths(own, changes)? {
        let mut losses = Vec::new();
        for now in sides.sent(&path, changes)? {
            for (commit, lost) in sides.lost(&path, now.as_deref())? {
                losses.push((sides.state(&path, now.as_deref())?, commit, lost));
            }
        }
        if losses.is_empty() {
            continue;
        }
        let Some((of, rel)) = intent_of(f, &path) else {
            continue;
        };
        let intent = shown_intent(&of);
        if !logs.contains_key(&intent) {
            // A run of the earlier flow is history, and what is taken away of it has rules of its own.
            let lines = match shape::of_log(&of.log_path()).is_closed() {
                true => None,
                false => {
                    let mut lines = counted(&of);
                    let spent = sides.spent(&of)?;
                    lines.retain(|l| !spent.contains(&numbered(l)));
                    Some(lines)
                }
            };
            logs.insert(intent.clone(), lines);
        }
        let Some(lines) = &logs[&intent] else {
            continue;
        };
        let is_open =
            |(state, _, id): &(String, String, String)| !is_let_go(lines, &rel, state, Some(id));
        // One at a time: the human is told of each text that goes.
        let Some((state, commit, lost)) = losses.into_iter().find(is_open) else {
            continue;
        };
        let held = f.blob_whole(&format!("{commit}:{path}"))?;
        out.push(Changed {
            name: format!("{intent}/{}", name_of(&path).unwrap_or(&path)),
            was: said_in(&path, &held.unwrap_or_default()),
            lost,
            of,
            rel,
            path,
            commit,
            state,
            cut_off: None,
        });
    }
    Ok(out)
}

/// What tells a line of a log from every other one: its number, and its time, because a log that the human took back can
/// give a number again.
fn numbered(line: &Value) -> (u64, String) {
    let at = line["at"].as_str().unwrap_or("").to_string();
    (line["seq"].as_u64().unwrap_or(0), at)
}

/// The lines of the intent's log that count. A machine without the key cannot tell which do, and a log that does not
/// verify lets nothing go.
fn counted(p: &Project) -> Vec<Value> {
    if !crate::reader::holds_key(p) {
        return Vec::new();
    }
    let log = crate::events::load_whole(p, Place::Intent);
    let log = log.ok().filter(|l| l.chain_ok && l.head_error.is_none());
    let counts = |l: &Value| l[crate::events::UNSEALED] != true;
    let lines = log.map(|l| l.events).unwrap_or_default();
    lines.into_iter().filter(counts).collect()
}

/// The project on the intent that the file belongs to, and the path from the top of the project.
fn intent_of(f: &Factory, path: &str) -> Option<(Project, String)> {
    let rel = path.strip_prefix(&f.prefix)?;
    let (folder, _) = rel.rsplit_once('/')?;
    let (intent, _) = folder.rsplit_once('/')?;
    let log = format!("{}{intent}/log/events.jsonl", f.prefix);
    let (of, _) = crate::log::place::log_at(f, &log)?;
    Some((of, rel.to_string()))
}

/// What a file said, in words.
fn said_in(path: &str, text: &str) -> String {
    if !path.ends_with(".toml") || !path.contains("/receipts/") {
        return t("sync.once.was.evidence", &[]);
    }
    let v: Value = toml::from_str(text).unwrap_or_default();
    let of = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let key = match v["exit"].as_i64() {
        Some(0) => "passed",
        Some(_) => "failed",
        None => "unread",
    };
    let values = [("check", of("check")), ("at", of("at"))];
    let values = [
        ("check", values[0].1.as_str()),
        ("at", values[1].1.as_str()),
    ];
    t(&format!("sync.once.was.{key}"), &values)
}
