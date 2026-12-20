//! The code knowledge (component C-14, D-15, D-24, D-66): the note an agent writes about each code
//! repository for a space, the mark of the commit the engine read, and the places in briefs, `bf next`,
//! `bf doctor` and `bf space show` that name it. The note describes the code and has no force.

pub mod files;
pub mod note;
pub mod rescan;

use crate::events::workspace::{self, NoteSt};
use crate::events::{self, Event, Scope};
use crate::refusal::{from_key, R};
use crate::store::{layout, Project, Repo};
use crate::strings::t;
use crate::{gitx, spacefiles, util};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The role that writes a note.
pub const ROLE: &str = "knowledge-writer";
/// The most bytes a note may hold (D-66).
pub const MAX_BYTES: usize = 40_000;
/// The most lines of the list of changed files a writer's brief carries.
const MAX_CHANGED: usize = 300;

/// The path of a note relative to the space's folder.
fn rel_path(repo: &str) -> String {
    format!("code/{repo}.md")
}

/// The file of a note in the space's folder.
pub fn note_file(p: &Project, space: &str, repo: &str) -> PathBuf {
    spacefiles::space_dir(p, space).join(rel_path(repo))
}

/// The key of the token of a writer's directive: the subject names the repository.
pub fn token_key(repo: &str) -> String {
    format!("{}:{ROLE}", subject(repo))
}

fn subject(repo: &str) -> String {
    format!("KN-{repo}")
}

/// The detached copy a writer reads.
pub fn copy_path(p: &Project, repo: &str) -> PathBuf {
    p.copy_dir(subject(repo))
}

/// What one note looks like now.
#[derive(Clone, Debug)]
pub struct View {
    pub repo: String,
    pub path: PathBuf,
    pub commit: String,
    pub main: String,
    pub fresh: bool,
    /// The file is missing or no longer has the hash the engine took.
    pub changed: bool,
    pub marked: bool,
    pub asked: Option<workspace::AskedSt>,
}

fn commit_word(c: &str) -> String {
    if c.is_empty() {
        t("knowledge.commit.none", &[])
    } else {
        c.to_string()
    }
}

impl View {
    /// The line that names the note: the path, the commit and fresh or stale, with both commits when stale.
    pub fn line(&self) -> String {
        let path = self.path.to_string_lossy().to_string();
        let commit = commit_word(&self.commit);
        let mut s = if self.fresh {
            t(
                "knowledge.line.fresh",
                &[("repo", &self.repo), ("path", &path), ("commit", &commit)],
            )
        } else if self.commit == self.main {
            // The main branch stands at the note's commit, so an entry of the note is what is stale (R-100).
            t(
                "knowledge.line.stale_entries",
                &[("repo", &self.repo), ("path", &path), ("commit", &commit)],
            )
        } else {
            t(
                "knowledge.line.stale",
                &[
                    ("repo", &self.repo),
                    ("path", &path),
                    ("commit", &commit),
                    ("main", &commit_word(&self.main)),
                ],
            )
        };
        if self.changed {
            s = t(
                "knowledge.brief.changed",
                &[("line", &s), ("changed", &t("knowledge.line.changed", &[]))],
            );
        }
        s
    }
}

fn view_of(p: &Project, space: &str, repo: &Repo, n: &NoteSt) -> Option<View> {
    if !n.taken {
        return None;
    }
    let path = note_file(p, space, &repo.name);
    let changed = match std::fs::read(&path) {
        Ok(b) => util::sha256_hex(&b) != n.hash,
        Err(_) => true,
    };
    let main = crate::run::main_commit(repo).unwrap_or_default();
    Some(View {
        repo: repo.name.clone(),
        path,
        fresh: n.commit == main,
        commit: n.commit.clone(),
        main,
        changed,
        marked: n.marked,
        asked: n.asked.clone(),
    })
}

