//! Duties: what a worker shows before it hands work back. The lead sets them and they belong to one intent. The
//! log holds them (`duty.added`, `duty.dropped`) with every record and piece of evidence that was attached
//! (`duty.proved`); a check is proved by a receipt of the engine's own runner. This module reads all of it,
//! says which duties hold for somebody and what each one was shown with, and keeps the quick copy for the end of
//! a turn. It judges no record: it names who attached it.

use crate::around::checklist::{HandbackDoubt, Rule, Rules, RulesSet};
use crate::around::hooktable::{self, Scope};
use crate::around::job_branch::{short, JobBranch};
use crate::around::limits;
use crate::context::caller::who::{under_another, Who};
use crate::refusal::R;
use crate::state::checks::{Lack, Under};
pub(crate) use crate::state::duties::any;
pub use crate::state::duties::{
    argv_of, checkout_id, copy_from, drop_quick, fold, who_json, About, Attached, Book, Duty,
    Owner, Proof, Ran, Seal,
};
use crate::state::duties::{
    attached_of, by_time, names, quick_dir, quick_file, ran_of, text, who_of, write_quick, Quick,
    QuickShown,
};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use crate::verify::content;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The largest file `bf duty prove` takes, in bytes.
pub const MAX_FILE: u64 = 10 * 1024 * 1024;

/// What a duty was shown with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Met {
    Shown(String),
    /// It is open, with what falls short when something is there.
    Missing(Option<String>),
}

/// A name for somebody in a sentence.
fn who_words(who: Option<&Who>) -> String {
    match who {
        None => t("duties.by.untold", &[]),
        Some(w) if w.agent.is_empty() => t("duties.by.session", &[("session", &w.session)]),
        Some(w) => t(
            "duties.by.agent",
            &[
                ("session", &w.session),
                ("agent", &w.agent),
                ("role", &w.role),
            ],
        ),
    }
}

/// Everything on duties of the intent in hand. The receipts are read only when a check is among the duties.
pub fn book(cx: &mut Cx) -> R<Book> {
    let p = cx.project().clone();
    if !p.layout.has_intent() {
        return Ok(Book::default());
    }
    let reader = crate::reader::is_reader(&p);
    let mut book = fold(&cx.log_lines()?);
    if reader {
        let (attached, torn) = noted(&p);
        book.attached.extend(attached);
        book.torn = torn;
    }
    if book.duties.iter().any(|d| d.proof == Proof::Check) {
        let receipts = cx.receipts()?;
        for r in receipts.iter() {
            let Some(mut ran) = ran_of(r, reader, &book.checks) else {
                continue;
            };
            if let Some(d) = book.duties.iter().find(|d| d.name == ran.duty) {
                ran.set = d.number_for(&text(&r.v, "duty_line"), ran.set);
            }
            book.ran.push(ran);
        }
        by_time(&mut book.ran);
    }
    Ok(book)
}

/// Where a machine without the key keeps what it attached: the project's local folder, which does not travel.
fn notes_file(p: &Project) -> PathBuf {
    p.layout.intent_bf().join("duties.proved.jsonl")
}

/// What is noted there, and how many lines cannot be read.
fn noted(p: &Project) -> (Vec<Attached>, usize) {
    let text = util::lines_text(&notes_file(p));
    let lines = text.lines().filter(|l| !l.trim().is_empty());
    let all: Vec<Option<Value>> = lines.map(|l| serde_json::from_str(l).ok()).collect();
    let torn = all.iter().filter(|v| v.is_none()).count();
    let whole = all.iter().flatten();
    (whole.map(|v| attached_of(v, false)).collect(), torn)
}

pub fn note(p: &Project, line: &Value) -> R<()> {
    let file = notes_file(p);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    util::append_line(&file, &line.to_string())?;
    Ok(())
}

/// The hashes of the checkouts as they are now, each taken once.
pub struct Now<'a> {
    p: &'a Project,
    reader: bool,
    dirs: BTreeMap<String, BTreeMap<String, PathBuf>>,
    seen: BTreeMap<(String, String), Option<String>>,
    /// The commit that a checkout stands on, with the hash of its files.
    heads: BTreeMap<(String, String), Option<(String, String)>>,
    /// For a hand-back: the repositories and the checkouts of them that the caller works in.
    here: Vec<(String, String)>,
    /// For a hand-back: the branch of its job.
    job: Option<JobBranch<'a>>,
}

