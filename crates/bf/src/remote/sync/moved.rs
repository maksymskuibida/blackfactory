//! The working copy, the index and the heads after the local commits were put on top of the remote's: all of them move, or
//! none.

use super::beside::gives_back;
use super::rebase::counts_no_more;
use super::report::Joined;
use super::solved::{conflicts_of, Listed};
use super::{Onto, Rewritten, Run, MOVED_TRIES, MOVE_MS};
use crate::around::hooktable;
use crate::events::{Head, Place};
use crate::log::place::log_at;
use crate::project::kept;
use crate::refusal::{from_key, Fail, R};
use crate::remote::compare::over;
use crate::remote::own::Kind;
use crate::remote::{join, leave, taken};
use crate::rulefiles::carry;
use crate::store::Project;
use crate::{events, gitx};
use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

impl Run<'_, '_> {
    /// Bring the remote's commits in: the local commits go on top of them.
    pub(super) fn bring_in(&mut self, tip: &str) -> R<()> {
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
    pub(super) fn told_of(&mut self, logs: &Rewritten) {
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

    /// Whether a sync of this machine carries the file at a path.
    fn is_carried(&self, path: &str) -> bool {
        let kind = self.own.kind(path);
        kind.is_some_and(|kind| self.key || kind != Kind::Log)
    }

    /// The commands after which a sync from here sends none of these files and no commit with a product file.
    pub(super) fn without(&self, files: &[String]) -> R<leave::Way> {
        let carried = |path: &str| self.is_carried(path);
        let sends = leave::on_it::Sends {
            branch: &self.report.branch,
            up: &self.up,
            carried: &carried,
        };
        sends.without(&self.f, files)
    }

    /// Whether the state branch has a commit that the remote lacks, `there`, and that no sync may send.
    pub(super) fn has_private(&self, there: &str) -> R<bool> {
        leave::is_private(&self.f, there, "HEAD", &|path| self.is_carried(path))
    }

    /// The command that takes the commits after `to` back and changes no file. When commits since `there`, which is what the
    /// remote has, hold more than files of the factory, all of them go back, and a branch keeps them first. Gives the commit
    /// that is the head then, too.
    pub(super) fn taken_back(
        &self,
        there: Option<&str>,
        to: Option<&str>,
    ) -> R<(leave::Way, Option<String>)> {
        let carried = |path: &str| self.is_carried(path);
        let mut way = leave::on_it::kept_first(&self.f, &self.report.branch, there, &carried)?;
        let to = match way.command.is_empty() {
            true => to,
            false => there,
        };
        let back = match to {
            Some(to) => self.command(&format!("reset {to}")),
            None => [self.command("update-ref -d HEAD"), self.command("reset")].join(" && "),
        };
        if way.command.is_empty() {
            way.command = back;
        } else {
            way.command = [way.command, back].join(" && ");
            way.left.insert(0, ' ');
        }
        Ok((way, to.map(str::to_string)))
    }

    /// Refuse to move the files while one of them, or what is staged, holds a change that no commit has.
    fn guard_unsaved(&self) -> R<()> {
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
        // A rule file that was left out stays as it is.
        dirty.retain(|path| !self.report.rules_held.contains(path));
        // A log this machine may not commit has one way out, which the general "no" does not give.
        if let Some(path) = dirty
            .iter()
            .find(|p| !self.key && self.own.kind(p) == Some(Kind::Log))
        {
            let restore = self.restore(path)?;
            return Err(self.log_keyless(path, "HEAD", &restore, &restore.command)?);
        }
        if !dirty.is_empty() {
            if let Some(no) = leave::for_submodules(&self.f, &dirty)? {
                return Err(no);
            }
            let way = self.without(&dirty)?;
            let files = dirty.join(", ");
            let of = [
                ("files", files.as_str()),
                ("command", &way.command),
                ("left", &way.left),
            ];
            return Err(from_key("sync.refuse.in_the_way", &of));
        }
        Ok(())
    }

    /// The commits here on top of the remote's. The files of a conflict are kept, for the human who solves it.
    fn onto(&self, base: &str, head: &str, tip: &str) -> R<Onto> {
        Ok(if base == head {
            Onto {
                aim: tip.to_string(),
                logs: Rewritten::new(),
                solved: BTreeSet::new(),
            }
        } else {
            self.guard_solved()?;
            let done = self.rebased(base, head, tip, None);
            if let Err(Fail::Refused(no)) = &done {
                let files = conflicts_of(no);
                if !files.is_empty() {
                    let tip = tip.to_string();
                    Listed { tip, files }.write(self.f.p)?;
                }
            }
            done?
        })
    }

    /// Put the local commits on top of `tip`. The locks of every log are held.
    fn move_onto(&mut self, base: &str, tip: &str) -> R<Option<Rewritten>> {
        // What was written since the first commit goes along: a line a session added to a log meanwhile
        // would stand in the way.
        self.commit_own()?;
        let on = self.f.current_branch()?;
        let head = self.f.must(&["rev-parse", "HEAD"])?;
        self.guard_fetched(base, &head, tip)?;
        // A rule file that was left out stays as it is. git itself refuses when what comes touches it, and what is
        // staged of it is staged again after the move.
        let staged = self.staged(&self.report.rules_held)?;
        self.guard_unsaved()?;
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
        } = self.onto(base, &head, tip)?;
        self.with_taken_there(&mut logs, &head, &aim, &came_files)?;
        let kept = self.written_over(&head, &aim)?;
        if !kept.is_empty() {
            return Err(from_key(
                "sync.refuse.written_over",
                &[("files", &kept.join(", "))],
            ));
        }
        self.keep_what_goes(&self.between(&head, &aim)?, &aim)?;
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

    /// Copy each log here of which `aim` holds less than lies in the file. The commit of this sync holds such a log too, but
    /// no branch keeps that commit.
    fn keep_what_goes(&self, changes: &[String], aim: &str) -> R<()> {
        for path in changes
            .iter()
            .filter(|p| self.own.kind(p) == Some(Kind::Log))
        {
            let file = self.f.top.join(path);
            let there = self.f.blob_whole(&format!("{aim}:{path}"))?;
            let here = fs::read(&file).unwrap_or_default();
            if !gives_back(&here, there.as_deref().unwrap_or("")) {
                kept::keep_whole(self.f.p, &file)?;
            }
        }
        Ok(())
    }

    /// Name the logs too that come as the human took them on another machine, or in the joined form after an older one: this machine's head goes back to the lines
    /// that both begin with, and what follows is taken in.
    pub(super) fn with_taken_there(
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
    pub(super) fn staged(&self, paths: &[String]) -> R<Vec<(String, Option<String>)>> {
        if paths.is_empty() {
            return Ok(Vec::new());
        }
        // Before the first commit all that is staged differs.
        let against = match self.f.commit_of("HEAD")? {
            Some(head) => head,
            None => self.empty()?,
        };
        let raw = self.f.list(&over(
            &[
                "diff",
                "--cached",
                "--raw",
                "-z",
                "--no-abbrev",
                "--no-renames",
                &against,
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
    pub(super) fn stage(&self, staged: Vec<(String, Option<String>)>) -> R<()> {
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
    pub(super) fn move_ended(&self, logs: &Rewritten) -> R<()> {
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
    pub(super) fn put_heads(
        &self,
        logs: &Rewritten,
        of: fn(&join::Log) -> &(u64, String),
    ) -> R<()> {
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
}