/// The notes taken for a space, one view for each code repository that has one. A note is fresh when the
/// main branch stands at its commit and no entry of it is stale.
pub fn views(p: &Project, space: &str) -> Vec<View> {
    scan_views(p, space, None, true).0
}

/// The notes of a space with their stale entries, for the repository named or for all. The tree of the
/// main branch is read once for each repository that has a note with entries.
fn scan_views(
    p: &Project,
    space: &str,
    only: Option<&str>,
    with_stale: bool,
) -> (Vec<View>, Vec<Stale>) {
    let Ok(ws) = workspace::replay_workspace(p) else {
        return (Vec::new(), Vec::new());
    };
    let acc = spacefiles::accepted_in(&ws, space);
    let mut vs = Vec::new();
    let mut stale = Vec::new();
    for r in p.repos.iter().filter(|r| only.is_none_or(|o| o == r.name)) {
        let Some(mut v) = ws
            .notes
            .get(&(space.to_string(), r.name.clone()))
            .and_then(|n| view_of(p, space, r, n))
        else {
            continue;
        };
        if with_stale {
            let mine = stale_of(p, space, r, &v, &acc);
            v.fresh = v.fresh && mine.is_empty();
            stale.extend(mine);
        }
        vs.push(v);
    }
    (vs, stale)
}

/// The same, with no stale mark, from a state of the workspace already replayed.
fn views_in(p: &Project, space: &str, ws: &workspace::WorkspaceState) -> Vec<View> {
    p.repos
        .iter()
        .filter_map(|r| {
            ws.notes
                .get(&(space.to_string(), r.name.clone()))
                .and_then(|n| view_of(p, space, r, n))
        })
        .collect()
}

/// The section of a design role's brief that names the code knowledge of the space.
pub fn brief_section(p: &Project, role: &str) -> String {
    // One list of roles says whose brief names the note (TH-3).
    if !crate::roles::get(role).is_some_and(|r| r.note) || p.layout.is_flat() {
        return String::new();
    }
    note_section(p, &[])
}

/// A stale entry of a note: its part and name, the files that made it stale and the cause.
#[derive(Clone, Debug)]
pub struct Stale {
    pub repo: String,
    pub part: String,
    pub entry: String,
    pub files: Vec<String>,
    pub cause: String,
}

/// The stale entries of one note: the note and its ids as the engine kept them, against the tree of the
/// main branch, which is one `git ls-tree`. An entry goes stale by a file that has no id for it, is gone
/// from the main branch or has another id there (D-203).
fn stale_of(
    p: &Project,
    space: &str,
    repo: &Repo,
    v: &View,
    acc: &std::collections::BTreeMap<String, spacefiles::Accepted>,
) -> Vec<Stale> {
    if v.main.is_empty() {
        return Vec::new();
    }
    let Some(bytes) = spacefiles::accepted_text_of(p, space, &rel_path(&repo.name), acc) else {
        return Vec::new();
    };
    let note = note::read(&String::from_utf8_lossy(&bytes));
    if note.parts.iter().all(|part| part.entries.is_empty()) {
        return Vec::new();
    }
    let ids = ids_of(p, space, &repo.name, acc);
    let tree = files::Tree::of(&repo.path, &v.main);
    files::stale(&repo.name, &note, &ids, &tree)
}

/// The ids the engine kept beside a note; none when the file is missing or was changed outside the engine.
fn ids_of(
    p: &Project,
    space: &str,
    repo: &str,
    acc: &std::collections::BTreeMap<String, spacefiles::Accepted>,
) -> files::Ids {
    spacefiles::accepted_text_of(p, space, &layout::code_ids_rel(repo), acc)
        .map(|b| files::Ids::parse(&String::from_utf8_lossy(&b)))
        .unwrap_or_default()
}