impl Now<'_> {
    pub fn of(p: &Project) -> Now<'_> {
        Now {
            p,
            reader: crate::reader::is_reader(p),
            dirs: BTreeMap::new(),
            seen: BTreeMap::new(),
            heads: BTreeMap::new(),
            here: Vec::new(),
            job: None,
        }
    }

    /// The same for a hand-back, which looks at the caller's own checkouts too and at the branch of the job.
    pub(crate) fn at_handback<'a>(p: &'a Project, job: JobBranch<'a>) -> Now<'a> {
        let places = content::places_of(p, &[]).unwrap_or_default();
        let here = places
            .into_iter()
            .map(|place| (place.repo, checkout_id(&place.dir)))
            .collect();
        Now {
            here,
            job: Some(job),
            ..Now::of(p)
        }
    }

    /// Whether the caller works in a checkout that was not looked at when a file was attached, and that holds
    /// other files than the one that was.
    fn works_elsewhere(&mut self, places: &[(String, String, String)]) -> bool {
        let here = self.here.clone();
        here.iter().any(|(repo, checkout)| {
            let mut kept = places.iter().filter(|(r, _, _)| r == repo).peekable();
            if kept.peek().is_none() || kept.clone().any(|(_, c, _)| c == checkout) {
                return false;
            }
            let now = self.files(repo, checkout);
            !kept.any(|(_, _, files)| now.as_ref() == Some(files))
        })
    }

    /// The hash of the files a checkout of a repository holds now, or none when it is not found here.
    fn files(&mut self, repo: &str, checkout: &str) -> Option<String> {
        let key = (repo.to_string(), checkout.to_string());
        if let Some(known) = self.seen.get(&key) {
            return known.clone();
        }
        let whole = self.p.workspace;
        let now = self
            .dir(repo, checkout)
            .and_then(|dir| content::disk_hash(&dir, whole).ok());
        self.seen.insert(key, now.clone());
        now
    }

    /// The folder of a checkout by its name in a receipt.
    fn dir(&mut self, repo: &str, checkout: &str) -> Option<PathBuf> {
        let p = self.p;
        let dirs = self
            .dirs
            .entry(repo.to_string())
            .or_insert_with(|| checkouts(p, repo));
        dirs.get(checkout).cloned()
    }

    /// The commit that holds the files of a run on changes that were in no commit then: the one of the job's branch, or
    /// the one that the checkout of the run stands on now. None when they are in neither.
    fn holder(&mut self, r: &Ran) -> Option<String> {
        if !is_uncommitted(r) {
            return None;
        }
        if let Some(commit) = self.job.as_ref().and_then(|job| job.holder(r)) {
            return Some(commit);
        }
        let key = (r.repo.clone(), r.checkout.clone());
        if !self.heads.contains_key(&key) {
            let whole = self.p.workspace;
            let head = self.dir(&r.repo, &r.checkout).and_then(|dir| {
                let commit = content::head_commit(&dir).ok()?;
                let files = content::tree_files_hash(&dir, &commit, whole).ok()?;
                Some((commit, files))
            });
            self.heads.insert(key.clone(), head);
        }
        let (commit, files) = self.heads.get(&key)?.as_ref()?;
        (*files == r.content).then(|| commit.clone())
    }
}

/// The checkouts of a repository on this machine by their names in a receipt: the main one and its worktrees.
fn checkouts(p: &Project, repo: &str) -> BTreeMap<String, PathBuf> {
    let Ok(repo) = p.repo(repo) else {
        return BTreeMap::new();
    };
    let listing = crate::gitx::run(&repo.path, &["worktree", "list", "--porcelain"], &[]);
    let trees = listing
        .map(|o| crate::around::worktrees::parse_porcelain(&o.stdout))
        .unwrap_or_default();
    std::iter::once(repo.path.clone())
        .chain(trees.into_iter().filter(|w| !w.bare).map(|w| w.path))
        .map(|dir| (checkout_id(&dir), dir))
        .collect()
}

/// Whom the head line of a job names: a role or a session, also in the form that a scope has.
pub fn for_of(head: &crate::jobs::Head) -> String {
    let given = head.for_who.as_deref().unwrap_or("").trim();
    let named = given
        .strip_prefix("role:")
        .or_else(|| given.strip_prefix("session:"));
    named.unwrap_or(given).trim().to_string()
}

/// Whether a duty holds for somebody.
pub fn applies(d: &Duty, o: &Owner) -> bool {
    let is = |a: &str, b: &str| !a.is_empty() && a == b;
    match &d.scope {
        Scope::Everyone => true,
        Scope::Session { id } => is(id, &o.who.session) || is(id, &o.job_for),
        Scope::Role { role } => is(role, &o.who.role) || is(role, &o.job_for),
    }
}

/// Whether a run is the owner's own: a session answers for its agents, an agent for itself. A run by somebody the
/// engine could not tell counts, and its line says so.
fn own_run(by: Option<&Who>, o: &Owner) -> bool {
    let Some(by) = by else {
        return true;
    };
    o.who.session.is_empty()
        || by.session == o.who.session && (o.who.agent.is_empty() || by.agent == o.who.agent)
}

/// Whether the one who attached a file is the one who owes the duty: the caller itself, or the worker session whose
/// agent the caller is. A session hands back for its agents, so there an agent of the role that the duty or the job is for
/// owes it too. With a caller the engine could not tell, it may be any agent of the session.
fn owes(d: &Duty, by: &Who, o: &Owner) -> bool {
    let caller = by.session == o.who.session
        && (o.untold || by.agent == o.who.agent || (o.under && by.agent.is_empty()));
    let of_role = |role: &str| o.who.agent.is_empty() && !by.role.is_empty() && by.role == role;
    caller
        || of_role(&o.job_for)
        || matches!(&d.scope, Scope::Role { role } if of_role(role))
        || (by.agent.is_empty() && by.session == o.job_for)
        || (by.agent.is_empty() && matches!(&d.scope, Scope::Session { id } if *id == by.session))
}

/// Why an attached file does not meet the duty, or nothing when it does. A machine without the key can tell
/// nobody, and holds nothing for that.
fn attached_fault(d: &Duty, by: Option<&Who>, o: &Owner, reader: bool) -> Option<&'static str> {
    if !d.firm || reader {
        return None;
    }
    match by {
        None => Some("duties.fault.untold"),
        Some(by) if owes(d, by, o) => Some("duties.fault.own"),
        Some(_) => None,
    }
}

/// What a duty was shown with, for one owner.
pub fn look(book: &Book, d: &Duty, o: &Owner, now: &mut Now) -> Met {
    match d.proof {
        Proof::Check => look_runs(book, d, o, now),
        _ => look_files(book, d, o, now),
    }
}

