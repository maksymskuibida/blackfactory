//! A sync while another branch than the state's is checked out, or none and a file is in the
//! way of using that one. The lines of the logs here go to the state branch
//! and are joined there as those of a waiting branch are, with the same checks. The logs here become the joined ones, so
//! this machine goes on where it is and gives no line up. Nothing is committed on the branch checked out, and no other
//! file of it is carried: the report names those of the factory that differ.

use super::report::Short;
use super::sides::{begins, is_history};
use super::{Rewritten, Run, MOVE_MS, RETRIES};
use crate::events::Place;
use crate::hook::shape;
use crate::log::lines::{lacking, seals};
use crate::log::place::log_at;
use crate::project::kept;
use crate::refusal::{from_key, R};
use crate::remote::compare::{held, uncommitted};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::{apart, join, notice, shown_dir, shown_name, taken, waiting, Factory};
use crate::store::{layout, Project};
use crate::strings::t;
use crate::{events, gitx, util};
use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

/// Where a sync takes the lines from, when that is not the state branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Beside {
    /// The state branch.
    pub state: String,
    /// The branch checked out, or the words for none.
    pub now: String,
    /// No branch is checked out, so the state branch is used when no file is in the way ([`super::attach`]).
    pub on_none: bool,
}

/// What a sync that is not on the state branch commits: single files by their text, and those that are taken from the disk.
#[derive(Default)]
struct Entries {
    texts: Vec<String>,
    files: Vec<String>,
    /// The configuration, with the state branch in it.
    config: Option<String>,
}

/// Whether the joined log holds all that lies here: the same bytes at its beginning, or each line by its first seal.
pub(super) fn gives_back(here: &[u8], joined: &str) -> bool {
    if joined.as_bytes().starts_with(here) {
        return true;
    }
    let Ok(here) = std::str::from_utf8(here) else {
        return false;
    };
    let all = here.lines().filter(|l| !l.trim().is_empty()).count();
    all > 0 && seals(Some(here)).len() == all && lacking(Some(joined), Some(here)) == 0
}

/// The logs of the flow that lie here, or that a head in the state folder knows, by their path in the repository.
fn logs_here(f: &Factory) -> Vec<(String, Project, Place)> {
    let intents = layout::intents_of(&f.p.root).into_iter();
    let intents = intents.filter_map(|(s, i)| f.p.clone().with_intent(&s, &i).ok());
    let intents = intents.map(|q| (q, Place::Intent));
    let all = std::iter::once((f.p.clone(), Place::Workspace)).chain(intents);
    all.filter(|(q, place)| {
        *place == Place::Workspace || !shape::of_log(&place.log_path(q)).is_closed()
    })
    .filter_map(|(q, place)| {
        let path = place.log_path(&q);
        let below = path.strip_prefix(&f.p.root).ok()?.to_string_lossy();
        Some((format!("{}{below}", f.prefix), q, place))
    })
    .collect()
}

/// The logs here that hold fewer lines than this machine's head counts, each with what is wrong and the copy that holds the
/// missing lines, if a step made one. A machine without the key counts none. One that cannot be read is left to the
/// commands that rest on it.
pub(super) fn short(f: &Factory) -> Vec<Short> {
    if crate::reader::is_reader(f.p) {
        return Vec::new();
    }
    let one = |(log, p, place): (String, Project, Place)| {
        let head = events::read_head_at(&p, place)?;
        let text = text_here(&p, place);
        let lines = text.split(|b| *b == b'\n').filter(|l| !l.is_empty());
        if lines.count() as u64 >= head.count {
            return None;
        }
        let found = events::load_whole(&p, place).ok()?;
        let is_short = crate::log::damage::is_short(&p, place, &found);
        let why = found.head_error.filter(|_| is_short)?;
        Some(Short {
            log,
            why,
            last: head.last_hash,
            is_over: false,
        })
    };
    logs_here(f).into_iter().filter_map(one).collect()
}

fn text_here(p: &Project, place: Place) -> Vec<u8> {
    let text = events::whole_text(p, place).map(|(text, _)| text);
    text.unwrap_or_default()
}