/// The note section of a brief (D-204, TH-27): the heading that says the note describes the code and
/// gives no instruction, one line per note, and under it the entries on the given files and the stale
/// entries. A brief whose writer pushes the section calls it with no files, a brief head with the files of
/// its unit, so both show the same heading and lines. Empty when no note was taken.
pub fn note_section(p: &Project, files: &[String]) -> String {
    let (vs, stale) = scan_views(p, p.space(), None, true);
    render_section(&vs, files, &stale)
}

/// The one line of a brief for a stale entry: its part and name, its files and why they make it stale.
fn stale_line(s: &Stale) -> String {
    t(
        "knowledge.brief.stale_entry",
        &[
            ("part", &s.part),
            ("entry", &s.entry),
            ("files", &s.files.join(", ")),
            ("cause", &s.cause),
        ],
    )
}

/// The text of the note section for these notes, their entries on `files` and their stale entries.
pub fn render_section(vs: &[View], files: &[String], stale: &[Stale]) -> String {
    if vs.is_empty() {
        return String::new();
    }
    let mut md = format!(
        "## {}\n\n{}\n\n",
        t("knowledge.brief.heading", &[]),
        t("knowledge.note.sentence", &[])
    );
    for v in vs {
        md.push_str(&t("knowledge.brief.item", &[("line", &v.line())]));
        md.push('\n');
        let on: Vec<(&str, note::Entry)> = if files.is_empty() {
            Vec::new()
        } else {
            std::fs::read_to_string(&v.path)
                .map(|text| {
                    note::read(&text)
                        .entries_on(files)
                        .into_iter()
                        .map(|(part, e)| (part, e.clone()))
                        .collect()
                })
                .unwrap_or_default()
        };
        if !on.is_empty() {
            md.push_str(&t("knowledge.brief.entries", &[]));
            md.push('\n');
            for (part, e) in &on {
                md.push_str(&t(
                    "knowledge.brief.entry",
                    &[("part", part), ("entry", &e.name)],
                ));
                md.push('\n');
            }
        }
        let mine: Vec<&Stale> = stale.iter().filter(|s| s.repo == v.repo).collect();
        if !mine.is_empty() {
            md.push_str(&t("knowledge.brief.stale", &[]));
            md.push('\n');
            for s in mine {
                md.push_str(&stale_line(s));
                md.push('\n');
            }
        }
    }
    md.push('\n');
    md
}

/// The files changed between two commits of a repository, as lines of `git diff --name-status`.
fn changed_files(repo: &Repo, from: &str, to: &str) -> Option<Vec<String>> {
    if from.is_empty() || to.is_empty() || from == to {
        return None;
    }
    let out = gitx::must(&repo.path, &["diff", "--name-status", from, to]).ok()?;
    let mut lines: Vec<String> = out.lines().map(|l| l.to_string()).collect();
    lines.truncate(MAX_CHANGED);
    Some(lines)
}