fn look_runs(book: &Book, d: &Duty, o: &Owner, now: &mut Now) -> Met {
    match book.checks.under(&d.check) {
        _ if d.check.is_empty() => {}
        Under::One(_) => {}
        Under::Nothing => {
            return Met::Missing(Some(t("duties.fault.check_gone", &[("check", &d.check)])))
        }
        Under::Contested => {
            return Met::Missing(Some(t(
                "duties.fault.check_contested",
                &[("check", &d.check)],
            )))
        }
    }
    let mut newest = None;
    let mut failed: Vec<&Ran> = Vec::new();
    for r in book.ran.iter().rev() {
        let of_duty = r.duty == d.name && r.set == d.set && own_run(r.by.as_ref(), o);
        if !of_duty {
            continue;
        }
        if !d.takes(r) {
            if let Some(why) = check_fault(d, r, now.reader) {
                newest = newest.or(Some((r, why)));
            }
            continue;
        }
        match run_fault(r, now) {
            None => {
                let mut said = run_words(d, r, now);
                let note = now.job.as_ref().and_then(|job| job.note(&r.repo));
                said.push_str(&note.unwrap_or_default());
                said.push_str(&beside(book, d, r, o, now));
                if let Some(f) = failed.iter().find(|f| !f.is_on_files_of(r)) {
                    said.push_str(&other_run("duties.proof.newer_failed", f, now));
                }
                return Met::Shown(said);
            }
            Some(why) => {
                if r.exit != 0 && r.seal != Seal::Broken {
                    failed.push(r);
                }
                newest = newest.or(Some((r, why)));
            }
        }
    }
    Met::Missing(newest.map(|(r, why)| {
        let mut said = run_words(d, r, now);
        said.push_str(&beside(book, d, r, o, now));
        t("duties.short", &[("proof", &said), ("why", &why)])
    }))
}

/// Whether a run is of the command that proves a duty, and its receipt was not changed. One without a seal is among them:
/// it meets no duty where the key is, and that it failed is said all the same.
fn is_of(d: &Duty, r: &Ran) -> bool {
    r.duty == d.name && r.set == d.set && d.takes(r) && r.seal != Seal::Broken
}

/// The runs on the same files that ended the other way: every one that failed beside a run that passed, and the newest
/// that passed beside one that failed. Whoever made them and whatever their times say, for two clocks may disagree and
/// then nobody can tell which came later.
fn beside(book: &Book, d: &Duty, r: &Ran, o: &Owner, now: &mut Now) -> String {
    let passed = r.exit == 0;
    let others = book.ran.iter().rev();
    let others = others.filter(|x| is_of(d, x) && x.is_on_files_of(r) && (x.exit == 0) != passed);
    let most = if passed { usize::MAX } else { 1 };
    let mut said = String::new();
    for x in others.filter(|_| d.takes(r)).take(most) {
        said.push_str(&other_run("duties.proof.same_files", x, now));
        match &x.by {
            None if x.session != o.who.session => said.push_str(&run_by_untold(x)),
            Some(by) if !own_run(Some(by), o) => {
                let by = who_words(Some(by));
                said.push_str(&t("duties.proof.runner", &[("by", &by)]));
            }
            _ => {}
        }
        if x.seal == Seal::None {
            said.push_str(&t("duties.proof.not_sealed", &[]));
        }
    }
    said
}

/// A run that is named beside the one a line is about.
fn other_run(key: &str, r: &Ran, now: &mut Now) -> String {
    let parts = [
        ("id", r.id.as_str()),
        ("exit", &r.exit.to_string()),
        ("place", &run_place(r)),
        ("commit", &run_commit(r, now.holder(r).as_deref())),
    ];
    t(key, &parts)
}

/// Why a receipt is of another command than the one that proves the duty, or nothing when it is of that one or the duty
/// names none.
fn check_fault(d: &Duty, r: &Ran, reader: bool) -> Option<String> {
    if d.takes(r) {
        return None;
    }
    let key = match r.check {
        _ if r.seal == Seal::Broken => "duties.fault.seal",
        _ if r.seal == Seal::None && !reader => "duties.fault.unsealed",
        Err(Lack::Gone) => "duties.fault.of_a_check_gone",
        Err(Lack::Contested) => "duties.fault.of_a_check_contested",
        _ if d.check.is_empty() => "duties.fault.of_another_command",
        _ => "duties.fault.of_another_check",
    };
    Some(t(key, &[("command", &d.command)]))
}

/// Why a receipt does not count now, or nothing when it does.
fn run_fault(r: &Ran, now: &mut Now) -> Option<String> {
    let said = |key: &str| Some(t(key, &[]));
    match r.seal {
        Seal::Broken => return said("duties.fault.seal"),
        Seal::None if !now.reader => return said("duties.fault.unsealed"),
        _ => {}
    }
    if r.exit != 0 {
        return said("duties.fault.exit");
    }
    if let Some(why) = now.job.as_ref().and_then(|job| job.fault(r)) {
        return Some(why);
    }
    match now.files(&r.repo, &r.checkout) {
        None => said("duties.fault.not_compared"),
        Some(files) if files != r.content => said("duties.fault.older"),
        Some(_) => None,
    }
}

/// Where a run took place: the repository and the branch.
fn run_place(r: &Ran) -> String {
    let key = match r.branch.as_str() {
        "" => "duties.place.repo",
        // On no branch the start of the commit stands in its place.
        b if r.commit.starts_with(b) => "duties.place.no_branch",
        _ => "duties.place.branch",
    };
    t(key, &[("repo", &r.repo), ("branch", &r.branch)])
}

/// Whether a run was on other files than its commit holds.
fn is_uncommitted(r: &Ran) -> bool {
    !r.commit.is_empty() && !r.commit_files.is_empty() && r.commit_files != r.content
}

/// The commit a run was on, whether the files were others than that commit holds, and the commit that holds those.
fn run_commit(r: &Ran, holder: Option<&str>) -> String {
    if r.commit.is_empty() {
        return String::new();
    }
    let mut said = t("duties.proof.commit", &[("commit", short(&r.commit))]);
    if is_uncommitted(r) {
        said.push_str(&t("duties.proof.uncommitted", &[]));
        if let Some(holder) = holder {
            said.push_str(&t("duties.proof.held_by", &[("commit", short(holder))]));
        }
    }
    said
}