/// The logs that are short after a sync, and those of `before` that are not any more, though the last line that this machine
/// counted did not come back: the lines of the remote took its place, and nothing else says that it is gone.
pub(super) fn short_after(f: &Factory, before: Vec<Short>) -> Vec<Short> {
    let mut out = short(f);
    let here = logs_here(f);
    for mut one in before {
        if out.iter().any(|now| now.log == one.log) {
            continue;
        }
        let Some((_, p, place)) = here.iter().find(|(log, ..)| *log == one.log) else {
            continue;
        };
        let text = text_here(p, *place);
        let text = String::from_utf8_lossy(&text);
        // A line that a join wrote anew keeps its first seal.
        let is_last = |l: &str| {
            let line: serde_json::Value = serde_json::from_str(l).unwrap_or_default();
            line["h"] == one.last.as_str()
        };
        if !text.lines().any(is_last) && !seals(Some(&text)).contains(&one.last) {
            one.is_over = true;
            out.push(one);
        }
    }
    out
}

/// The bytes of a log here, none when there is no such file. One that is there and cannot be read is a "no": taken for an
/// empty one, it would be written over.
fn bytes_here(file: &Path, path: &str) -> R<Vec<u8>> {
    match fs::read(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => {
            let of = [("path", path), ("why", &e.to_string())];
            Err(from_key("sync.refuse.log_unread", &of))
        }
        Ok(bytes) => Ok(bytes),
    }
}

/// The logs here with lines that the remote's state branch lacks, as of the last fetch.
pub(in crate::remote) fn unsent(f: &Factory, tracking: &str) -> R<Vec<String>> {
    let mut out = Vec::new();
    for (path, q, place) in logs_here(f) {
        let here = fs::read(place.log_path(&q)).unwrap_or_default();
        let here = String::from_utf8_lossy(&here).into_owned();
        if lacking(f.blob(tracking, &path)?.as_deref(), Some(&here)) > 0 {
            out.push(path);
        }
    }
    Ok(out)
}

/// The logs as they come out of it, and the commit that holds them.
struct Aim {
    commit: String,
    logs: Rewritten,
}

impl Run<'_, '_> {
    /// Carry the lines, and once more after a fetch when the remote moved in between.
    pub(super) fn carry_beside(&mut self, beside: &Beside) -> R<()> {
        let urls = notice::push_urls(&self.f, &self.up.remote)?;
        let mut tries = 0;
        loop {
            let Some(tip) = self.fetch()? else {
                let of = [
                    ("state", beside.state.as_str()),
                    ("remote", &self.up.remote),
                ];
                return Err(from_key("sync.refuse.no_state_there", &of));
            };
            self.guard_moved(&tip)?;
            gitx::time_for(MOVE_MS)?;
            let aim = self.with_every_log(|run| run.move_logs(&tip))?;
            if !aim.logs.is_empty() {
                self.told_of(&aim.logs);
                self.f.p.write_guard()?;
            }
            self.report.stays = self.stays(&aim.commit)?;
            self.report.commit = self.f.must(&["rev-parse", "--short", &aim.commit])?;
            if aim.commit == tip {
                return Ok(());
            }
            let went = self.count(&tip, &aim.commit)?;
            self.report.first_push = !notice::told_before(&self.f, &self.up, &urls)?;
            if self.ask.waiting {
                self.push_waiting(&aim.commit, None)?;
                return self.pushed(went, &urls);
            }
            let spec = format!("{}:{}", aim.commit, self.up.merge);
            let pushed = self.f.git_remote(&[
                "push",
                "--porcelain",
                "--no-follow-tags",
                "--no-signed",
                &self.up.remote,
                &spec,
            ])?;
            if pushed.ok {
                self.follow(&beside.state, &aim.commit)?;
                return self.pushed(went, &urls);
            }
            let seen = self.listing()?;
            let there = waiting::refs(&seen.stdout).remove(&self.up.merge);
            let moved = seen.ok && there != Some(tip);
            if moved && tries < RETRIES {
                tries += 1;
                continue;
            }
            let refused = pushed.stdout.lines().filter(|l| l.starts_with('!'));
            let refused = refused.collect::<Vec<_>>().join("\n");
            let why = format!("{refused}\n{}", pushed.stderr);
            if seen.ok && !moved {
                self.push_waiting(&aim.commit, Some(why.trim().to_string()))?;
                return self.pushed(went, &urls);
            }
            let of = [("remote", self.up.remote.as_str()), ("why", why.trim())];
            return Err(from_key("sync.refuse.push", &of));
        }
    }

