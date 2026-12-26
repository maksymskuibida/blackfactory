//! The commit of the factory's own files, on the state branch and with nothing else in it.

use super::sides::begins;
use super::Run;
use crate::events::Place;
use crate::gitx::Out;
use crate::hook::shape;
use crate::log::place::log_at;
use crate::project::kept;
use crate::refusal::{from_key, R};
use crate::remote::compare::{over, uncommitted};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::{taken, waiting};
use crate::rulefiles::carry;
use crate::strings::t;
use crate::{events, gitx, util};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

impl Run<'_, '_> {
    /// Where the commits begin that `tip` of the remote does not have: the empty tree when the remote holds nothing, and
    /// none when the two have nothing in common.
    pub(super) fn unsent_from(&self, tip: Option<&str>) -> R<Option<String>> {
        let Some(tip) = tip else {
            return self.empty().map(Some);
        };
        let o = self.f.git(&["merge-base", tip, "HEAD"])?;
        Ok(o.ok.then(|| o.stdout.trim().to_string()))
    }

    /// The tree with nothing in it.
    pub(super) fn empty(&self) -> R<String> {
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
            let of = log_at(&self.f, path);
            let shape = match of {
                Some((_, Place::Intent)) => shape::of_text(&bytes[..]),
                _ => shape::Shape::Light,
            };
            // A whole line that lost only its line break is no line that was never finished.
            if whole < bytes.len()
                && shape != shape::Shape::Damaged
                && serde_json::from_slice::<serde_json::Value>(&bytes[whole..]).is_ok()
            {
                continue;
            }
            // The seals of a log whose first line names no event are not looked at, so its lines count for nothing here.
            let count = match last {
                _ if shape == shape::Shape::Damaged => 0,
                // A last finished line that does not read is looked at with the seals.
                Some(Err(_)) => continue,
                Some(Ok(line)) => line["seq"].as_u64().unwrap_or(0),
                None => 0,
            };
            let head = of.and_then(|(p, place)| events::read_head_at(&p, place));
            if head.is_some_and(|h| h.count > count) {
                return Err(from_key(
                    "join.refuse.seal_here",
                    &[("path", path), ("seq", &(count + 1).to_string())],
                ));
            }
            // Nothing says that a killed process left the end of a log whose first line is of the old flow or damaged.
            let is_closed = shape.is_closed();
            if whole < bytes.len() && !is_closed {
                kept::keep_whole(self.f.p, &file)?;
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
    pub(super) fn commit_first(&mut self) -> R<()> {
        if !self.key {
            return self.commit_own();
        }
        self.with_every_log(|run| run.commit_own())
    }

    /// Hold the lock of every log while `act` runs. No session may append to a log then: a line written in between
    /// would stand in the way of the files that come.
    pub(super) fn with_every_log<T>(&mut self, act: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        // The guard borrows the lock of the sync, which nothing else of the run asks while it lives.
        let mut one = self.one.take().expect("the lock of the sync is held");
        let what = t("sync.lock.what", &[]);
        let done = one.every_log(&what).and_then(|_logs| act(self));
        self.one = Some(one);
        done
    }

    /// Commit the factory's own files as they are now, but the logs that may not be.
    pub(super) fn commit_own(&mut self) -> R<()> {
        self.report.left_out.clear();
        let mut changes = uncommitted(&self.f, &self.own)?;
        if self.key && self.drop_unfinished(&changes)? {
            changes = uncommitted(&self.f, &self.own)?;
        }
        self.guard_logs(&mut changes)?;
        crate::remote::once::guard(&self.f, &self.own, &self.up, &changes)?;
        let theirs = self.solved_for_theirs()?;
        self.report.rules_held = carry::held(self.f.p, changes.keys())?;
        self.report.rules_held.retain(|path| !theirs.contains(path));
        changes.retain(|path, _| !self.report.rules_held.contains(path));
        self.commit(&changes.into_keys().collect::<Vec<String>>())?;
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
        // A file that was only taken out of the index is now as the last commit has it, and git makes no empty commit.
        let left = uncommitted(&self.f, &self.own)?;
        if !paths.iter().any(|p| left.contains_key(p)) {
            return Ok(());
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
    pub(super) fn listing(&self) -> R<Out> {
        let waiting = waiting::pattern(&self.up);
        self.f
            .git_remote(&["ls-remote", &self.up.remote, &self.up.merge, &waiting])
    }
}