/// Who ran it, when the guard did not say: the session of the environment, or nobody the engine could tell.
fn run_by_untold(r: &Ran) -> String {
    match r.session.as_str() {
        "" => t("duties.proof.untold_runner", &[]),
        session => t("duties.proof.runner_in", &[("session", session)]),
    }
}

/// Where a run was made and by whom, for the terminal: the receipt as `bf duty run` wrote it, and its folder.
pub fn ran_where(v: &Value, dir: &Path) -> String {
    let receipt = crate::state::receipts::Receipt {
        v: v.clone(),
        seal_ok: false,
        stale: true,
    };
    let Some(r) = ran_of(&receipt, false, &Default::default()) else {
        return String::new();
    };
    let by = match &r.by {
        Some(by) => t("duties.proof.runner", &[("by", &who_words(Some(by)))]),
        None => run_by_untold(&r),
    };
    let values = [
        ("place", run_place(&r)),
        ("commit", run_commit(&r, None)),
        ("folder", dir.display().to_string()),
        ("by", by),
    ];
    let values: Vec<(&str, &str)> = values.iter().map(|(k, x)| (*k, x.as_str())).collect();
    t("duties.ran.where", &values)
}

fn run_words(d: &Duty, r: &Ran, now: &mut Now) -> String {
    let command = match d.command.as_str() {
        named if !named.is_empty() && d.takes(r) => named.to_string(),
        // Of another command the words count, and how they were quoted is a part of them.
        named if !named.is_empty() && !r.argv.is_empty() => crate::state::checks::shown(&r.argv),
        _ => r.command.clone(),
    };
    let mut said = t(
        "duties.proof.receipt",
        &[
            ("id", &r.id),
            ("command", &command),
            ("exit", &r.exit.to_string()),
            ("place", &run_place(r)),
        ],
    );
    said.push_str(&run_commit(r, now.holder(r).as_deref()));
    if r.by.is_none() {
        said.push_str(&run_by_untold(r));
    }
    match r.seal {
        Seal::None => said.push_str(&t("duties.proof.not_sealed", &[])),
        Seal::Unchecked => said.push_str(&t("duties.proof.not_checked", &[])),
        Seal::Good | Seal::Broken => {}
    }
    said
}

fn look_files(book: &Book, d: &Duty, o: &Owner, now: &mut Now) -> Met {
    let mut newest = None;
    for a in book.attached.iter().rev() {
        if a.duty != d.name || a.set != d.set {
            continue;
        }
        if !a.about.is_of(d, a.by.as_ref(), o) {
            // Of the caller's own session: it is another agent of its type, and the way on is to name the job.
            if a.about.job.is_empty() && a.about.session == o.who.session {
                newest = newest.or(Some((a, "duties.fault.same_type")));
            }
            continue;
        }
        match attached_fault(d, a.by.as_ref(), o, now.reader) {
            None => return Met::Shown(file_words(a, now)),
            Some(key) => newest = newest.or(Some((a, key))),
        }
    }
    Met::Missing(newest.map(|(a, key)| {
        t(
            "duties.short",
            &[("proof", &file_words(a, now)), ("why", &t(key, &[]))],
        )
    }))
}

fn file_words(a: &Attached, now: &mut Now) -> String {
    let short = a.sha256.get(..12).unwrap_or(&a.sha256);
    let mut said = t(
        "duties.proof.file",
        &[
            ("file", &a.file),
            ("sha256", short),
            ("by", &who_words(a.by.as_ref())),
        ],
    );
    if !a.about.job.is_empty() {
        said.push_str(&t("duties.proof.for_job", &[("job", &a.about.job)]));
    }
    let since: Vec<Option<bool>> = a
        .places
        .iter()
        .map(|(repo, checkout, files)| now.files(repo, checkout).map(|n| n != *files))
        .collect();
    if since.contains(&Some(true)) {
        said.push_str(&t("duties.proof.before_change", &[]));
    } else if since.is_empty() || since.contains(&None) || now.works_elsewhere(&a.places) {
        said.push_str(&t("duties.proof.change_unknown", &[]));
    }
    match util::sha256_file(&now.p.root.join(&a.file)) {
        Ok(is) if is == a.sha256 => {}
        Ok(_) => said.push_str(&t("duties.proof.copy_changed", &[])),
        Err(_) => said.push_str(&t("duties.proof.copy_gone", &[])),
    }
    if !a.sealed {
        said.push_str(&t("duties.proof.not_sealed", &[]));
    }
    said
}

/// Every proof of a duty for `bf duty list`, whoever gave it: each file, and the newest receipt of each runner. Where runs
/// on the same files ended both ways, each one that failed stands there too, and the newest that passed.
pub fn all_proofs(book: &Book, d: &Duty, now: &mut Now) -> Vec<String> {
    let mut out = Vec::new();
    for a in &book.attached {
        if a.duty == d.name && a.set == d.set {
            out.push(file_words(a, now));
        }
    }
    let mut runners = Vec::new();
    let mut passed: Vec<&Ran> = Vec::new();
    for r in book.ran.iter().rev() {
        if r.duty != d.name || r.set != d.set {
            continue;
        }
        let same = |x: &&Ran| is_of(d, x) && x.is_on_files_of(r);
        let is_newest_pass = r.exit == 0 && !passed.iter().any(same);
        if is_newest_pass && is_of(d, r) {
            passed.push(r);
        }
        let ended_both_ways = is_of(d, r)
            && (r.exit != 0 || is_newest_pass)
            && book
                .ran
                .iter()
                .any(|x| same(&x) && (x.exit == 0) != (r.exit == 0));
        let is_newest = !runners.contains(&r.by);
        if is_newest {
            runners.push(r.by.clone());
        }
        if !is_newest && !ended_both_ways {
            continue;
        }
        let words = run_words(d, r, now);
        out.push(
            match check_fault(d, r, now.reader).or_else(|| run_fault(r, now)) {
                None => words,
                Some(why) => t("duties.short", &[("proof", &words), ("why", &why)]),
            },
        );
    }
    out
}