    /// The commit that carries what is here on top of `tip`. The locks of every log are held.
    pub(super) fn aim_beside(&mut self, tip: &str) -> R<String> {
        self.move_logs(tip).map(|aim| aim.commit)
    }

    /// Join the logs here with those of `tip`, and put the joined ones here. The locks of every log are held.
    fn move_logs(&mut self, tip: &str) -> R<Aim> {
        // Where the remote has no factory yet, all of it goes in one commit, and what else differs here plays no part.
        let is_first = self.f.blob(tip, &self.config_path())?.is_none();
        let base = match self.f.commit_of("HEAD")?.filter(|_| !is_first) {
            Some(head) => {
                let base = match apart::meet(&self.f, &head, tip)? {
                    // The state branch has a history of its own, and each line is known by its seal.
                    None if apart::are(&self.f, &head, tip)? => Some(apart::first(&self.f)?),
                    base => base,
                };
                let Some(base) = base else {
                    let command = t(
                        "rebuild.command.unshallow",
                        &[
                            ("top", &shown_dir(&self.f.top)),
                            ("remote", &shown_name(&self.up.remote)),
                        ],
                    );
                    return Err(from_key("sync.refuse.shallow", &[("command", &command)]));
                };
                base
            }
            None => tip.to_string(),
        };
        let head = self.commit_beside(&base, tip)?;
        for path in self.between(&base, &head)? {
            let (was, now) = (self.f.blob(&base, &path)?, self.f.blob(&head, &path)?);
            if let Some(seq) = self.bad_new(&path, was.as_deref(), now.as_deref()) {
                let of = [("path", path.as_str()), ("seq", &seq.to_string())];
                return Err(from_key("join.refuse.seal_here", &of));
            }
        }
        self.guard_fetched(&base, &head, tip)?;
        let (commit, mut logs) = match head == base {
            true => (tip.to_string(), Rewritten::new()),
            false => {
                let onto = self.rebased(&base, &head, tip, None)?;
                (onto.aim, onto.logs)
            }
        };
        // On top, where no text of the other side can stand against it.
        let commit = self.with_the_name(&commit)?;
        let came = self.between(&head, &commit)?;
        self.with_taken_there(&mut logs, &head, &commit, &came)?;
        let carried = logs_here(&self.f).into_iter().map(|(path, ..)| path);
        let carried: BTreeSet<String> = carried.collect();
        let mut new: Vec<(PathBuf, String)> = Vec::new();
        let all = ["ls-tree", "-r", "-z", "--name-only", "--full-tree", &commit];
        for path in self.f.list(&all)? {
            let Some((q, place)) = log_at(&self.f, &path) else {
                continue;
            };
            // Its lines did not go along, so the joined log lacks them: the file stays as it is.
            if self.report.ignored.contains(&path) {
                logs.remove(&path);
                continue;
            }
            let text = self.f.blob_whole(&format!("{commit}:{path}"))?;
            let text = text.unwrap_or_default();
            if is_history(place, &lines(Some(&text))) {
                logs.remove(&path);
                continue;
            }
            let file = place.log_path(&q);
            let bytes = bytes_here(&file, &path)?;
            let here = String::from_utf8_lossy(&bytes).into_owned();
            let (old, now) = (lines(Some(&here)), lines(Some(&text)));
            if old == now {
                logs.remove(&path);
                continue;
            }
            // `logs_here` left it out, so nothing of it is in the joined log. A text with no line break counts too.
            if !carried.contains(&path) && !bytes.trim_ascii().is_empty() {
                return Err(from_key("sync.refuse.log_strange", &[("path", &path)]));
            }
            if !begins(&old, &now) && !logs.contains_key(&path) {
                logs.insert(path, join::instead(&place.show(&q), &here, &text));
            }
            let came = lacking(Some(&here), Some(&text));
            if came > 0 {
                *self.report.came.entry(Kind::Log).or_insert(0) += came;
            }
            new.push((file, text));
        }
        for (file, text) in &new {
            if !gives_back(&fs::read(file).unwrap_or_default(), text) {
                kept::keep_whole(self.f.p, file)?;
            }
        }
        // As for the files of a sync on the state branch: the head goes back to what both sides began with, and the
        // lines after it are taken in with their quick copies.
        self.put_heads(&logs, |l| &l.common)?;
        for (file, text) in new {
            if let Some(dir) = file.parent() {
                fs::create_dir_all(dir)?;
            }
            util::atomic_write(&file, text.as_bytes())?;
        }
        self.move_ended(&logs)?;
        Ok(Aim { commit, logs })
    }