/// The part of a brief that tells the agent writing code knowledge what to write.
pub fn writer_brief(p: &Project, role: &str) -> String {
    if role != ROLE || p.layout.is_flat() || !p.layout.has_intent() {
        return String::new();
    }
    let Ok(ws) = workspace::replay_workspace(p) else {
        return String::new();
    };
    let space = p.space().to_string();
    let mut md = String::new();
    for repo in &p.repos {
        let Some(n) = ws.notes.get(&(space.clone(), repo.name.clone())) else {
            continue;
        };
        let Some(a) = n.asked.as_ref().filter(|a| a.intent == p.intent()) else {
            continue;
        };
        let token = crate::run::read_tokens(p)[token_key(&repo.name)]
            .as_str()
            .unwrap_or("")
            .to_string();
        let draft = draft_path(p, &repo.name).to_string_lossy().to_string();
        md.push_str(&format!("## {}\n\n", t("knowledge.writer.heading", &[])));
        md.push_str(&format!(
            "{}\n\n",
            t(
                "knowledge.writer.repo",
                &[("repo", &repo.name), ("commit", &commit_word(&a.commit))]
            )
        ));
        if a.commit.is_empty() {
            md.push_str(&format!("{}\n\n", t("knowledge.writer.empty", &[])));
        } else {
            md.push_str(&format!(
                "{}\n\n",
                t("knowledge.writer.copy", &[("copy", &a.copy)])
            ));
        }
        md.push_str(&format!("{}\n\n", t("knowledge.writer.what", &[])));
        md.push_str(&format!("{}\n\n", t("knowledge.writer.format", &[])));
        md.push_str(&format!(
            "{}\n\n",
            t("knowledge.writer.draft", &[("draft", &draft)])
        ));
        md.push_str(&format!(
            "{}\n\n",
            t(
                "knowledge.writer.limits",
                &[("max", &MAX_BYTES.to_string())]
            )
        ));
        md.push_str(&format!(
            "{}\n\n",
            t(
                "knowledge.writer.put",
                &[
                    ("space", &space),
                    ("intent", p.intent()),
                    ("repo", &repo.name),
                    ("draft", &draft),
                    ("token", &token)
                ]
            )
        ));
        // What a put must say it read (R-100).
        md.push_str(&format!("{}\n\n", t("knowledge.writer.read", &[])));
        // The old note and the files changed since its commit, so the writer keeps what still holds.
        let old = if n.taken {
            std::fs::read_to_string(note_file(p, &space, &repo.name)).ok()
        } else {
            None
        };
        match old {
            Some(text) => {
                md.push_str(&format!(
                    "{}\n\n```\n{}\n```\n\n",
                    t(
                        "knowledge.writer.old",
                        &[("commit", &commit_word(&n.commit))]
                    ),
                    text
                ));
                md.push_str(&format!("{}\n\n", t("knowledge.writer.changed", &[])));
                match changed_files(repo, &n.commit, &a.commit) {
                    Some(files) => md.push_str(&format!("```\n{}\n```\n\n", files.join("\n"))),
                    None => {
                        md.push_str(&format!("{}\n\n", t("knowledge.writer.changed_none", &[])))
                    }
                }
                // The entries `bf knowledge show` marks stale, so the next rescan reads or names their files.
                let (_, stale) = scan_views(p, &space, Some(&repo.name), true);
                if !stale.is_empty() {
                    md.push_str(&format!("{}\n\n", t("knowledge.writer.stale", &[])));
                    for s in &stale {
                        md.push_str(&stale_line(s));
                        md.push('\n');
                    }
                    md.push('\n');
                }
            }
            None => md.push_str(&format!("{}\n\n", t("knowledge.writer.old_none", &[]))),
        }
        md.push_str(&format!(
            "## {}\n\n{}\n\n## {}\n\n{}\n",
            t("knowledge.writer.limits_heading", &[]),
            t(
                "knowledge.writer.limits_line",
                &[("minutes", &p.policy.limits.idle_minutes.to_string())]
            ),
            t("knowledge.writer.rules_heading", &[]),
            t("knowledge.writer.rules", &[])
        ));
        break;
    }
    md
}

/// The writer's draft: in the drafts folder of this session's checkout, which the engine makes before it
/// names the path (J17).
fn draft_path(p: &Project, repo: &str) -> PathBuf {
    let dir = p
        .hand_in_folder(&p.layout.drafts_dir())
        .unwrap_or_else(|_| p.hand_in(&p.layout.drafts_dir()));
    dir.join(format!("knowledge-{repo}.md"))
}

/// Whether a design is at its start: the intent holds no record yet.
fn design_start(p: &Project) -> bool {
    p.list_records(None).map(|r| r.is_empty()).unwrap_or(false)
}

/// Whether the write asked for at `at` is still in flight: its writer has not passed the idle limit.
fn in_flight(p: &Project, at: &str) -> bool {
    let limit = p.policy.limits.idle_minutes.saturating_mul(60);
    util::now_secs() < util::parse_rfc3339(at).saturating_add(limit)
}

