//! The part of the sync: no rule change without a verdict goes to the remote, and one that comes from there waits as
//! a proposal.

use super::propose::{
    changes, due_updates, finish, keep_and_put_back, other_form, settle, state, Change,
};
use super::quick::{self, Quick};
use super::sha_of;
use super::turn::{show_as_found, watch_of};
use super::watch::{
    advice_path, below_top, canon, is_raw, link_text, render, stands_for_other, Watch, LIMIT,
};
use crate::around::way;
use crate::events::{load_whole, Place};
use crate::gitx::{self, How};
use crate::refusal::{refuse_owned, R};
use crate::remote::{copy_first, shown_dir, Factory};
use crate::state::rulefiles::in_force::closed_texts;
use crate::store::Project;
use crate::strings::t;
use std::collections::BTreeMap;

/// Whether the rule file at `path` holds what no line accepts, a new file that is no text too. Nothing is held before
/// the first sight.
fn unaccepted(w: &Watch, q: &Quick, path: &str) -> bool {
    q.begun() && w.is_rule(path) && state(w, q, path) != q.accepted(path)
}

/// The paths among `paths` that the sync leaves out.
pub fn held<'a>(p: &Project, paths: impl Iterator<Item = &'a String>) -> R<Vec<String>> {
    let q = quick::fresh(p)?;
    let Some(w) = watch_of(p, &q) else {
        return Ok(Vec::new());
    };
    Ok(paths.filter(|x| unaccepted(&w, &q, x)).cloned().collect())
}

/// Those of the `held` paths that the next session takes up by itself. A machine without the key takes up none.
pub fn taken_up_alone(p: &Project, held: &[String]) -> R<Vec<String>> {
    if held.is_empty() || crate::reader::is_reader(p) {
        return Ok(Vec::new());
    }
    let q = quick::fresh(p)?;
    let Some(w) = watch_of(p, &q) else {
        return Ok(Vec::new());
    };
    let mut due = due_updates(&w, &q);
    due.retain(|path| held.contains(path));
    Ok(due)
}

/// What the sync carries of the advisor's text when it is held: the accepted text with the section on the way of
/// building as the file has it now, because no verdict is needed for that section. `None` when the last commit holds
/// both, and for a file that is gone or no plain text.
pub fn part(p: &Project) -> R<Option<(String, String)>> {
    let q = quick::fresh(p)?;
    let (Some(w), Some(f)) = (watch_of(p, &q), Factory::open(p)?) else {
        return Ok(None);
    };
    let path = advice_path(&w.prefix);
    let accepted = q.accepted(&path);
    let file = w.top.join(&path);
    let plain = std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_file() && m.len() <= LIMIT);
    let linked = q.files.get(&path).is_some_and(|h| h.link.is_some());
    if !plain || linked || stands_for_other(accepted.as_deref()) || !unaccepted(&w, &q, &path) {
        return Ok(None);
    }
    let Some(now) = std::fs::read_to_string(&file)
        .ok()
        .filter(|x| !x.contains('\0'))
    else {
        return Ok(None);
    };
    let section = |text: Option<&str>| text.and_then(|x| way::split(x).1);
    let same_section = section(f.blob("HEAD", &path)?.as_deref()) == section(Some(&now));
    let same_text = text_at(&f, &w.prefix, "HEAD", &path, None)? == accepted;
    // A commit on top of one that brings another text would push that one too: the check before the push names it.
    if !same_text && unsent(&f, &path)? {
        return Ok(None);
    }
    let same = same_section && same_text;
    let text = render(&w.prefix, &path, accepted.as_deref(), Some(&now));
    Ok(text.filter(|_| !same).map(|text| (path, text)))
}

/// Whether a commit that the remote lacks, as of the last fetch, touches the file.
fn unsent(f: &Factory, path: &str) -> R<bool> {
    let up = match f.current_branch()? {
        Some(branch) => f.upstream(&branch)?,
        None => None,
    };
    let range = match up {
        Some(up) if f.commit_of(&up.tracking)?.is_some() => format!("{}..HEAD", up.tracking),
        _ => "HEAD".to_string(),
    };
    let args = [
        "--literal-pathspecs",
        "log",
        "-1",
        "--format=%h",
        &range,
        "--",
        path,
    ];
    Ok(f.commit_of("HEAD")?.is_some() && !f.must(&args)?.is_empty())
}