fn strength(firm: bool) -> String {
    t(
        if firm {
            "duties.firm"
        } else {
            "duties.reminder"
        },
        &[],
    )
}

pub fn scope_words(s: &Scope) -> String {
    match s {
        Scope::Everyone => t("around.hooks.cmd.scope.everyone", &[]),
        Scope::Session { id } => t("around.hooks.cmd.scope.session", &[("id", id)]),
        Scope::Role { role } => t("around.hooks.cmd.scope.role", &[("role", role)]),
    }
}

/// One line of a hand-back for a duty.
pub fn line(d: &Duty, met: &Met, reason: Option<&str>) -> String {
    let what = match met {
        Met::Shown(proof) => proof.clone(),
        Met::Missing(short) => {
            let mut said = t("duties.missing", &[]);
            if let Some(short) = short {
                said.push_str(&t("duties.missing.short", &[("short", short)]));
            }
            if let Some(reason) = reason {
                said.push_str(&t("duties.missing.reason", &[("reason", reason)]));
            }
            said
        }
    };
    t(
        "duties.line",
        &[
            ("name", &d.name),
            ("strength", &strength(d.firm)),
            ("what", &what),
        ],
    )
}

/// A duty in one short sentence, for the lines that set it and take it off.
pub fn what(name: &str, firm: bool, proof: Proof, scope: &Scope) -> String {
    t(
        "duties.what",
        &[
            ("name", name),
            ("strength", &strength(firm)),
            ("proof", proof.word()),
            ("scope", &scope_words(scope)),
        ],
    )
}

/// The line for a duty of a role or a session, when the engine could not tell whether it is the caller's. With
/// `met` it was asked for like any other; without, on a machine that can tell nobody, it is only named.
pub fn unplaced(d: &Duty, met: Option<(&Met, Option<&str>)>) -> String {
    let note = t("duties.unplaced", &[("scope", &scope_words(&d.scope))]);
    match met {
        Some((met, reason)) => [line(d, met, reason), note].join("; "),
        None => t(
            "duties.line",
            &[
                ("name", &d.name),
                ("strength", &strength(d.firm)),
                ("what", &note),
            ],
        ),
    }
}

/// The line that says that nobody can tell who handed the job back.
pub fn untold_line() -> String {
    t("duties.back.untold", &[])
}

/// Whether a line of a file has the form of the lines a hand-back writes.
pub fn is_line(l: &str) -> bool {
    if l.trim_end() == untold_line() {
        return true;
    }
    let Some((name, rest)) = l.strip_prefix("- ").and_then(|l| l.split_once(" (")) else {
        return false;
    };
    crate::jobs::is_name(name)
        && [true, false]
            .iter()
            .any(|firm| rest.starts_with(&format!("{}): ", strength(*firm))))
}

// The quick copy.

/// The quick copies that speak to the caller whose turn ends. A session is often tied to no intent and names one
/// with each command: then it hears of the one intent that has duties. With several the engine cannot tell which is
/// meant, and only a duty that names the session speaks (`true`). Beside each copy stand the words that name its
/// intent, empty for the intent in hand.
fn quick_copies(p: &Project) -> (Vec<(String, Quick)>, bool) {
    let read = |file: &Path| -> Option<Quick> {
        serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()
    };
    if p.layout.has_intent() {
        let own = read(&quick_file(p)).map(|q| (String::new(), q));
        return (own.into_iter().collect(), false);
    }
    let dir = std::fs::read_dir(quick_dir(&p.state_dir()));
    let mut files: Vec<PathBuf> = dir
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect();
    files.sort();
    let named = |f: &PathBuf| {
        let (space, intent) = f.file_stem()?.to_str()?.split_once('.')?;
        Some((naming(space, intent), read(f)?))
    };
    let all: Vec<(String, Quick)> = files.iter().filter_map(named).collect();
    let several = all.len() > 1;
    (all, several)
}

/// Writes the quick copy when it is not as the book says. Without it the end of a turn says nothing, and no more;
/// the next read of the checklist writes it again.
fn keep_quick(cx: &mut Cx, book: &Book, over: bool) {
    let p = cx.project().clone();
    let archived = cx.registry().is_ok_and(|r| {
        let intent = r.intent(p.space(), p.intent());
        intent.is_some_and(|i| i.archived) || r.spaces.get(p.space()).is_some_and(|s| s.archived)
    });
    let _ = match over || archived {
        true => write_quick(&p, &Book::default()),
        false => write_quick(&p, book),
    };
}

/// Reads everything anew and keeps the quick copy, after a command that changed something.
pub fn renew_quick(cx: &mut Cx) {
    if let Ok(book) = book(cx) {
        keep_quick(cx, &book, false);
    }
}

/// Whether an agent itself attached a file for a duty. It did its part, and whether the file meets the duty shows
/// at the hand-back of the work it is about.
fn gave_a_file(q: &Quick, d: &Duty, who: &Who) -> bool {
    d.proof != Proof::Check
        && q.shown.iter().any(|s| {
            let by = who_of(&s.by);
            s.duty == d.name
                && s.set == d.set
                && by.is_some_and(|by| by.session == who.session && by.agent == who.agent)
        })
}

fn quick_open(q: &Quick, o: &Owner) -> Vec<Duty> {
    let meets = |d: &Duty, s: &QuickShown| {
        let by = who_of(&s.by);
        s.duty == d.name
            && s.set == d.set
            && match d.proof {
                Proof::Check => own_run(by.as_ref(), o),
                _ => {
                    s.about.is_of(d, by.as_ref(), o)
                        && attached_fault(d, by.as_ref(), o, false).is_none()
                }
            }
    };
    q.duties
        .iter()
        .filter(|d| applies(d, o) && !q.shown.iter().any(|s| meets(d, s)))
        .cloned()
        .collect()
}