/// Remove a writer's copy, through git, and what is left of its folder.
fn remove_copy(repo: &Repo, path: &std::path::Path) {
    if path.join(".git").exists() {
        let _ = gitx::run(
            &repo.path,
            &["worktree", "remove", "--force", &path.to_string_lossy()],
            &[],
        );
    }
    let _ = gitx::run(&repo.path, &["worktree", "prune"], &[]);
    if path.exists() {
        let _ = std::fs::remove_dir_all(path);
        let _ = gitx::run(&repo.path, &["worktree", "prune"], &[]);
    }
}

/// Make the detached copy of the main branch at `commit`. A repository with no commit gets an empty folder.
fn make_copy(p: &Project, repo: &Repo, commit: &str) -> R<PathBuf> {
    remove_copy(repo, &copy_path(p, &repo.name));
    let dest = p.place_copy(subject(&repo.name))?;
    if commit.is_empty() {
        std::fs::create_dir_all(&dest)?;
        return Ok(dest);
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let o = gitx::run(
        &repo.path,
        &[
            "worktree",
            "add",
            "--detach",
            &dest.to_string_lossy(),
            commit,
        ],
        &[],
    )?;
    if !o.ok {
        return Err(from_key(
            "knowledge.copy.failed",
            &[("repo", &repo.name), ("why", &o.stderr)],
        ));
    }
    Ok(dest)
}

/// The directive of the writer for one repository, with its brief written.
fn writer_directive(p: &Project, repo: &Repo, commit: &str, copy: &str) -> R<Value> {
    let key = token_key(&repo.name);
    let token = crate::run::issue_token(p, &key)?;
    crate::cost::note_tokens(p);
    let brief = crate::roles::brief(p, crate::roles::DESIGN, ROLE)?;
    Ok(json!({
        "role": ROLE, "action": "write-code-knowledge", "space": p.space(), "repo": repo.name,
        "commit": commit, "working_copy": copy, "brief": brief.to_string_lossy(),
        "draft": draft_path(p, &repo.name).to_string_lossy(),
        "token": token,
        "limits": {"idle_minutes": p.policy.limits.idle_minutes, "max_bytes": MAX_BYTES},
        "note": t("knowledge.directive.note", &[("repo", &repo.name), ("copy", copy)]),
        "commands": [format!("bf brief {} --role {ROLE}", crate::roles::DESIGN)],
    }))
}

/// The directives `bf next` adds for code knowledge that is missing or stale (R-24, D-24, D-66).
pub fn next_directive(p: &Project) -> Vec<Value> {
    try_next(p).unwrap_or_default()
}

fn try_next(p: &Project) -> R<Vec<Value>> {
    // The first intent of an old project is designed without a note, and none is written for it (D-5).
    if p.layout.is_flat() || !p.layout.has_intent() || p.repos.is_empty() {
        return Ok(Vec::new());
    }
    let st = events::replay(p)?;
    if st.active_run().is_some() || st.gate_passed("plan", None) {
        return Ok(Vec::new());
    }
    let ws = workspace::replay_workspace(p)?;
    let space = p.space().to_string();
    if !ws
        .intents
        .contains_key(&(space.clone(), p.intent().to_string()))
    {
        return Ok(Vec::new());
    }
    let start = design_start(p);
    let mut out: Vec<Value> = Vec::new();
    for repo in &p.repos {
        let n = ws
            .notes
            .get(&(space.clone(), repo.name.clone()))
            .cloned()
            .unwrap_or_default();
        let main = crate::run::main_commit(repo).unwrap_or_default();
        let asked = n.asked.clone();
        // A write in flight for this intent is given again; one for another intent is waited for.
        if let Some(a) = asked.as_ref().filter(|a| in_flight(p, &a.at)) {
            if a.intent == p.intent() {
                if !std::path::Path::new(&a.copy).exists() {
                    make_copy(p, repo, &a.commit)?;
                }
                out.push(writer_directive(p, repo, &a.commit, &a.copy)?);
                // One repository at a time keeps the brief to one note.
                break;
            }
            out.push(
                json!({"role": "conductor", "action": "wait-code-knowledge", "info": true,
                "space": space, "repo": repo.name,
                "note": t("knowledge.directive.wait", &[("repo", &repo.name), ("space", &space)])}),
            );
            continue;
        }
        let needs = n.marked || (start && (!n.taken || n.commit != main));
        if !needs {
            continue;
        }
        let lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
        // Another intent may have asked between the replay above and the lock: look again under the lock
        // (D-66, one write in flight for a space and a repository).
        let again = workspace::replay_workspace(p)?;
        let fresh_ask = again
            .notes
            .get(&(space.clone(), repo.name.clone()))
            .and_then(|n| n.asked.clone())
            .filter(|a| in_flight(p, &a.at));
        if let Some(a) = fresh_ask {
            drop(lock);
            if a.intent == p.intent() {
                out.push(writer_directive(p, repo, &a.commit, &a.copy)?);
                break;
            }
            out.push(
                json!({"role": "conductor", "action": "wait-code-knowledge", "info": true,
                "space": space, "repo": repo.name,
                "note": t("knowledge.directive.wait", &[("repo", &repo.name), ("space", &space)])}),
            );
            continue;
        }
        let copy = make_copy(p, repo, &main)?;
        let copy_s = copy.to_string_lossy().to_string();
        events::append_to(
            p,
            &Scope::Workspace,
            Event::new(
                "knowledge.asked",
                json!({"space": space, "intent": p.intent(), "repo": repo.name,
                    "commit": main, "copy": copy_s}),
            ),
        )?;
        drop(lock);
        out.push(writer_directive(p, repo, &main, &copy_s)?);
        break;
    }
    Ok(out)
}

/// The lines `bf doctor` adds for code knowledge, as a name and a note.
pub fn doctor_lines(p: &Project) -> Vec<(String, String)> {
    match workspace::replay_workspace(p) {
        Ok(ws) => doctor_lines_in(p, &ws),
        Err(_) => Vec::new(),
    }
}

/// The same, from a state of the workspace already replayed.
pub fn doctor_lines_in(p: &Project, ws: &workspace::WorkspaceState) -> Vec<(String, String)> {
    let spaces: Vec<String> = ws
        .notes
        .keys()
        .map(|(s, _)| s.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut out = Vec::new();
    for space in spaces {
        for v in views_in(p, &space, ws).into_iter().filter(|v| v.changed) {
            out.push((
                t("knowledge.doctor.name", &[]),
                t(
                    "knowledge.doctor.changed",
                    &[
                        ("repo", &v.repo),
                        ("space", &space),
                        ("path", &v.path.to_string_lossy()),
                    ],
                ),
            ));
        }
    }
    out
}

/// The notes of code knowledge that `bf space show` lists, each as a line.
pub fn space_show_notes(p: &Project, space: &str) -> Vec<String> {
    views(p, space).into_iter().map(|v| v.line()).collect()
}

/// Whether a character may not stand in a note: a control character other than a line break and a
/// tab, a zero-width one, one that changes the direction of text, or an invisible tag character (TH-3).
pub fn bad_char(c: char) -> bool {
    if c.is_control() {
        return c != '\n' && c != '\t';
    }
    crate::spacefiles::edit::invisible(c)
}

/// The checks of the text of a note before it is taken: size, text, characters and engine markers.
pub fn check_note(repo: &str, bytes: &[u8]) -> R<String> {
    if bytes.len() > MAX_BYTES {
        return Err(from_key(
            "knowledge.too_big",
            &[
                ("repo", repo),
                ("size", &bytes.len().to_string()),
                ("max", &MAX_BYTES.to_string()),
            ],
        ));
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Err(from_key("knowledge.not_text", &[("repo", repo)]));
    };
    if text.chars().any(bad_char) {
        return Err(from_key("knowledge.bad_char", &[("repo", repo)]));
    }
    if text.contains("<!-- bf:") || text.contains("<!--bf:") {
        return Err(from_key("knowledge.marker", &[("repo", repo)]));
    }
    Ok(text.to_string())
}

fn repo_of<'a>(p: &'a Project, name: &str) -> R<&'a Repo> {
    layout::check_repo_name(name)?;
    p.repos
        .iter()
        .find(|r| r.name == name)
        .ok_or_else(|| from_key("knowledge.unknown_repo", &[("repo", name)]))
}

