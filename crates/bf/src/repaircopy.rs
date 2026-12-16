//! `bf repair copy <K>`: the conductor's sanctioned way to discard edits nobody committed in a
//! checkpoint's working copy. Such edits make every receipt read as other content and void a review
//! round, and the guard refuses the conductor a hard reset. The command lists the files, writes one
//! event that names each file and its content hash, and only then puts each file back to the
//! committed content. It moves no branch and touches no commit.

use crate::events;
use crate::gitx;
use crate::refusal::{refuse_owned, R};
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// At most this many stray files are named in a line; the rest are counted.
const NAMED: usize = 10;

/// One file of a working copy that differs from its last commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stray {
    /// The repository's folder name for a checkpoint over several repositories, else empty.
    pub repo: String,
    /// The path inside its working copy.
    pub path: String,
    /// `changed`, `added` or `removed`.
    pub change: &'static str,
}

impl Stray {
    /// The path as the checkpoint's folder shows it (`repo/path` over several repositories).
    pub fn shown(&self) -> String {
        if self.repo.is_empty() {
            self.path.clone()
        } else {
            format!("{}/{}", self.repo, self.path)
        }
    }
}

/// The working copies of a checkpoint's folder: the folder itself when it is one, else one per
/// repository folder in it, by name.
pub fn working_copies(top: &Path) -> Vec<(String, PathBuf)> {
    if top.join(".git").exists() {
        return vec![(String::new(), top.to_path_buf())];
    }
    let mut v: Vec<(String, PathBuf)> = fs::read_dir(top)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.join(".git").exists())
                .map(|p| {
                    let n = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    (n, p)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The files of one working copy that differ from its last commit, as `git status` lists them with the
/// operating system's junk left out (the same view `bf doctor` reads).
fn stray_in(repo: &str, wc: &Path) -> R<Vec<Stray>> {
    let mut args: Vec<String> = [
        "status",
        "--porcelain=v2",
        "-z",
        "--no-renames",
        "--untracked-files=all",
        "--",
        ".",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    args.extend(gitx::junk_excludes());
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let o = gitx::run(wc, &a, &[])?;
    if !o.ok {
        return Err(crate::refusal::from_key(
            "repair_copy.unreadable",
            &[
                ("path", &wc.display().to_string()),
                ("stderr", o.stderr.trim()),
            ],
        ));
    }
    Ok(o.stdout
        .split('\0')
        .filter_map(parse_entry)
        .map(|(path, change)| Stray {
            repo: repo.to_string(),
            path,
            change,
        })
        .collect())
}

/// One entry of `git status --porcelain=v2 -z`: `? <path>` for an untracked file, `1 <XY> <6 fields>
/// <path>` for a changed one, `u <XY> <8 fields> <path>` for an unmerged one. No entry starts with a
/// space, so the trimmed output of a git call keeps every entry whole.
fn parse_entry(entry: &str) -> Option<(String, &'static str)> {
    let (kind, rest) = entry.split_once(' ')?;
    let (fields, path) = match kind {
        "?" => return Some((rest.to_string(), "added")),
        "1" => (7, rest),
        "u" => (9, rest),
        _ => return None,
    };
    let mut parts = path.splitn(fields + 1, ' ');
    let xy = parts.next()?;
    let path = parts.nth(fields - 1)?;
    let mut c = xy.chars();
    let (x, y) = (c.next()?, c.next()?);
    let change = if kind == "1" && x == 'A' {
        "added"
    } else if kind == "1" && (x == 'D' || y == 'D') {
        "removed"
    } else {
        "changed"
    };
    Some((path.to_string(), change))
}

/// Every stray file of a checkpoint's folder, over all its working copies. A folder that is not there
/// has none.
pub fn stray(top: &Path) -> R<Vec<Stray>> {
    let mut out = Vec::new();
    for (repo, wc) in working_copies(top) {
        out.extend(stray_in(&repo, &wc)?);
    }
    Ok(out)
}

/// The same, reading nothing it cannot: a copy whose state cannot be read gives an empty list.
pub fn stray_or_none(top: &Path) -> Vec<Stray> {
    stray(top).unwrap_or_default()
}

/// The files in one line, at most [`NAMED`] of them, the rest counted: `a.txt (changed), b.txt (added)
/// and 3 more`.
pub fn line(list: &[Stray]) -> String {
    let named: Vec<String> = list
        .iter()
        .take(NAMED)
        .map(|s| {
            t(
                "repair_copy.file",
                &[
                    ("path", &s.shown()),
                    (
                        "change",
                        &t(&format!("repair_copy.change.{}", s.change), &[]),
                    ),
                ],
            )
        })
        .collect();
    let joined = named.join(", ");
    if list.len() > NAMED {
        t(
            "repair_copy.more",
            &[("list", &joined), ("n", &(list.len() - NAMED).to_string())],
        )
    } else {
        joined
    }
}

/// The command that discards them.
pub fn command(k: &str) -> String {
    format!("bf repair copy {k}")
}

/// The directive of `bf next` for each open checkpoint with a review round open whose working copy
/// holds stray edits, while no fix or sync of it builds there.
pub fn directives(p: &Project, st: &events::State) -> R<Vec<Value>> {
    let pl = crate::plan::load(p)?;
    let mut out = Vec::new();
    let mut log: Option<events::Log> = None;
    for c in &pl.checkpoints {
        let k = c["id"].as_str().unwrap_or("");
        let top = p.work_dir().join(k);
        if k.is_empty() || st.closed.contains_key(k) || !top.is_dir() || busy(p, st, k) {
            continue;
        }
        // The log is read once, and only when a checkpoint may need it.
        if log.is_none() {
            log = Some(events::load_log(p)?);
        }
        let Some(l) = log.as_ref() else { continue };
        let rounds = crate::ckreview::rounds_from(l, st, k);
        if crate::ckreview::open_round(&rounds, "").is_none() {
            continue;
        }
        let list = stray_or_none(&top);
        if list.is_empty() {
            continue;
        }
        out.push(json!({
            "role": "conductor",
            "action": "repair-copy",
            "checkpoint": k,
            "command": command(k),
            "files": list.iter().map(|s| json!({"path": s.shown(), "change": s.change})).collect::<Vec<_>>(),
            "note": t("repair_copy.next.note", &[("k", k), ("files", &line(&list)), ("command", &command(k))]),
        }));
    }
    Ok(out)
}

/// Whether a checkpoint fix or sync of `k` is open: its builder writes in the checkpoint's working copy.
pub fn builds_there(st: &events::State, k: &str) -> bool {
    st.ck_fix.as_ref().is_some_and(|f| f.checkpoint == k)
        || st.sync_open.as_ref().is_some_and(|s| s.checkpoint == k)
}

/// Whether the engine itself works in the checkpoint's working copy now: a fix or sync of it is open,
/// or a landing turn of it runs (or a turn that stopped left its mark), merging and checking there.
pub fn busy(p: &Project, st: &events::State, k: &str) -> bool {
    builds_there(st, k) || crate::lock::turn_open(p, k) || crate::lock::turn_mark(p, k).exists()
}

/// Whether git is in the middle of a merge, rebase, cherry-pick or revert in this working copy.
fn mid_operation(wc: &Path) -> bool {
    let ok = |a: &[&str]| gitx::run(wc, a, &[]).map(|o| o.ok).unwrap_or(false);
    if ["MERGE_HEAD", "CHERRY_PICK_HEAD", "REVERT_HEAD"]
        .iter()
        .any(|h| ok(&["rev-parse", "-q", "--verify", h]))
    {
        return true;
    }
    ["rebase-merge", "rebase-apply", "sequencer"]
        .iter()
        .any(|d| {
            gitx::run(wc, &["rev-parse", "--git-path", d], &[])
                .ok()
                .filter(|o| o.ok)
                .map(|o| wc.join(o.stdout.trim()).exists())
                .unwrap_or(false)
        })
}

/// The content hash of a stray file: its blob hash on disk, written into the repository's objects so
/// the discarded content can be read back from the hash until git prunes it, or, for a removed file,
/// the hash git holds.
fn file_hash(wc: &Path, path: &str) -> String {
    let on_disk = wc.join(path);
    if on_disk.is_file() || on_disk.is_symlink() {
        if let Ok(o) = gitx::run(wc, &["hash-object", "-w", "--", path], &[]) {
            if o.ok {
                return o.stdout.trim().to_string();
            }
        }
    }
    for spec in [format!(":{path}"), format!("HEAD:{path}")] {
        if let Ok(o) = gitx::run(wc, &["rev-parse", "-q", "--verify", &spec], &[]) {
            if o.ok {
                return o.stdout.trim().to_string();
            }
        }
    }
    String::new()
}

fn in_head(wc: &Path, path: &str) -> bool {
    gitx::run(wc, &["cat-file", "-e", &format!("HEAD:{path}")], &[])
        .map(|o| o.ok)
        .unwrap_or(false)
}

/// Put each listed file of one working copy back to its last commit: a committed file is restored in
/// the index and on disk, any other file is taken out of the index and deleted. No branch moves.
fn discard_in(k: &str, wc: &Path, files: &[&Stray]) -> R<()> {
    let (tracked, other): (Vec<&&Stray>, Vec<&&Stray>) =
        files.iter().partition(|s| in_head(wc, &s.path));
    let lit = |s: &Stray| format!(":(literal){}", s.path);
    if !other.is_empty() {
        let mut a: Vec<String> = vec![
            "rm".into(),
            "--cached".into(),
            "-q".into(),
            "--ignore-unmatch".into(),
            "--".into(),
        ];
        a.extend(other.iter().map(|s| lit(s)));
        must(k, wc, &a)?;
        for s in &other {
            let f = wc.join(&s.path);
            if f.is_file() || f.is_symlink() {
                fs::remove_file(&f)?;
            }
            // Folders the removal left empty go too; git does not hold an empty folder.
            let mut d = f.parent();
            while let Some(dir) = d.filter(|d| d.starts_with(wc) && *d != wc) {
                if fs::remove_dir(dir).is_err() {
                    break;
                }
                d = dir.parent();
            }
        }
    }
    // Committed files come back last: an added file may stand where a committed folder was.
    if !tracked.is_empty() {
        let mut a: Vec<String> = vec![
            "restore".into(),
            "--source=HEAD".into(),
            "--staged".into(),
            "--worktree".into(),
            "--".into(),
        ];
        a.extend(tracked.iter().map(|s| lit(s)));
        must(k, wc, &a)?;
    }
    Ok(())
}

fn must(k: &str, wc: &Path, args: &[String]) -> R<()> {
    let a: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    let o = gitx::run(wc, &a, &[])?;
    if o.ok {
        Ok(())
    } else {
        Err(crate::refusal::from_key(
            "repair_copy.git_failed",
            &[
                ("k", k),
                ("path", &wc.display().to_string()),
                ("stderr", o.stderr.trim()),
            ],
        ))
    }
}

fn refuse_key(stem: &str, k: &str, extra: &[(&str, &str)]) -> crate::refusal::Fail {
    let mut v: Vec<(&str, &str)> = vec![("k", k)];
    v.extend_from_slice(extra);
    crate::refusal::from_key(stem, &v)
}

/// What `bf repair copy` did, for the terminal and `--json`.
pub struct Done {
    pub checkpoint: String,
    pub files: Vec<(Stray, String)>,
    pub dry_run: bool,
    pub seq: Option<u64>,
}

impl Done {
    pub fn json(&self) -> Value {
        json!({
            "checkpoint": self.checkpoint,
            "dry_run": self.dry_run,
            "event": self.seq,
            "files": self.files.iter().map(|(s, h)| json!({"path": s.shown(), "change": s.change, "hash": h})).collect::<Vec<_>>(),
        })
    }

    pub fn text(&self) -> String {
        let k = self.checkpoint.as_str();
        if self.files.is_empty() {
            return format!("{}\n", t("repair_copy.out.clean", &[("k", k)]));
        }
        let list: Vec<Stray> = self.files.iter().map(|(s, _)| s.clone()).collect();
        let n = list.len().to_string();
        let head = if self.dry_run {
            t("repair_copy.out.would", &[("k", k), ("n", &n)])
        } else {
            t("repair_copy.out.done", &[("k", k), ("n", &n)])
        };
        let mut s = format!("{head}\n");
        for (f, h) in &self.files {
            s.push_str(&format!(
                "  {}\n",
                t(
                    "repair_copy.out.item",
                    &[
                        ("path", &f.shown()),
                        (
                            "change",
                            &t(&format!("repair_copy.change.{}", f.change), &[])
                        ),
                        ("hash", if h.is_empty() { "-" } else { h }),
                    ]
                )
            ));
        }
        s
    }
}

/// `bf repair copy <K> [--dry-run]`, under the engine's lock: refuses a checkpoint that is unknown,
/// closed, or has a fix or sync open, and a working copy in the middle of a merge or rebase.
pub fn repair(p: &Project, k: &str, dry_run: bool) -> R<Done> {
    // A landing turn merges and runs its suite in the checkpoint's copy with only its turn lock held:
    // that lock is taken first, in the order a landing takes them, and a turn that runs is waited out.
    let Some(_turn) = crate::lock::turn(p, k)? else {
        return Err(refuse_key("repair_copy.landing", k, &[]));
    };
    if crate::lock::turn_mark(p, k).exists() {
        return Err(refuse_key("repair_copy.landing", k, &[]));
    }
    let _lock = crate::lock::engine(p, &t("repair_copy.lock", &[("k", k)]))?;
    let st = events::require_chain(p)?;
    crate::run::need_run(&st)?;
    let pl = crate::plan::load(p)?;
    if !pl.checkpoints.iter().any(|c| c["id"].as_str() == Some(k)) {
        return Err(refuse_key("repair_copy.unknown", k, &[]));
    }
    if st.closed.contains_key(k) {
        return Err(refuse_key("repair_copy.closed", k, &[]));
    }
    if builds_there(&st, k) {
        return Err(refuse_key("repair_copy.building", k, &[]));
    }
    let top = p.work_dir().join(k);
    let wcs = working_copies(&top);
    if wcs.is_empty() {
        return Err(refuse_key("repair_copy.no_copy", k, &[]));
    }
    if let Some((_, wc)) = wcs.iter().find(|(_, wc)| mid_operation(wc)) {
        return Err(refuse_key(
            "repair_copy.mid_operation",
            k,
            &[("path", &wc.display().to_string())],
        ));
    }
    let list = stray(&top)?;
    // A folder git lists as one entry (a nested repository or a submodule) is not a file this command
    // can put back: it is refused before anything is logged.
    let nested: Vec<Stray> = list
        .iter()
        .filter(|s| {
            let wc = wcs
                .iter()
                .find(|(r, _)| *r == s.repo)
                .map(|(_, w)| w.as_path())
                .unwrap_or(&top);
            let f = wc.join(s.path.trim_end_matches('/'));
            f.is_dir() && !f.is_symlink()
        })
        .cloned()
        .collect();
    if !nested.is_empty() {
        return Err(refuse_key(
            "repair_copy.nested",
            k,
            &[("files", &line(&nested))],
        ));
    }
    let files: Vec<(Stray, String)> = list
        .into_iter()
        .map(|s| {
            let wc = wcs
                .iter()
                .find(|(r, _)| *r == s.repo)
                .map(|(_, w)| w.clone())
                .unwrap_or_else(|| top.clone());
            let h = file_hash(&wc, &s.path);
            (s, h)
        })
        .collect();
    if dry_run || files.is_empty() {
        return Ok(Done {
            checkpoint: k.to_string(),
            files,
            dry_run,
            seq: None,
        });
    }
    // The event is written before anything is discarded, so the log names every file that went.
    let heads: serde_json::Map<String, Value> = wcs
        .iter()
        .map(|(r, wc)| {
            (
                r.clone(),
                json!(gitx::run(wc, &["rev-parse", "HEAD"], &[])
                    .map(|o| o.stdout.trim().to_string())
                    .unwrap_or_default()),
            )
        })
        .collect();
    let ev = events::append(
        p,
        "checkpoint.copy.repaired",
        json!({
            "checkpoint": k,
            "heads": heads,
            "files": files.iter().map(|(s, h)| json!({"path": s.shown(), "change": s.change, "hash": h})).collect::<Vec<_>>(),
        }),
    )?;
    for (repo, wc) in &wcs {
        let mine: Vec<&Stray> = files
            .iter()
            .map(|(s, _)| s)
            .filter(|s| s.repo == *repo)
            .collect();
        if !mine.is_empty() {
            discard_in(k, wc, &mine)?;
        }
    }
    let left = stray(&top)?;
    if !left.is_empty() {
        return Err(refuse_owned(
            t("repair_copy.left.refused", &[("k", k)]),
            t("repair_copy.left.because", &[("files", &line(&left))]),
            vec![t("repair_copy.left.do_this.1", &[("k", k)])],
            t("repair_copy.left.worked_when", &[("k", k)]),
        ));
    }
    Ok(Done {
        checkpoint: k.to_string(),
        files,
        dry_run: false,
        seq: ev["seq"].as_u64(),
    })
}