/// What a commit holds at `path`, as the watch reads a file: through a link to a file inside the repository, and with
/// what stands for any other link and for a file that is no text. `link` is where the accepted link leads.
fn text_at(
    f: &Factory,
    prefix: &str,
    commit: &str,
    path: &str,
    link: Option<&str>,
) -> R<Option<String>> {
    // The blank space at the ends of a text counts here.
    let how = How {
        whole: true,
        ..How::default()
    };
    let whole = |path: &str| -> R<Option<String>> {
        let spec = format!("{commit}:{path}");
        let o = gitx::run_how(&f.top, &["cat-file", "blob", &spec], how)?;
        Ok(o.ok.then_some(o.stdout))
    };
    let mut text = whole(path)?;
    if is_link(f, commit, path)? {
        let to = text.unwrap_or_default();
        if link != Some(&*to) {
            return Ok(Some(link_text(&to)));
        }
        text = match below_top(path, &to) {
            Some(at) if !is_link(f, commit, &at)? => whole(&at)?,
            _ => None,
        };
        if text.is_none() {
            return Ok(Some(link_text(&to)));
        }
    }
    let Some(text) = text else { return Ok(None) };
    if text.len() as u64 > LIMIT || text.contains('\0') {
        return Ok(Some(RAW_COMMITTED.to_string()));
    }
    Ok(canon(prefix, path, Some(text)))
}

/// A committed file that is no text. git gives its bytes as a text, so its hash is not known here.
const RAW_COMMITTED: &str = "\0raw:";

fn is_link(f: &Factory, commit: &str, path: &str) -> R<bool> {
    let row = f.must(&["ls-tree", commit, "--", path])?;
    Ok(row.starts_with("120000"))
}

/// Whether the rule file at `path` holds the text of `commit`. For the advisor's text the section on the way of building
/// makes no difference.
pub fn holds_the_same(f: &Factory, commit: &str, path: &str) -> R<bool> {
    let git = |args: &[&str]| f.git(args);
    let here = git(&["hash-object", "--", path])?;
    let there = git(&[
        "rev-parse",
        "--verify",
        "--quiet",
        &format!("{commit}:{path}"),
    ])?;
    if here.ok && there.ok && here.stdout.trim() == there.stdout.trim() {
        return Ok(true);
    }
    let prefix = super::watch::prefix_of(f.p);
    let there = text_at(f, &prefix, commit, path, None)?;
    let here = std::fs::read_to_string(f.top.join(path)).ok();
    let here = canon(&prefix, path, here);
    Ok(path == advice_path(&prefix) && !stands_for_other(there.as_deref()) && here == there)
}

/// Whether two commits hold the advisor's text with at most another section on the way of building. False for any other
/// file.
pub fn differs_in_the_section_alone(f: &Factory, a: &str, b: &str, path: &str) -> R<bool> {
    let prefix = super::watch::prefix_of(f.p);
    if path != advice_path(&prefix) {
        return Ok(false);
    }
    let of = |commit: &str| text_at(f, &prefix, commit, path, None);
    let text = of(a)?;
    Ok(text.is_some() && !stands_for_other(text.as_deref()) && text == of(b)?)
}

/// Whether an ordinary file stands at `path` with another text than the last commit holds.
fn uncommitted_text(f: &Factory, path: &str) -> R<bool> {
    let there = std::fs::symlink_metadata(f.top.join(path));
    if !there.is_ok_and(|m| m.is_file()) {
        return Ok(false);
    }
    let here = f.must(&["hash-object", "--", path])?;
    let held = f.git(&["rev-parse", "--verify", "--quiet", &format!("HEAD:{path}")])?;
    Ok(!held.ok || held.stdout != here)
}