/// `bf knowledge put`: take the note a writer hands in (D-66). The put says what it read: the paths of
/// `--read` for a focused rescan, or `--full` for a full scan (R-100).
pub fn put(
    p: &Project,
    repo_name: &str,
    file: Option<&str>,
    token: Option<&str>,
    cost: Option<f64>,
    read: &[String],
    full: bool,
) -> R<Value> {
    let repo = repo_of(p, repo_name)?;
    let key = token_key(&repo.name);
    if !crate::run::holds_token(p, &key, token) {
        return Err(from_key("knowledge.token", &[("repo", &repo.name)]));
    }
    let space = p.space().to_string();
    let ws = workspace::replay_workspace(p)?;
    let asked = ws
        .notes
        .get(&(space.clone(), repo.name.clone()))
        .and_then(|n| n.asked.clone())
        .filter(|a| a.intent == p.intent())
        .ok_or_else(|| from_key("knowledge.no_offer", &[("repo", &repo.name)]))?;
    let scan = rescan::Scan::from_flags(&repo.name, read, full)?;
    let Some(file) = file.filter(|f| std::path::Path::new(f).is_file()) else {
        return Err(from_key("knowledge.need_file", &[("repo", &repo.name)]));
    };
    let bytes = std::fs::read(file)?;
    let body = check_note(&repo.name, &bytes)?;
    // The parts and entries of the note, after the checks of its text (C-31, C-33).
    crate::artifacts::require(p, crate::artifacts::KNOWLEDGE_NOTE, &json!({"note": body}))?;
    let new = note::parse(&repo.name, &body)?;
    // The mark is the commit the engine read itself, in the copy the writer read, never the writer's word.
    let copy = PathBuf::from(&asked.copy);
    let commit = if copy.join(".git").exists() {
        gitx::must(&copy, &["rev-parse", "HEAD"]).unwrap_or_else(|_| asked.commit.clone())
    } else {
        asked.commit.clone()
    };
    let header = t(
        "knowledge.note.header",
        &[
            ("repo", &repo.name),
            ("commit", &commit_word(&commit)),
            ("time", &util::now()),
        ],
    );
    let full = format!("{header}\n\n{body}");
    // Taking the note is one write through the function every write goes through.
    crate::cost::note_tokens(p);
    let lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    let rel = rel_path(&repo.name);
    // The rescan is judged against the note in force, entry by entry, and the files of the copy the writer read.
    let old_text = spacefiles::accepted_text(p, &space, &rel)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    rescan::judge(
        &repo.name,
        &note::read(&old_text),
        &new,
        &scan,
        &rescan::Files::of_copy(&copy),
    )?;
    // The ids of the files this put read, beside the note in the same write (D-203): the ids of the commit
    // of the copy, and the old id of every path the put did not read.
    let tree = if copy.join(".git").exists() {
        files::Tree::of(&copy, "HEAD")
    } else {
        files::Tree::default()
    };
    let acc = spacefiles::accepted(p, &space)?;
    let ids = files::next_ids(&ids_of(p, &space, &repo.name, &acc), &new, &scan, &tree);
    let hash = util::sha256_hex(full.as_bytes());
    spacefiles::write(
        p,
        &lock,
        &space,
        &[
            spacefiles::Change::put(&rel, full.into_bytes()),
            spacefiles::Change::put(&layout::code_ids_rel(&repo.name), ids.render().into_bytes()),
        ],
        "knowledge.put",
        json!({"repo": repo.name, "intent": p.intent(), "commit": commit, "hash": hash}),
    )?;
    drop(lock);
    remove_copy(repo, &copy);
    // The writer's work makes no unit event: its cost is recorded against the space in the workspace log.
    crate::cost::mark_reported(p, token, false, cost);
    crate::run::spend_token(p, &key)?;
    Ok(
        json!({"repo": repo.name, "space": space, "commit": commit, "hash": hash, "scan": scan.word(),
        "path": note_file(p, &space, &repo.name).to_string_lossy(),
        "said": t("knowledge.put.done", &[("repo", &repo.name), ("commit", &commit_word(&commit))])}),
    )
}

