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
use crate::remote::compare::uncommitted;
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::{
    join, leave, notice, shown_dir, shown_name, taken, waiting, Factory, Upstream,
};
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

/// What the state branch tracks. A clone made of one branch may have no branch of that name. None with several remotes when
/// nothing says which one it is.
pub(in crate::remote) fn upstream(f: &Factory, state: &str) -> R<Option<Upstream>> {
    leave::upstream_of(f, state)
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
        let url = notice::push_url(&self.f, &self.up.remote)?;
        let mut tries = 0;
        loop {
            let Some(tip) = self.fetch()? else {
                let of = [
                    ("state", beside.state.as_str()),
                    ("remote", &self.up.remote),
                ];
                return Err(from_key("sync.refuse.no_state_there", &of));
            };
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
            self.report.first_push = !notice::told_before(&self.f, &self.up, &url)?;
            if self.ask.waiting {
                self.push_waiting(&aim.commit, None)?;
                return self.pushed(went, &url);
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
                return self.pushed(went, &url);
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
                return self.pushed(went, &url);
            }
            let of = [("remote", self.up.remote.as_str()), ("why", why.trim())];
            return Err(from_key("sync.refuse.push", &of));
        }
    }

    /// Join the logs here with those of `tip`, and put the joined ones here. The locks of every log are held.
    fn move_logs(&mut self, tip: &str) -> R<Aim> {
        let base = match self.f.commit_of("HEAD")? {
            Some(head) => {
                let meet = self.f.git(&["merge-base", &head, tip])?;
                let shallow = ["rev-parse", "--is-shallow-repository"];
                if !meet.ok && self.f.must(&shallow)? == "true" {
                    let command = t(
                        "rebuild.command.unshallow",
                        &[
                            ("top", &shown_dir(&self.f.top)),
                            ("remote", &shown_name(&self.up.remote)),
                        ],
                    );
                    return Err(from_key("sync.refuse.shallow", &[("command", &command)]));
                }
                if !meet.ok {
                    return Err(from_key("sync.refuse.unrelated", &[]));
                }
                meet.stdout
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

    /// A commit on `base`, which no branch holds, with the logs as they lie here and nothing else. `base` itself when they
    /// are the same.
    fn commit_beside(&mut self, base: &str, tip: &str) -> R<String> {
        let mut entries = Vec::new();
        for (path, q, place) in logs_here(&self.f) {
            if self.report.ignored.contains(&path) {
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
        if entries.is_empty() {
            return Ok(base.to_string());
        }
        let at = std::env::temp_dir().join(format!("bf-sync-{}", util::random_hex(8)?));
        fs::create_dir(&at)?;
        let done = self.commit_entries(&at.join("index"), base, &entries);
        let _ = fs::remove_dir_all(&at);
        done
    }

    fn commit_entries(&self, index: &Path, base: &str, entries: &[String]) -> R<String> {
        let own = |args: &[&str]| -> R<String> {
            let o = gitx::run_at_index(&self.f.top, index, args)?;
            match o.ok {
                true => Ok(o.stdout),
                false => Err(from_key("sync.refuse.blocked", &[("why", &o.stderr)])),
            }
        };
        own(&["read-tree", base])?;
        for entry in entries {
            own(&["update-index", "--add", "--cacheinfo", entry])?;
        }
        let tree = own(&["write-tree"])?;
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
            let base = self.f.must(&["merge-base", "HEAD", aim])?;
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