/// Before the push: the commits up to `head` must not bring the remote to a text of a rule file that is not accepted. `tip` is the
/// remote's commit, or `None` for an empty branch.
pub fn check_push(f: &Factory, tip: Option<&str>, head: &str) -> R<()> {
    let q = quick::fresh(f.p)?;
    let Some(w) = watch_of(f.p, &q).filter(|_| q.begun()) else {
        return Ok(());
    };
    let paths = match tip {
        Some(tip) => f.list(&["diff", "--name-only", "-z", "--no-renames", tip, head])?,
        None => f.list(&["ls-tree", "-r", "--name-only", "-z", head])?,
    };
    let mut bad: Vec<String> = Vec::new();
    for path in paths {
        if !w.is_rule(&path) {
            // A link in the place of a folder above a rule file or a rules folder hides what is behind it.
            let below = format!("{path}/");
            if let Some(root) = w.roots.iter().find(|r| r.starts_with(&below)) {
                if is_link(f, head, &path)? && state(&w, &q, root) != q.accepted(root) {
                    bad.push(path);
                }
            }
            continue;
        }
        let link = |path: &str| q.files.get(path).and_then(|h| h.link.clone());
        // An accepted link out of the repository is the same when it leads to the same place: git holds nothing else.
        if let Some(to) = link(&path).filter(|to| below_top(&path, to).is_none()) {
            if is_link(f, head, &path)? && f.blob(head, &path)?.as_deref() == Some(&*to) {
                continue;
            }
        }
        let there = text_at(f, &w.prefix, head, &path, link(&path).as_deref())?;
        let accepted = q.accepted(&path);
        // The file here holds the accepted bytes, and git says whether the commit holds the same.
        let same_bytes = is_raw(accepted.as_deref())
            && state(&w, &q, &path) == accepted
            && f.git(&["--literal-pathspecs", "diff", "--quiet", head, "--", &path])?
                .ok;
        if there != accepted && !same_bytes {
            bad.push(path);
        }
    }
    if bad.is_empty() {
        return Ok(());
    }
    let range = tip.map_or(head.to_string(), |tip| format!("{tip}..HEAD"));
    let mut args = vec!["--literal-pathspecs", "log", "--format=%h %s", &range, "--"];
    args.extend(bad.iter().map(String::as_str));
    let commits: Vec<String> = f.must(&args)?.lines().map(str::to_string).collect();
    let top = shown_dir(&f.top);
    let mut steps = Vec::new();
    for path in &bad {
        let shown = shown_dir(path.as_ref());
        // The accepted text stands in the file already, or the remote holds it, or only the log does.
        let here = state(&w, &q, path) == q.accepted(path);
        let link = q.files.get(path).and_then(|h| h.link.as_deref());
        let at_tip = match tip {
            // `git restore` would take the section on the way of building back with the rest.
            Some(_) if *path == advice_path(&w.prefix) => false,
            Some(tip) => text_at(f, &w.prefix, tip, path, link)? == q.accepted(path),
            None => false,
        };
        // An edit that no commit has would be gone with the first step that writes the file.
        let kept = match !here && uncommitted_text(f, path)? {
            true => Some(copy_first(f, path)?),
            false => None,
        };
        let ask = t("rulefiles.push.ask", &[("path", &shown)]);
        // A file with no accepted text has none to put back: it goes.
        let gone = q.accepted(path).is_none();
        let back = if here {
            t("rulefiles.push.commit", &[("dir", &top), ("path", &shown)])
        } else if at_tip || (gone && *path != advice_path(&w.prefix)) {
            let tip = tip.unwrap_or("");
            let key = match (gone, &kept) {
                (true, None) => "rulefiles.push.remove",
                (false, None) => "rulefiles.push.restore",
                (true, Some(_)) => "rulefiles.push.remove_kept",
                (false, Some(_)) => "rulefiles.push.restore_kept",
            };
            let (keep, copy) = kept.clone().unwrap_or_default();
            let of = [
                ("dir", top.as_str()),
                ("path", &shown),
                ("tip", tip),
                ("keep", &keep),
                ("copy", &copy),
            ];
            t(key, &of)
        } else {
            match &kept {
                Some((keep, copy)) => {
                    let of = [("path", shown.as_str()), ("keep", keep), ("copy", copy)];
                    t("rulefiles.push.edit_kept", &of)
                }
                None => t("rulefiles.push.edit", &[("path", &shown)]),
            }
        };
        steps.push(ask);
        steps.push(back);
    }
    Err(refuse_owned(
        t("rulefiles.push.refused", &[("files", &bad.join(", "))]),
        t(
            "rulefiles.push.because",
            &[("commits", &commits.join("; "))],
        ),
        steps,
        t("rulefiles.push.worked_when", &[]),
    ))
}

/// The paths among `paths` that `commit` holds in a form that does not go back by itself, so that the check before the
/// push would stop at it: a rule file that is no ordinary text, or a link in the place of one or of a folder above.
pub fn not_taken_back(f: &Factory, commit: &str, paths: &[String]) -> R<Vec<String>> {
    let q = quick::fresh(f.p)?;
    let Some(w) = watch_of(f.p, &q).filter(|_| q.begun()) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for path in paths {
        let stays = if w.is_rule(path) {
            let link = q.files.get(path).and_then(|h| h.link.as_deref());
            let there = text_at(f, &w.prefix, commit, path, link)?;
            // Bytes that are no text read as the sign U+FFFD here.
            let no_text = there.as_deref().is_some_and(|x| x.contains('\u{fffd}'));
            there != q.accepted(path) && (no_text || stands_for_other(there.as_deref()))
        } else {
            let below = format!("{path}/");
            w.roots.iter().any(|r| r.starts_with(&below)) && is_link(f, commit, path)?
        };
        if stays {
            out.push(path.clone());
        }
    }
    Ok(out)
}

/// The files that a sync brings, kept in the state folder until their rule files are judged.
const COMING: &str = "sync-came.json";

/// Note the files that a sync is about to bring. None takes the note away.
pub fn expect(p: &Project, paths: &[String]) -> R<()> {
    let file = p.state_dir().join(COMING);
    if paths.is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(p.state_dir())?;
    crate::util::atomic_write(&file, serde_json::to_string(paths)?.as_bytes())?;
    Ok(())
}