/// `bf knowledge refresh`: mark the note of one repository for rewriting, on the human's request (D-24).
pub fn refresh(p: &Project, repo_name: &str) -> R<Value> {
    let repo = repo_of(p, repo_name)?;
    let space = p.space().to_string();
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    events::append_to(
        p,
        &Scope::Workspace,
        Event::new(
            "knowledge.refreshed",
            json!({"space": space, "repo": repo.name}),
        ),
    )?;
    Ok(json!({"repo": repo.name, "space": space,
        "said": t("knowledge.refresh.done", &[("repo", &repo.name), ("space", &space)])}))
}

/// The stale entries of one note under their parts, in the order of the note.
fn stale_by_part(stale: &[&Stale]) -> Value {
    let mut by: serde_json::Map<String, Value> = serde_json::Map::new();
    for s in stale {
        let list = by
            .entry(s.part.clone())
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .expect("a list");
        list.push(json!({"entry": s.entry, "files": s.files, "cause": s.cause}));
    }
    Value::Object(by)
}

/// The lines `bf knowledge show` prints for the stale entries of one note, each part once with its entries.
fn stale_lines(stale: &[&Stale]) -> Vec<String> {
    if stale.is_empty() {
        return Vec::new();
    }
    let mut lines = vec![t("knowledge.show.stale_head", &[])];
    for part in note::PARTS {
        let here: Vec<&&Stale> = stale.iter().filter(|s| s.part == part).collect();
        if here.is_empty() {
            continue;
        }
        lines.push(t("knowledge.show.stale_part", &[("part", part)]));
        for s in here {
            lines.push(t(
                "knowledge.show.stale_entry",
                &[
                    ("entry", &s.entry),
                    ("files", &s.files.join(", ")),
                    ("cause", &s.cause),
                ],
            ));
        }
    }
    lines
}