/// The open duties of a worker whose turn ends, in one text, when it has not heard this list yet. It is asked
/// only for a turn that may be turned back.
pub(crate) fn at_turn_end(cx: &mut Cx, who: &Who) -> Option<String> {
    let p = cx.project().clone();
    let (copies, by_name_only) = quick_copies(&p);
    let owner = Owner {
        who: who.clone(),
        ..Owner::default()
    };
    // Each with the words that name its intent.
    let mut open: Vec<(&str, Duty)> = Vec::new();
    for (at, q) in &copies {
        open.extend(quick_open(q, &owner).into_iter().map(|d| (at.as_str(), d)));
    }
    let names_it = |d: &Duty| names(d, &who.session);
    // An agent works for its session. What the session owes and could hand back with is not open for its agents.
    let of_session = Owner {
        who: Who::session(Some(&who.session)),
        ..Owner::default()
    };
    let owed: Vec<u64> = copies
        .iter()
        .flat_map(|(_, q)| quick_open(q, &of_session))
        .map(|d| d.set)
        .collect();
    let met_there = |d: &Duty| applies(d, &of_session) && !owed.contains(&d.set);
    if !who.agent.is_empty() {
        open.retain(|(_, d)| !copies.iter().any(|(_, q)| gave_a_file(q, d, who)));
        open.retain(|(_, d)| !(names_it(d) && met_there(d)));
    }
    if by_name_only {
        open.retain(|(_, d)| names_it(d));
    }
    if open.is_empty() {
        return None;
    }
    let list_of = |open: &[(&str, Duty)]| {
        let list: Vec<(u64, &str)> = open.iter().map(|(_, d)| (d.set, d.name.as_str())).collect();
        json!([p.space(), p.intent(), list])
    };
    let name = match who.agent.as_str() {
        "" => who.session.clone(),
        agent => [&who.session, agent].join("-"),
    };
    let told = p
        .state_dir()
        .join("duties.told")
        .join(hooktable::safe_name(&name)?);
    // `seen` is the list as the quick copy gives it, and `said` what was told of it. A list that was seen before
    // ends here, so who is under whom, which reads the logs, is asked once for each list.
    let seen = list_of(&open);
    let before: Value = std::fs::read_to_string(&told)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if before["seen"] == seen {
        return None;
    }
    if !under_another(cx, who) {
        open.retain(|(_, d)| names_it(d));
    } else if !who.agent.is_empty()
        && open.iter().any(|(_, d)| met_there(d))
        && under_another(cx, &of_session.who)
    {
        // A worker session owes the duties for everyone itself, and a lead does not.
        open.retain(|(_, d)| !met_there(d));
    }
    let said = list_of(&open);
    // What cannot be kept as told is not said: it would be said at every turn.
    std::fs::create_dir_all(told.parent()?).ok()?;
    let mark = json!({"seen": seen, "said": said});
    util::atomic_write(&told, mark.to_string().as_bytes()).ok()?;
    if open.is_empty() || before["said"] == said {
        return None;
    }
    let mut lines = vec![t("duties.turn.head", &[])];
    lines.extend(open.iter().map(|(at, d)| {
        t(
            "duties.turn.line",
            &[
                ("name", &d.name),
                ("strength", &strength(d.firm)),
                ("why", &d.why),
                ("how", &how(d, at)),
            ],
        )
    }));
    lines.push(t("duties.turn.tail", &[]));
    Some(lines.join("\n"))
}

/// The words that name an intent in a command, with a blank before them.
pub fn naming(space: &str, intent: &str) -> String {
    let key = match space {
        crate::store::layout::DEFAULT_SPACE => "duties.at.intent",
        _ => "duties.at.space",
    };
    t(key, &[("space", space), ("intent", intent)])
}

/// The command that runs a check, as it is typed on this machine. One without the key takes no command by its name, so
/// there the words follow, and `COMMAND` stands where the worker chooses them or nothing says which they are.
pub(crate) fn typed(p: &Project, book: &Book, d: &Duty, at: &str, repo: Option<&str>) -> String {
    let check = match book.checks.under(&d.check) {
        Under::One(c) => Some(c),
        _ => None,
    };
    let argv = match (check, d.command.as_str()) {
        (Some(c), _) => Some(c.argv.clone()),
        (None, "") => None,
        (None, command) => Some(argv_of(command)),
    };
    let by_name = !crate::reader::is_reader(p) && argv.is_some();
    let mut said = t("duties.how.command", &[("name", &d.name), ("at", at)]);
    // The repository of a check stands with it, and only where it is run by its name.
    let repo = match check {
        Some(_) if by_name => None,
        Some(c) => Some(c.repo.as_str()),
        None => repo,
    };
    if let Some(repo) = repo.filter(|_| p.repos.len() > 1) {
        said.push_str(&t("duties.how.command.repo", &[("repo", repo)]));
    }
    if !by_name {
        let words = argv.map(|argv| crate::state::checks::shown(&argv));
        let words = words.unwrap_or_else(|| t("duties.how.command.any", &[]));
        said.push_str(&t("duties.how.command.own", &[("command", &words)]));
    }
    said
}

/// The same as `how` for a hand-back: a check is run on the branch of the job, wherever the caller stands.
pub(crate) fn how_at_handback(book: &Book, d: &Duty, at: &str, now: &Now) -> String {
    let there = |job: &JobBranch| {
        let check = book.checks.standing().find(|c| c.name == d.check);
        let ran = book.ran.iter().rev().find(|r| r.duty == d.name);
        let repo = match (check, now.p.repos.as_slice()) {
            (Some(c), _) => &c.repo,
            (None, [only]) => &only.name,
            (None, _) => &ran?.repo,
        };
        job.step(repo, &typed(now.p, book, d, at, Some(repo)))
    };
    let job = now.job.as_ref().filter(|_| d.proof == Proof::Check);
    job.and_then(there).unwrap_or_else(|| {
        if d.proof != Proof::Check || !now.reader {
            return how(d, at);
        }
        let run = typed(now.p, book, d, at, None);
        t("duties.how.run_typed", &[("command", &run)])
    })
}

