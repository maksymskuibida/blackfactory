//! The rebase in a working copy of its own, and the logs that are joined in it.

use super::sides::{begins, is_history};
use super::{conflicts_in, git_in, must_in, refuse_listing, Onto, Rewritten, Run, REBASE_COPY};
use crate::events;
use crate::events::Place;
use crate::flow::decide::{decide, Content, Input, JudgeMode};
use crate::flowcmd::events::decode_with;
use crate::log::place::log_at;
use crate::project::linked;
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::{lines, Pair, Stop};
use crate::remote::own::Kind;
use crate::remote::waiting::Branch;
use crate::remote::{behind_a_copy, join, leave, shown_dir, taken, waiting};
use crate::store::Project;
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The verifications of a joined log that count no more, and its final gate when it has to be opened again.
pub(super) fn counts_no_more(p: &Project, text: &str) -> (Vec<u64>, Option<String>) {
    let lines: Vec<serde_json::Value> = text
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let words = p.policy.human.words();
    let mut fold = crate::state::fold::Fold::new(&words);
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

impl Run<'_, '_> {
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
    pub(super) fn rebased(
        &self,
        base: &str,
        head: &str,
        tip: &str,
        taken: Option<&Branch>,
    ) -> R<Onto> {
        let mut logs = self.joined(base, head, tip)?;
        if let Some(branch) = taken {
            self.note_taken(&mut logs, branch, tip)?;
        }
        let both = self.linked_on_both(base, head, tip)?;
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
                    let asked = solved;
                    let sides = [base, head, tip];
                    let mut solved = self.rebase_in(&copy, sides, &logs, &asked, &both)?;
                    let aim = self.put_logs(&copy, head, tip, &logs, &solved, &both)?;
                    solved.extend(both.keys().cloned());
                    self.guard_merges(&copy, sides, &aim, &logs, &solved)?;
                    // The others end the same on both sides, and nobody has to hear of them.
                    solved.retain(|path| asked.contains(path));
                    Ok((aim, solved))
                } else {
                    Err(from_key("sync.refuse.blocked", &[("why", &made.stderr)]))
                }
            });
        self.drop_copy(&copy);
        done.map(|(aim, solved)| Onto { aim, logs, solved })
    }

    /// The files of linked articles that both sides changed, each with one text that holds the manifests of both.
    fn linked_on_both(&self, base: &str, head: &str, tip: &str) -> R<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        let mut paths = self.between(base, head)?;
        paths.retain(|path| linked::is_one(path) && self.own.kind(path).is_some());
        if paths.is_empty() {
            return Ok(out);
        }
        let theirs = self.between(base, tip)?;
        for path in paths.into_iter().filter(|path| theirs.contains(path)) {
            let of = |commit: &str| self.f.blob_whole(&format!("{commit}:{path}"));
            let (Some(there), Some(here)) = (of(tip)?, of(head)?) else {
                continue;
            };
            if let Some(text) = linked::both(&there, &here).filter(|_| there != here) {
                out.insert(path, text);
            }
        }
        Ok(out)
    }

    /// Whether both sides end with one text of the file.
    fn is_same(&self, head: &str, tip: &str, path: &str) -> R<bool> {
        let of = |commit: &str| self.f.blob_whole(&format!("{commit}:{path}"));
        let here = of(head)?;
        Ok(here.is_some() && here == of(tip)?)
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
        let way = match self.has_private(tip)? {
            true => self.without(&[])?,
            false => {
                let commits = leave::commits(&self.f, base, head)?;
                leave::Way {
                    command: self.command(&format!("reset --soft {base}")),
                    left: t("sync.merge.staged", &[("commits", &commits)]),
                }
            }
        };
        let of = [
            ("files", &*lost.join(", ")),
            ("command", &way.command),
            ("left", &way.left),
        ];
        Err(from_key("sync.refuse.merge", &of))
    }

    /// Put the line that a waiting branch was taken in at the end of the workspace log as these commits leave it.
    fn note_taken(&self, logs: &mut Rewritten, branch: &Branch, tip: &str) -> R<()> {
        let Some(key) = self.f.p.read_key() else {
            return Err(crate::reader::no_write(self.f.p));
        };
        let path = waiting::workspace_path(&self.f);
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

    /// Rebase what the working copy stands on onto `tip`. A conflict in a log that the join wrote anew is settled
    /// with the remote's text, because the joined one goes in at the end. One in a file of `solved`
    /// is settled with the text of `head`, and the answer names it. So is one that ends with the same text on both sides, as the
    /// configuration does when both name the state branch. One in a file of `both` is settled with the text there. Any other
    /// one stops the sync, with the files of every commit that conflicts.
    fn rebase_in(
        &self,
        copy: &Path,
        [base, head, tip]: [&str; 3],
        logs: &Rewritten,
        solved: &BTreeSet<String>,
        both: &BTreeMap<String, String>,
    ) -> R<BTreeSet<String>> {
        // What a waiting branch brought is in the remote's commits already, under other numbers. What was committed
        // here up to that commit is not put on top a second time.
        let mut from = tip.to_string();
        for commit in waiting::taken_at(&self.f, tip)? {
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
        let mut open = Vec::new();
        for path in others.difference(solved) {
            if !both.contains_key(path) && !self.is_same(head, tip, path)? {
                open.push(path.clone());
            }
        }
        if !open.is_empty() {
            let there = self.command(&format!("show {tip}:"));
            let shown = |path: &&String| solved.contains(*path) || open.contains(*path);
            let all: Vec<String> = others.iter().filter(shown).cloned().collect();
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
            let remove = format!("rm -- {file}");
            let at_head = self.f.blob(head, path)?;
            let remove = behind_a_copy(&self.f, path, at_head.as_deref(), &remove);
            let places = [
                ("path", &*shown),
                ("file", &file),
                ("remove", &remove),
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

    /// End the commits of the working copy with one that holds the joined logs and the texts of `both`, and give that commit. The commits
    /// before it hold those logs as the remote has them: every version of a log in the history of the state branch is
    /// the beginning of the next one.
    fn put_logs(
        &self,
        copy: &Path,
        head: &str,
        tip: &str,
        logs: &Rewritten,
        solved: &BTreeSet<String>,
        both: &BTreeMap<String, String>,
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
        for (path, text) in both {
            fs::write(copy.join(path), text)?;
            must_in(copy, &["--literal-pathspecs", "add", "-f", "--", path])?;
        }
        if !git_in(copy, &["diff", "--cached", "--quiet", "HEAD"])?.ok {
            let message = t("sync.commit.message", &[]);
            must_in(copy, &["commit", "--quiet", "--no-verify", "-m", &message])?;
        }
        must_in(copy, &["rev-parse", "HEAD"])
    }

    /// Where the working copy of the rebase is made.
    pub(super) fn copy_place(&self) -> R<PathBuf> {
        let common = self.f.must(&["rev-parse", "--git-common-dir"])?;
        Ok(self.f.top.join(common).join(REBASE_COPY))
    }

    /// Take the working copy of the rebase away, with what git noted of it. A sync that was killed while git made it
    /// leaves a note without a commit, and git then fetches nothing. Each sync starts with this, and holds the lock.
    pub(super) fn drop_copy(&self, copy: &Path) {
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
}