/// `bf knowledge show`: the notes of the space, or one note with its text. The stale entries of a note
/// stand under their parts, and a note is called fresh only with none (R-100).
pub fn show(p: &Project, repo_name: Option<&str>) -> R<Value> {
    let space = p.space().to_string();
    let only = match repo_name {
        Some(n) => Some(repo_of(p, n)?.name.clone()),
        None => None,
    };
    let (vs, stale) = scan_views(p, &space, only.as_deref(), true);
    let notes: Vec<Value> = vs
        .iter()
        .map(|v| {
            let mine: Vec<&Stale> = stale.iter().filter(|s| s.repo == v.repo).collect();
            let mut m = json!({"repo": v.repo, "path": v.path.to_string_lossy(), "commit": v.commit,
                "main": v.main, "state": t(if v.fresh { "knowledge.state.fresh" } else { "knowledge.state.stale" }, &[]),
                "fresh": v.fresh, "changed_outside": v.changed, "marked": v.marked, "line": v.line(),
                "stale": stale_by_part(&mine), "stale_lines": stale_lines(&mine)});
            if repo_name.is_some() {
                m["text"] = json!(std::fs::read_to_string(&v.path).unwrap_or_default());
            }
            if let Some(a) = &v.asked {
                m["asked"] = json!({"intent": a.intent, "commit": a.commit});
            }
            m
        })
        .collect();
    Ok(json!({"space": space, "notes": notes}))
}