/// The command that shows a duty. `at` is the words that name the intent, for a caller who has none in hand.
pub fn how(d: &Duty, at: &str) -> String {
    if !d.check.is_empty() {
        let values = [("name", d.name.as_str()), ("check", &d.check), ("at", at)];
        return t("duties.how.run_check", &values);
    }
    let key = match (d.proof, d.command.is_empty()) {
        (Proof::Check, false) => "duties.how.run_named",
        (Proof::Check, true) => "duties.how.run",
        _ => "duties.how.prove",
    };
    t(
        key,
        &[("name", &d.name), ("command", &d.command), ("at", at)],
    )
}

// The checklist and `bf job show`.

fn role_of(s: &Scope) -> String {
    match s {
        Scope::Role { role } => role.clone(),
        _ => String::new(),
    }
}

fn refusals(p: &Project) -> Vec<hooktable::Entry> {
    if crate::reader::is_reader(p) {
        return Vec::new();
    }
    let intent = [p.space(), p.intent()].join("/");
    hooktable::entries(&p.state_dir())
        .into_iter()
        .filter(|e| e.is_refusal() && e.is_understood())
        // A session tied to no intent is stopped by the entries of every intent.
        .filter(|e| e.intent.is_empty() || !p.layout.has_intent() || e.intent == intent)
        .collect()
}

fn off_limits(e: &hooktable::Entry) -> Rule {
    let why = match &e.action {
        hooktable::Action::Refuse { text } => text.clone(),
        _ => String::new(),
    };
    Rule::OffLimits {
        id: e.id.clone(),
        what: limits::what(e),
        why,
        role: role_of(&e.scope),
    }
}

fn duty_rule(d: &Duty) -> Rule {
    Rule::Duty {
        name: d.name.clone(),
        firm: d.firm,
        why: d.why.clone(),
        role: role_of(&d.scope),
    }
}

/// The rules the checklist names for this caller: its own as a worker, and what a lead looks after. A command
/// cannot tell which agent of a session runs it, so the rules for everyone and for a role stand there for a lead
/// too: its agents read the same list. `over` says that the intent is finished: then the end of a turn names no
/// duty of it any more.
pub(crate) fn rules(cx: &mut Cx, who: &Who, over: bool) -> Rules {
    let p = cx.project().clone();
    let refusals = refusals(&p);
    let Ok(book) = book(cx) else {
        return Rules::default();
    };
    keep_quick(cx, &book, over);
    let mine = |s: &Scope| match s {
        Scope::Session { id } => *id == who.session,
        _ => true,
    };
    let mut now = Now::of(&p);
    let mut rules: Vec<(bool, Rule)> = refusals
        .iter()
        .filter(|e| mine(&e.scope))
        .map(|e| (false, off_limits(e)))
        .collect();
    for d in book.duties.iter().filter(|d| mine(&d.scope)) {
        let owner = Owner {
            who: who.clone(),
            job_for: role_of(&d.scope),
            ..Owner::default()
        };
        if matches!(look(&book, d, &owner, &mut now), Met::Missing(_)) {
            rules.push((matches!(d.scope, Scope::Session { .. }), duty_rule(d)));
        }
    }
    let n = refusals.len() + book.duties.len();
    let nothing = n == 0 && book.handbacks.is_empty();
    if nothing || under_another(cx, who) {
        return Rules {
            own: rules.into_iter().map(|(_, r)| r).collect(),
            ..Rules::default()
        };
    }
    // A duty that names a lead is its own. No refusing entry ever stops one.
    let (own, below): (Vec<_>, Vec<_>) = rules.into_iter().partition(|(named, _)| *named);
    let plain = |rules: Vec<(bool, Rule)>| rules.into_iter().map(|(_, r)| r).collect();
    let lists = [
        (!refusals.is_empty(), "duties.lists.limits"),
        (!book.duties.is_empty(), "duties.lists.duties"),
    ];
    Rules {
        own: plain(own),
        below: plain(below),
        set: (n > 0).then(|| RulesSet {
            n,
            commands: lists
                .iter()
                .filter(|(some, _)| *some)
                .map(|(_, key)| t(key, &[]))
                .collect(),
        }),
        handbacks: doubts(&p, &book),
    }
}

/// The runs that failed on the same files as a run that passed and that these lines of a hand-back name, and that the
/// lines do not name: they were made or came here after it. No time decides that, for two clocks may disagree.
fn failed_not_named(book: &Book, lines: &[String]) -> Vec<String> {
    let of_id = |c: char| c.is_ascii_alphanumeric() || c == '-';
    let words = lines.iter().flat_map(|l| l.split(|c| !of_id(c)));
    let named: BTreeSet<&str> = words.collect();
    let mut out = Vec::new();
    for d in &book.duties {
        let runs = || book.ran.iter().filter(|r| is_of(d, r));
        let is_shown = |r: &&Ran| r.exit == 0 && named.contains(r.id.as_str());
        let missed = |r: &&Ran| r.exit != 0 && !named.contains(r.id.as_str());
        for r in runs().filter(missed) {
            if runs().filter(is_shown).any(|x| x.is_on_files_of(r)) {
                let exit = r.exit.to_string();
                let of = [("id", r.id.as_str()), ("name", &d.name), ("exit", &exit)];
                out.push(t("duties.proof.failed_run", &of));
            }
        }
    }
    out
}

/// The lines on duties of a hand-back: those of its sealed line, and those of the file.
fn lines_of(book: &Book, job: &str, file: &[String]) -> Vec<String> {
    let sealed = book
        .handbacks
        .get(job)
        .and_then(|ev| ev["lines"].as_array());
    let sealed = sealed.into_iter().flatten().filter_map(|l| l.as_str());
    sealed
        .map(str::to_string)
        .chain(file.iter().cloned())
        .collect()
}