    /// A commit on `base`, which no branch holds, with the logs as they lie here and nothing else, but where `tip` has no
    /// factory yet: then all of its own files go. `base` itself when nothing differs.
    fn commit_beside(&mut self, base: &str, tip: &str) -> R<String> {
        let mut entries = Vec::new();
        for (path, q, place) in logs_here(&self.f) {
            if !self.key || self.report.ignored.contains(&path) {
                continue;
            }
            self.guard_beside(&path, &q, place, tip)?;
            let file = place.log_path(&q);
            if !file.is_file() {
                continue;
            }
            let blob = self.f.must(&["hash-object", "-w", "--", &path])?;
            let text = self.f.blob_whole(&blob)?.unwrap_or_default();
            self.guard_ends(&path, &text)?;
            if self.f.blob_whole(&format!("{base}:{path}"))?.as_ref() != Some(&text) {
                entries.push(format!("100644,{blob},{path}"));
            }
        }
        let mut all = Entries {
            texts: entries,
            files: self.files_beside(tip)?,
            config: None,
        };
        if !all.files.is_empty() {
            all.config = self.named_config(tip)?;
        }
        if all.texts.is_empty() && all.files.is_empty() {
            return Ok(base.to_string());
        }
        self.commit_apart(base, &all)
    }

    /// Commit these on `base` with an index of its own.
    fn commit_apart(&self, base: &str, all: &Entries) -> R<String> {
        let at = std::env::temp_dir().join(format!("bf-sync-{}", util::random_hex(8)?));
        fs::create_dir(&at)?;
        let list: String = all.files.iter().map(|p| format!("{p}\0")).collect();
        fs::write(at.join("list"), list)?;
        fs::write(at.join("config"), all.config.as_deref().unwrap_or_default())?;
        let done = self.commit_entries(&at, base, all);
        let _ = fs::remove_dir_all(&at);
        done
    }

    pub(super) fn config_path(&self) -> String {
        self.f.config_path()
    }

    /// A commit on `on` whose configuration names the state branch, or `on` itself when it does or this sync names none.
    pub(super) fn with_the_name(&self, on: &str) -> R<String> {
        let config = self.named_config(on)?;
        if config.is_none() {
            return Ok(on.to_string());
        }
        let entries = Entries {
            config,
            ..Entries::default()
        };
        self.commit_apart(on, &entries)
    }

    /// The factory's own files here besides the logs, where `tip` has no factory yet. Of those outside its folder only the
    /// ones that `tip` lacks go: a change to another one belongs to the branch that is checked out.
    fn files_beside(&mut self, tip: &str) -> R<Vec<String>> {
        let config = self.config_path();
        if self.f.blob(tip, &config)?.is_some() {
            return Ok(Vec::new());
        }
        let mut all: BTreeSet<String> = held(&self.f, &self.own)?.into_iter().collect();
        all.extend(uncommitted(&self.f, &self.own)?.into_keys());
        let there = ["ls-tree", "-r", "-z", "--name-only", "--full-tree", tip];
        let there: BTreeSet<String> = self.f.list(&there)?.into_iter().collect();
        let folder = format!("{}factory/", self.f.prefix);
        all.retain(|path| {
            let kind = self.own.kind(path);
            kind.is_some_and(|kind| kind != Kind::Log)
                && (path.starts_with(&folder) || !there.contains(path))
                && self.f.top.join(path).symlink_metadata().is_ok()
        });
        // `bf init` writes the ignore file and the person commits it. In a workspace it goes along.
        if apart::is_workspace(&self.f) {
            let ignore = format!("{}.gitignore", self.f.prefix);
            let is_here = self.f.top.join(&ignore).is_file();
            if is_here && !there.contains(&ignore) && self.f.blob("HEAD", &ignore)?.is_some() {
                all.insert(ignore);
            }
        }
        let stay = crate::rulefiles::carry::held(self.f.p, all.iter())?;
        all.retain(|path| !stay.contains(path));
        self.report.rules_update = crate::rulefiles::carry::taken_up_alone(self.f.p, &stay)?;
        self.report.rules_held = stay;
        Ok(all.into_iter().collect())
    }