/// The files that a sync brought and whose rule files are not judged yet.
pub fn expected(p: &Project) -> Vec<String> {
    let text = std::fs::read_to_string(p.state_dir().join(COMING)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// After git moved the files: each rule file among `paths` that holds a text with no accepted line becomes a
/// proposal, and the accepted text goes back. It gives the files that went back, each with whether the human had closed
/// the change to that text with a later word than the one it was accepted on.
pub fn brought(p: &Project, paths: &[String]) -> R<Vec<(String, bool)>> {
    let q = settle(p)?;
    let Some(w) = watch_of(p, &q) else {
        return Ok(Vec::new());
    };
    // A hook that stopped halfway left a note, which this would write over.
    finish(p, &w, &q);
    let came: Vec<Change> = changes(&w, &q)
        .into_iter()
        .filter(|c| paths.contains(&c.path))
        .collect();
    let (other, came): (Vec<Change>, Vec<Change>) =
        came.into_iter().partition(|c| other_form(&w, c));
    if !other.is_empty() {
        show_as_found(p, other.iter());
    }
    let kept = keep_and_put_back(p, &w, &q, "", &came, None)?;
    let closed = closed_texts(&load_whole(p, Place::Workspace)?.events);
    let back = kept.into_iter().filter(|k| k.back).map(|k| k.change);
    Ok(back
        .map(|c| {
            let is_closed = closed.contains(&(c.path.clone(), c.new_sha()));
            (c.path, is_closed)
        })
        .collect())
}

/// The rule files that hold their accepted text, each with its hash.
pub fn standing(p: &Project) -> R<BTreeMap<String, String>> {
    let q = quick::fresh(p)?;
    let Some(w) = watch_of(p, &q) else {
        return Ok(BTreeMap::new());
    };
    let held = q
        .files
        .iter()
        .filter(|(path, h)| state(&w, &q, path) == h.text);
    Ok(held
        .map(|(path, h)| (path.clone(), sha_of(h.text.as_deref())))
        .collect())
}

/// Those of `before` whose text is still in the file and counts no more, because a sync brought a later word of the human
/// that closed it.
pub fn closed_since(p: &Project, before: &BTreeMap<String, String>) -> R<Vec<String>> {
    // Nothing is written here: a line in the log would wait for the next sync.
    let q = quick::fresh(p)?;
    let Some(w) = watch_of(p, &q) else {
        return Ok(Vec::new());
    };
    let closed = closed_texts(&load_whole(p, Place::Workspace)?.events);
    let gone = |(path, sha): &(&String, &String)| {
        closed.contains(&((*path).clone(), (*sha).clone()))
            && sha_of(q.accepted(path).as_deref()) != **sha
            && sha_of(state(&w, &q, path).as_deref()) == **sha
    };
    let paths = before.iter().filter(gone);
    Ok(paths.map(|(path, _)| path.clone()).collect())
}

/// Whether git brought the text that the file holds now: it is the committed one, and the commit that gave the file
/// this text is on a remote and was not made in this clone. It asks git, so it is called only for a file that differs.
pub fn came_by_git(p: &Project, q: &Quick, c: &Change) -> bool {
    let look = || -> R<bool> {
        let Some(f) = Factory::open(p)? else {
            return Ok(false);
        };
        let prefix = super::watch::prefix_of(p);
        let committed = text_at(
            &f,
            &prefix,
            "HEAD",
            &c.path,
            q.files.get(&c.path).and_then(|h| h.link.as_deref()),
        )?;
        let raw = is_raw(committed.as_deref()) && is_raw(c.new.as_deref());
        let clean = raw
            && f.git(&[
                "--literal-pathspecs",
                "diff",
                "--quiet",
                "HEAD",
                "--",
                &c.path,
            ])?
            .ok;
        if sha_of(committed.as_deref()) != c.new_sha() && !clean {
            return Ok(false);
        }
        // A sync that was cut off right after it brought the file.
        if expected(p).contains(&c.path) {
            return Ok(true);
        }
        let by = f.must(&[
            "--literal-pathspecs",
            "log",
            "-1",
            "--format=%H",
            "--",
            &c.path,
        ])?;
        if by.is_empty() {
            return Ok(false);
        }
        let refs = [
            "for-each-ref",
            "--count=1",
            "--contains",
            &by,
            "refs/remotes",
        ];
        if f.must(&refs)?.is_empty() {
            return Ok(false);
        }
        let made = f.must(&["log", "-g", "--format=%H %gs", "HEAD"])?;
        Ok(!made.lines().any(|l| {
            l.split_once(' ')
                .is_some_and(|(hash, what)| hash == by && what.starts_with("commit"))
        }))
    };
    look().unwrap_or(false)
}
