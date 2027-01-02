//! Whether the lines that two sides hold go together: what the remote holds of a log is the beginning of what is here, or both can be
//! joined, and every new line has a good seal.

use super::Run;
use crate::events;
use crate::events::Place;
use crate::log::place::log_at;
use crate::refusal::{from_key, Fail, R};
use crate::remote::join::lines;
use crate::remote::own::Kind;
use crate::remote::{behind_a_copy, join, leave, shown_dir, shown_name, taken};
use crate::strings::t;

/// Whether `a` is the beginning of `b`.
pub(super) fn begins(a: &[&str], b: &[&str]) -> bool {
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

/// Whether a text is the log of a run of the old flow, or holds a part that was closed and put away. Such a log is
/// history: its numbers are not moved.
pub(super) fn is_history(place: Place, all: &[&str]) -> bool {
    let kind = |l: &str| {
        let v: serde_json::Value = serde_json::from_str(l).unwrap_or_default();
        v["kind"].as_str().unwrap_or("").to_string()
    };
    match place {
        Place::Workspace => false,
        Place::Intent => all.first().is_some_and(|l| kind(l) != events::INTENT_BEGUN),
    }
}

impl Run<'_, '_> {
    /// The "no" for a new line of the remote that this project's key did not seal. A machine without the key cannot
    /// tell.
    fn guard_seals(&self, base: &str, tip: &str, path: &str) -> R<()> {
        let (was, now) = (self.f.blob(base, path)?, self.f.blob(tip, path)?);
        let (key, seq) = match self.bad_new(path, was.as_deref(), now.as_deref()) {
            Some(seq) => (
                self.doubt(base, tip)?.unwrap_or("join.refuse.seal_there"),
                seq,
            ),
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

    /// The "no" that doubts the key here and not at once a line on the remote without a good seal. Either the key sealed
    /// no line of any log here. Or it sealed none of a log there that both sides have: so it looks after a change of the
    /// key elsewhere, and also when somebody without the key put another log there. Every log counts, because the first
    /// one with such a line may be new here.
    fn doubt(&self, base: &str, tip: &str) -> R<Option<&'static str>> {
        let Some(key) = self.f.p.read_key() else {
            return Ok(None);
        };
        if crate::key::sealed_nothing_here(&self.f.p.root, &key) {
            return Ok(Some("join.refuse.key_there"));
        }
        for path in self.between(base, tip)? {
            if self.own.kind(&path) != Some(Kind::Log) {
                continue;
            }
            let (was, now) = (self.f.blob(base, &path)?, self.f.blob(tip, &path)?);
            let is_on_both = !lines(was.as_deref()).is_empty() && !lines(now.as_deref()).is_empty();
            if is_on_both && !crate::key::sealed_a_line_of(now.as_deref().unwrap_or(""), &key) {
                return Ok(Some("join.refuse.key_changed"));
            }
        }
        Ok(None)
    }

    /// The number of the first line of the log at `path` that is new in `now` and that this project's key did not
    /// seal. A machine without the key cannot tell, and a run of the old flow that comes as a whole is history.
    pub(super) fn bad_new(&self, path: &str, was: Option<&str>, now: Option<&str>) -> Option<u64> {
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
    pub(super) fn guard_new(&self, base: &str) -> R<()> {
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
    pub(super) fn guard_between(&self, base: &str, head: &str, path: &str) -> R<()> {
        let now = self.f.blob(head, path)?;
        let sent = self.f.commit_of(base)?;
        let range = match &sent {
            Some(base) => format!("{base}..{head}"),
            None => head.to_string(),
        };
        let made = ["--literal-pathspecs", "rev-list", &range, "--", path];
        for commit in self.f.must(&made)?.lines() {
            let held = self.f.blob(commit, path)?;
            if !taken::any(&self.f, path, held.as_deref(), now.as_deref())
                || taken::since(&self.f, path, held.as_deref(), now.as_deref())?
            {
                continue;
            }
            let (way, _) = self.taken_back(sent.as_deref(), sent.as_deref())?;
            let list = self
                .f
                .must(&["log", "--reverse", "--format=%h %s", &range])?;
            return Err(from_key(
                "sync.refuse.log_between",
                &[
                    ("path", path),
                    ("commit", commit.get(..10).unwrap_or(commit)),
                    ("command", &way.command),
                    ("left", &way.left),
                    ("commits", &list.lines().collect::<Vec<_>>().join("; ")),
                ],
            ));
        }
        Ok(())
    }

    /// The "no" of [`Run::guard_new`] for one log. It names the command that takes the commits since then back, or none of
    /// it helps.
    pub(super) fn guard_committed(&self, base: &str, path: &str) -> R<()> {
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
        let there = self.f.commit_of(base)?;
        let before = self.f.commit_of(&format!("{first}^"))?;
        let (way, to) = self.taken_back(there.as_deref(), before.as_deref())?;
        let since = match to {
            Some(to) => format!("{to}..HEAD"),
            None => "HEAD".to_string(),
        };
        // After a merge made by hand the remote's own commits are among them. The next sync brings them again.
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
                ("command", &way.command),
                ("left", &way.left),
                ("commits", &commits),
            ],
        ))
    }

    /// Check the logs of the two lines of commits before anything is moved or sent.
    pub(super) fn guard_fetched(&self, base: &str, head: &str, tip: &str) -> R<()> {
        let logs = |paths: Vec<String>| -> Vec<String> {
            paths
                .into_iter()
                .filter(|p| self.own.kind(p) == Some(Kind::Log))
                .collect()
        };
        let ours = logs(self.between(base, head)?);
        let theirs = logs(self.between(base, tip)?);
        for path in &theirs {
            self.guard_theirs(base, head, tip, path, ours.contains(path))?;
        }
        for path in &ours {
            self.guard_ours(base, head, tip, path, theirs.contains(path))?;
        }
        Ok(())
    }

    /// A log the remote cut or edited is stopped on every machine, whoever changed it here (`changed_here`).
    fn guard_theirs(
        &self,
        base: &str,
        head: &str,
        tip: &str,
        path: &str,
        changed_here: bool,
    ) -> R<()> {
        let at_base = self.f.blob(base, path)?;
        let at_tip = self.f.blob(tip, path)?;
        // The log that the human took here goes in its place.
        if self.key && changed_here {
            let at_head = self.f.blob(head, path)?;
            if taken::since(&self.f, path, at_tip.as_deref(), at_head.as_deref())? {
                return Ok(());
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
            // After a change of the key elsewhere every line there has a new seal.
            if let (Some(seq), Some(key)) = (self.bad_new(path, None, now), self.doubt(base, tip)?)
            {
                return Err(from_key(
                    key,
                    &[
                        ("path", path),
                        ("seq", &seq.to_string()),
                        ("remote", &self.up.remote),
                        ("command", &diff),
                    ],
                ));
            }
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
        Ok(())
    }

    /// A log that this machine cut or edited, or that it may not commit at all. The remote may have changed it too
    /// (`changed_there`).
    fn guard_ours(
        &self,
        base: &str,
        head: &str,
        tip: &str,
        path: &str,
        changed_there: bool,
    ) -> R<()> {
        if !self.key {
            let shown = shown_dir(path.as_ref());
            let reset = self.command(&format!("reset {base} -- {shown}"));
            let mut back = match self.f.blob(base, path)? {
                Some(_) => vec![format!(
                    "restore --source={base} --staged --worktree -- {shown}"
                )],
                // git takes nothing out of the index here that is neither in the last commit nor on the disk.
                None => vec![
                    format!("rm -q --cached -- {shown}"),
                    format!("clean -f -x -q -- {shown}"),
                ],
            };
            if leave::is_staged(&self.f, path)? {
                back.insert(0, format!("restore --staged -- {shown}"));
            }
            let message = shown_name(&t("sync.commit.log_back", &[]));
            back.push(format!("commit -m {message} -- {shown}"));
            let whole: Vec<String> = back.iter().map(|words| self.command(words)).collect();
            let whole = whole.join(" && ");
            return Err(self.log_keyless(path, base, &reset, &whole)?);
        }
        let at_base = self.f.blob(base, path)?;
        let at_head = self.f.blob(head, path)?;
        let here = lines(at_head.as_deref());
        let taken = taken::since(&self.f, path, at_base.as_deref(), at_head.as_deref())?;
        if changed_there {
            let at_tip = self.f.blob(tip, path)?;
            let there = lines(at_tip.as_deref());
            if taken::since(&self.f, path, at_tip.as_deref(), at_head.as_deref())? {
                return Ok(());
            }
            self.guard_history(path, at_tip.as_deref(), at_head.as_deref())?;
            // Lines that the human did not know of when they took the log would be lost.
            if taken && !begins(&there, &here) && !begins(&here, &there) {
                let file = shown_dir(path.as_ref());
                let diff = self.command(&format!("diff {tip} -- {file}"));
                let restore = self.command(&format!("restore --source={tip} --worktree -- {file}"));
                let restore = behind_a_copy(&self.f, path, at_tip.as_deref(), &restore);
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
            let joinable = log_at(&self.f, path)
                .is_some_and(|(_, place)| !is_history(place, &here) && !is_history(place, &there));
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