    /// The configuration that names the state branch, for the commit: its text here where `tip` has no factory yet, else the
    /// one of `tip`. None when this sync names no branch, or the text names it already.
    fn named_config(&self, tip: &str) -> R<Option<String>> {
        let Some(name) = &self.name else {
            return Ok(None);
        };
        let path = self.config_path();
        let there = self.f.blob_whole(&format!("{tip}:{path}"))?;
        let text = match &there {
            Some(text) => text.clone(),
            None => fs::read_to_string(layout::config_file(&self.f.p.root))?,
        };
        let named = super::state_branch::with_name(&text, name, self.picked);
        if there.as_ref() == Some(&named) {
            return Ok(None);
        }
        Ok(Some(named))
    }

    /// What lies in `at` stands in for the texts that nothing here holds: the list of the files and the configuration.
    fn commit_entries(&self, at: &Path, base: &str, entries: &Entries) -> R<String> {
        let index = &at.join("index");
        let own = |args: &[&str]| -> R<String> {
            let o = gitx::run_at_index(&self.f.top, index, args)?;
            match o.ok {
                true => Ok(o.stdout),
                false => Err(from_key("sync.refuse.blocked", &[("why", &o.stderr)])),
            }
        };
        own(&["read-tree", base])?;
        if !entries.files.is_empty() {
            let from = format!("--pathspec-from-file={}", at.join("list").display());
            own(&[
                "--literal-pathspecs",
                "add",
                "-f",
                &from,
                "--pathspec-file-nul",
            ])?;
        }
        for entry in &entries.texts {
            own(&["update-index", "--add", "--cacheinfo", entry])?;
        }
        if entries.config.is_some() {
            let file = at.join("config").to_string_lossy().into_owned();
            let blob = self
                .f
                .must(&["hash-object", "-w", "--no-filters", "--", &file])?;
            let entry = format!("100644,{blob},{}", self.config_path());
            own(&["update-index", "--add", "--cacheinfo", &entry])?;
        }
        let tree = own(&["write-tree"])?;
        if tree == self.f.must(&["rev-parse", &format!("{base}^{{tree}}")])? {
            return Ok(base.to_string());
        }
        let message = t("sync.commit.message", &[]);
        self.f
            .must(&["commit-tree", &tree, "-p", base, "-m", &message])
    }

    /// The "no" for a log here that lacks lines which `tip` lacks too: some that this machine's head counts, or some that the
    /// last commit here holds. When the remote has them, as after a switch to an older branch, they come back with the join.
    /// What stands behind the last line break is taken away, as the next append would.
    fn guard_beside(&mut self, path: &str, q: &Project, place: Place, tip: &str) -> R<()> {
        let file = place.log_path(q);
        let bytes = bytes_here(&file, path)?;
        let whole = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        let text = String::from_utf8_lossy(&bytes[..whole]).into_owned();
        let (here, there) = (Some(text.as_str()), self.f.blob(tip, path)?);
        let there = there.as_deref();
        if let Some(head) = events::read_head_at(q, place).filter(|h| h.count > 0) {
            let counted = |text: Option<&str>| {
                let line = lines(text).get(head.count as usize - 1).copied();
                let line = line.and_then(|l| serde_json::from_str::<serde_json::Value>(l).ok());
                line.is_some_and(|e| e["h"] == head.last_hash.as_str())
            };
            if !counted(here) && !counted(there) {
                return Err(self.log_cut(path));
            }
        }
        let held = self.f.blob("HEAD", path)?;
        let known: BTreeSet<String> = &seals(here) | &seals(there);
        if !seals(held.as_deref()).is_subset(&known)
            && !taken::here(&self.f, path, held.as_deref(), here)?
        {
            return Err(self.log_cut(path));
        }
        let rest = &bytes[whole..];
        if !rest.is_empty() && serde_json::from_slice::<serde_json::Value>(rest).is_err() {
            kept::keep_whole(self.f.p, &file)?;
            let open = fs::OpenOptions::new().write(true).open(&file)?;
            open.set_len(whole as u64)?;
            self.report.unfinished.push(path.to_string());
        }
        Ok(())
    }