/// The open jobs whose hand-back gives a reason in place of a firm proof, or lists no duties although some apply, or
/// names a run that passed and not the one that failed on the same files.
fn doubts(p: &Project, book: &Book) -> Vec<HandbackDoubt> {
    let mut out = Vec::new();
    // Jobs belong to an intent.
    if !p.layout.has_intent() {
        return out;
    }
    for job in crate::jobs::list(p).0 {
        if job.handback.is_none() || !crate::jobs::is_open(&job.head) {
            continue;
        }
        let text = std::fs::read_to_string(p.layout.handbacks_dir().join(&job.name));
        let lines = crate::jobs::section(&text.unwrap_or_default(), &heading());
        let sealed = book.handbacks.get(&job.name);
        // The sealed line, and the file as well: a later hand-back from a machine without the key stands only there.
        let mut reasons: Vec<String> = sealed
            .and_then(|ev| ev["reasons"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|r| r.as_str().map(str::to_string))
            .collect();
        for more in reasons_in(&lines) {
            if !reasons.contains(&more) {
                reasons.push(more);
            }
        }
        let name = || job.name.clone();
        if !reasons.is_empty() {
            out.push(HandbackDoubt::Reason {
                job: name(),
                duties: reasons,
            });
        }
        let runs = failed_not_named(book, &lines_of(book, &job.name, &lines));
        if !runs.is_empty() {
            out.push(HandbackDoubt::FailedRun { job: name(), runs });
        }
        let untold = json!(untold_line());
        let sealed_lines = sealed.and_then(|ev| ev["lines"].as_array());
        if sealed_lines.is_some_and(|l| l.contains(&untold)) {
            out.push(HandbackDoubt::Untold { job: name() });
        }
        let has_lines = lines.iter().any(|l| is_line(l));
        if sealed.is_none() && has_lines {
            out.push(HandbackDoubt::Unsealed { job: name() });
        }
        let owner = Owner {
            job_for: for_of(&job.head),
            ..Owner::default()
        };
        let some_apply = book.duties.iter().any(|d| applies(d, &owner));
        if sealed.is_none() && some_apply && !has_lines {
            out.push(HandbackDoubt::NoDuties { job: name() });
        }
    }
    out
}

/// The firm duties that lines of a file give a reason for.
fn reasons_in(lines: &[String]) -> Vec<String> {
    let firm = format!(" ({}): {}", strength(true), t("duties.missing", &[]));
    let mark = t("duties.missing.reason", &[("reason", "")]);
    lines
        .iter()
        .filter(|l| is_line(l) && l.contains(mark.trim_end()))
        .filter_map(|l| l.strip_prefix("- ")?.split_once(&firm))
        .map(|(name, _)| name.to_string())
        .collect()
}

/// The heading of the section of a hand-back that the engine writes.
pub fn heading() -> String {
    t("duties.heading", &[])
}

/// What `bf job show` says of the rules: those that fit the job, and the duties of its hand-back.
#[derive(Clone, Debug, Default)]
pub struct ForJob {
    pub rules: Vec<String>,
    /// The duties of the hand-back from its sealed line, on a machine with the key.
    pub sealed: Vec<String>,
    /// The lines of the file that are not in the sealed line, and those of it that the file lacks.
    pub edited: Vec<String>,
    pub gone: Vec<String>,
    /// The section holds lines and no sealed line stands behind them.
    pub unsealed: bool,
    /// The sentence on runs that failed on the same files and that the hand-back does not name.
    pub failed: Option<String>,
}

pub(crate) fn for_job(cx: &mut Cx, name: &str, head: &crate::jobs::Head) -> ForJob {
    let p = cx.project().clone();
    let Ok(book) = book(cx) else {
        return ForJob::default();
    };
    let job_for = for_of(head);
    let owner = Owner {
        job_for: job_for.clone(),
        ..Owner::default()
    };
    let fits = |s: &Scope| match s {
        Scope::Everyone => true,
        Scope::Session { id } => *id == job_for,
        Scope::Role { role } => *role == job_for,
    };
    let limits = refusals(&p);
    let limits = limits.iter().filter(|e| fits(&e.scope)).map(off_limits);
    let duties = book.duties.iter().filter(|d| applies(d, &owner));
    let mut out = ForJob {
        rules: limits
            .chain(duties.map(duty_rule))
            .map(|r| {
                crate::reader::mark(
                    &p,
                    &crate::around::checklist::sentence(&crate::around::checklist::Line::Rule(r)),
                )
            })
            .collect(),
        ..ForJob::default()
    };
    let file = std::fs::read_to_string(p.layout.handbacks_dir().join(name));
    let Ok(file) = file else {
        return out;
    };
    let section: Vec<String> = crate::jobs::section(&file, &heading())
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .collect();
    let runs = failed_not_named(&book, &lines_of(&book, name, &section));
    out.failed = (!runs.is_empty()).then(|| {
        let job = name.to_string();
        let doubt = HandbackDoubt::FailedRun { job, runs };
        crate::around::checklist::sentence(&crate::around::checklist::Line::Handback(doubt))
    });
    if crate::reader::is_reader(&p) {
        return out;
    }
    let Some(ev) = book.handbacks.get(name) else {
        out.unsealed = !section.is_empty();
        return out;
    };
    let lines = ev["lines"].as_array().into_iter().flatten();
    out.sealed = lines
        .filter_map(|l| l.as_str().map(str::to_string))
        .collect();
    let lacks = |all: &[String], l: &String| !all.contains(l);
    out.edited = section
        .iter()
        .filter(|l| lacks(&out.sealed, l))
        .cloned()
        .collect();
    out.gone = out
        .sealed
        .iter()
        .filter(|l| lacks(&section, l))
        .cloned()
        .collect();
    out
}