    /// The files that this machine's waiting branch holds from an earlier sync and that the commits up to `head`, which take
    /// its place, do not hold as well, with the commit it stood at. A sync on the state branch sends all that this machine
    /// has, so only one from another branch leaves some behind. Of a log only a line that is lacking counts.
    pub(super) fn replaced_by(&self, head: &str, branch: &str) -> R<(Vec<String>, String)> {
        let none = (Vec::new(), String::new());
        if self.report.beside.is_none() {
            return Ok(none);
        }
        let tracking = waiting::tracking(&self.up, branch);
        let Some(was) = self.f.commit_of(&tracking)? else {
            return Ok(none);
        };
        if self.is_in(&was, head)? {
            return Ok(none);
        }
        let meet = self.f.git(&["merge-base", &was, head])?;
        let base = if meet.ok { &meet.stdout } else { head };
        let there: BTreeSet<String> = self.between(head, &was)?.into_iter().collect();
        let mut out = Vec::new();
        for path in self.between(base, &was)? {
            let is_lost = there.contains(&path)
                && (self.own.kind(&path) != Some(Kind::Log)
                    || lacking(
                        self.f.blob(head, &path)?.as_deref(),
                        self.f.blob(&was, &path)?.as_deref(),
                    ) > 0);
            if is_lost {
                out.push(path);
            }
        }
        let was = self.f.must(&["rev-parse", "--short", &was])?;
        Ok((out, was))
    }

    /// The factory's own files that were changed on this side, are no logs, and differ from what the state branch holds now.
    fn stays(&self, aim: &str) -> R<Vec<String>> {
        let mut changed: BTreeSet<String> = uncommitted(&self.f, &self.own)?.into_keys().collect();
        if self.f.commit_of("HEAD")?.is_some() {
            let base = match apart::meet(&self.f, "HEAD", aim)? {
                Some(base) => base,
                None => self.empty()?,
            };
            changed.extend(self.between(&base, "HEAD")?);
        }
        let other = |p: &String| self.own.kind(p).is_some_and(|k| k != Kind::Log);
        let mut out = Vec::new();
        for path in changed.into_iter().filter(other) {
            let here = match self.f.top.join(&path).is_file() {
                true => Some(self.f.must(&["hash-object", "--", &path])?),
                false => None,
            };
            let there =
                self.f
                    .git(&["rev-parse", "--verify", "--quiet", &format!("{aim}:{path}")])?;
            if here != there.ok.then_some(there.stdout) {
                out.push(path);
            }
        }
        Ok(out)
    }

    /// The state branch of this clone goes along when it is only behind and no working copy stands on it, so that a switch
    /// to it finds the lines that this machine knows.
    fn follow(&self, state: &str, aim: &str) -> R<()> {
        self.f.must(&["update-ref", &self.up.tracking, aim])?;
        // With no branch checked out the next sync uses it where the head is, so it goes no further than that.
        if self.f.current_branch()?.is_none() {
            return Ok(());
        }
        let local = format!("refs/heads/{state}");
        let Some(was) = self.f.commit_of(&local)? else {
            return Ok(());
        };
        let is_out = super::attach::copy_on(&self.f, state)?.is_some();
        if !is_out && self.f.git(&["merge-base", "--is-ancestor", &was, aim])?.ok {
            self.f.must(&["update-ref", &local, aim, &was])?;
        }
        Ok(())
    }
}
