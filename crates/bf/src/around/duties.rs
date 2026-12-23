//! Duties: what a worker shows before it hands work back. The lead sets them and they belong to one intent. The
//! log holds them (`duty.added`, `duty.dropped`) with every record and piece of evidence that was attached
//! (`duty.proved`); a check is proved by a receipt of the engine's own runner. This module reads all of it,
//! says which duties hold for somebody and what each one was shown with, and keeps the quick copy for the end of
//! a turn. It judges no record: it names who attached it.

use crate::around::checklist::{HandbackDoubt, Rule, Rules, RulesSet};
use crate::around::hooktable::{self, Scope};
use crate::around::limits;
use crate::around::who::{under_another, Who};
use crate::events::{DUTY_ADDED, DUTY_DROPPED, DUTY_PROVED, FIRST_SEAL, HANDED_BACK};
use crate::evidence::Receipt;
use crate::flow::decide::in_ranges;
use crate::flowcmd::events::put_before;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The largest file `bf duty prove` takes, in bytes.
pub const MAX_FILE: u64 = 10 * 1024 * 1024;

/// What proves a duty.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Proof {
    /// A receipt of `bf duty run`.
    Check,
    /// The file an agent of a review, an audit or a verification wrote.
    Record,
    /// Any file.
    Evidence,
}

impl Proof {
    pub fn named(word: &str) -> Option<Proof> {
        match word {
            "check" => Some(Proof::Check),
            "record" => Some(Proof::Record),
            "evidence" => Some(Proof::Evidence),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Proof::Check => "check",
            Proof::Record => "record",
            Proof::Evidence => "evidence",
        }
    }
}

/// One duty that is set.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Duty {
    pub name: String,
    pub scope: Scope,
    pub proof: Proof,
    #[serde(default)]
    pub firm: bool,
    pub why: String,
    /// The command the setter named; empty when the worker brings its own.
    #[serde(default)]
    pub command: String,
    /// The number of the line that set it. A duty that was dropped and set again is another one, and what the
    /// first was shown with does not count for it.
    #[serde(default)]
    pub set: u64,
    /// The whole line of the log, for who set it and when.
    #[serde(skip)]
    pub line: Value,
}

impl Duty {
    /// The seal its line had first. A sync may give the line another number and another seal, and this stays.
    pub fn seal(&self) -> String {
        match text(&self.line, FIRST_SEAL) {
            first if first.is_empty() => text(&self.line, "h"),
            first => first,
        }
    }

    /// The number of the line that a receipt was made for, as it is now: the one of this duty when the receipt names
    /// its seal. A receipt of an older engine names the number alone, which says nothing once the line has moved.
    fn number_for(&self, seal: &str, set: u64) -> u64 {
        let moved = self.line.get(FIRST_SEAL).is_some();
        match seal {
            "" if moved => 0,
            "" => set,
            seal if seal == self.seal() => self.set,
            _ => 0,
        }
    }
}

/// A record or a piece of evidence that was attached.
#[derive(Clone, Debug)]
pub struct Attached {
    pub duty: String,
    pub set: u64,
    /// Its copy, as a path below the project.
    pub file: String,
    pub sha256: String,
    /// Who attached it, or nobody the engine could tell.
    pub by: Option<Who>,
    pub about: About,
    /// The code as it stood then: the repository, the checkout and the hash of its files.
    pub places: Vec<(String, String, String)>,
    pub sealed: bool,
}

/// Whose work an attached file is about: the job it names, or without one the session it was attached in.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub session: String,
    pub job: String,
}

impl About {
    fn of(v: &Value) -> About {
        let session = match text(v, "in") {
            s if s.is_empty() => text(&v["by"], "session"),
            s => s,
        };
        About {
            session,
            job: text(v, "job"),
        }
    }

    /// Whether the file is about the owner's work. An agent of the owner's own kind is another worker, and what it
    /// attached is about its own.
    fn is_of(&self, d: &Duty, by: Option<&Who>, o: &Owner) -> bool {
        if !self.job.is_empty() && !o.job.is_empty() {
            return self.job == o.job;
        }
        if !self.job.is_empty() {
            // Outside a hand-back nobody says which job is meant. A file given in the owner's own session, or for a
            // duty that names it, is about its work.
            return self.session == o.who.session || names(d, &o.who.session);
        }
        let another =
            |by: &Who| !o.who.agent.is_empty() && by.agent != o.who.agent && by.role == o.who.role;
        self.session == o.who.session && !by.is_some_and(another)
    }
}

/// How a receipt stands by its seal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seal {
    Good,
    /// A machine without the key wrote it.
    None,
    /// It has one, and this machine holds no key to check it with.
    Unchecked,
    Broken,
}

/// A receipt of `bf duty run`.
#[derive(Clone, Debug)]
pub struct Ran {
    pub duty: String,
    pub set: u64,
    pub id: String,
    pub command: String,
    pub exit: i64,
    pub by: Option<Who>,
    pub repo: String,
    pub checkout: String,
    pub content: String,
    /// The branch it ran on, or the commit when it was on none.
    pub branch: String,
    pub seal: Seal,
}

/// Everything the intent holds on duties.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub duties: Vec<Duty>,
    pub attached: Vec<Attached>,
    pub ran: Vec<Ran>,
    /// The sealed line of the last hand-back of each job.
    pub handbacks: BTreeMap<String, Value>,
}

/// Who owes a duty: a caller, and for a hand-back the job with the role or session that it is for.
#[derive(Clone, Debug, Default)]
pub struct Owner {
    pub who: Who,
    /// Only the session is known, and any agent of it may be the one who asks.
    pub untold: bool,
    /// The session of an agent that asks is itself under another. A lead is not: what it attached is a look at the
    /// work of its agent.
    pub under: bool,
    /// The job that is handed back; empty outside a hand-back.
    pub job: String,
    pub job_for: String,
}

/// What a duty was shown with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Met {
    Shown(String),
    /// It is open, with what falls short when something is there.
    Missing(Option<String>),
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

pub fn who_json(who: Option<&Who>) -> Value {
    who.map_or(
        Value::Null,
        |w| json!({"session": w.session, "agent": w.agent, "role": w.role}),
    )
}

fn who_of(v: &Value) -> Option<Who> {
    let who = Who {
        session: text(v, "session"),
        agent: text(v, "agent"),
        role: text(v, "role"),
    };
    (!who.session.is_empty()).then_some(who)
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

/// The words the runner is given for a command the setter named: the shell reads it, so it may hold an `&&`.
pub fn argv_of(command: &str) -> Vec<String> {
    ["sh", "-c", command].map(str::to_string).to_vec()
}

/// The name of a checkout in a receipt: no path of a machine goes into a file that travels.
pub fn checkout_id(dir: &Path) -> String {
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    util::sha256_hex(dir.to_string_lossy().as_bytes())[..16].to_string()
}

fn attached_of(v: &Value, sealed: bool) -> Attached {
    Attached {
        duty: text(v, "name"),
        set: v["set"].as_u64().unwrap_or(0),
        file: text(v, "file"),
        sha256: text(v, "sha256"),
        by: who_of(&v["by"]),
        about: About::of(v),
        places: v["places"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|p| (text(p, "repo"), text(p, "checkout"), text(p, "files")))
            .collect(),
        sealed,
    }
}

fn ran_of(r: &Receipt, reader: bool) -> Option<Ran> {
    let duty = text(&r.v, "duty");
    if duty.is_empty() || !r.is_run() {
        return None;
    }
    let by = text(&r.v, "ran_by");
    let (session, agent) = by.split_once('/').unwrap_or((&by, ""));
    Some(Ran {
        duty,
        set: r.v["duty_set"].as_u64().unwrap_or(0),
        id: r.id().to_string(),
        command: text(&r.v, "command"),
        exit: r.v["exit"].as_i64().unwrap_or(-1),
        by: (!session.is_empty()).then(|| Who {
            session: session.to_string(),
            agent: agent.to_string(),
            role: String::new(),
        }),
        repo: text(&r.v, "repo"),
        checkout: text(&r.v, "checkout"),
        content: r.content().to_string(),
        branch: text(&r.v, "duty_branch"),
        seal: if r.seal_ok {
            Seal::Good
        } else if r.v["sealed"] == json!(false) {
            Seal::None
        } else if reader {
            Seal::Unchecked
        } else {
            Seal::Broken
        },
    })
}

/// The duties, the attached files and the hand-backs of the log.
pub fn fold(log: &[Value]) -> Book {
    let mut book = Book::default();
    for ev in log {
        match ev["kind"].as_str() {
            Some(DUTY_ADDED) => {
                let Ok(mut d) = serde_json::from_value::<Duty>(ev.clone()) else {
                    continue;
                };
                d.set = ev["seq"].as_u64().unwrap_or(0);
                d.line = ev.clone();
                // Of two that two machines set under one name, the firm one stays.
                let other = book.duties.iter().find(|o| o.name == d.name);
                if other.is_some_and(|o| in_ranges(&put_before(ev), o.set) && o.firm && !d.firm) {
                    continue;
                }
                book.duties.retain(|o| o.name != d.name);
                book.duties.push(d);
            }
            Some(DUTY_DROPPED) => {
                let name = text(ev, "name");
                // One that another machine set, which this line did not know, stays.
                let hides = put_before(ev);
                let is = |d: &Duty| d.name == name;
                if book
                    .duties
                    .iter()
                    .any(|d| is(d) && in_ranges(&hides, d.set))
                {
                    continue;
                }
                book.duties.retain(|d| !is(d));
            }
            Some(DUTY_PROVED) => book.attached.push(attached_of(ev, true)),
            Some(HANDED_BACK) => {
                book.handbacks.insert(text(ev, "name"), ev.clone());
            }
            _ => {}
        }
    }
    book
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
        book.attached.extend(noted(&p));
    }
    if book.duties.iter().any(|d| d.proof == Proof::Check) {
        let receipts = cx.receipts()?;
        for r in receipts.iter() {
            let Some(mut ran) = ran_of(r, reader) else {
                continue;
            };
            if let Some(d) = book.duties.iter().find(|d| d.name == ran.duty) {
                ran.set = d.number_for(&text(&r.v, "duty_line"), ran.set);
            }
            book.ran.push(ran);
        }
    }
    Ok(book)
}

/// Where a machine without the key keeps what it attached: the project's local folder, which does not travel.
fn notes_file(p: &Project) -> PathBuf {
    p.layout.intent_bf().join("duties.proved.jsonl")
}

fn noted(p: &Project) -> Vec<Attached> {
    std::fs::read_to_string(notes_file(p))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .map(|v| attached_of(&v, false))
        .collect()
}

pub fn note(p: &Project, line: &Value) -> R<()> {
    let file = notes_file(p);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    writeln!(f, "{line}")?;
    Ok(())
}

/// The hashes of the checkouts as they are now, each taken once.
pub struct Now<'a> {
    p: &'a Project,
    reader: bool,
    dirs: BTreeMap<String, BTreeMap<String, PathBuf>>,
    seen: BTreeMap<(String, String), Option<String>>,
    /// For a hand-back: the repositories and the checkouts of them that the caller works in.
    here: Vec<(String, String)>,
}

impl Now<'_> {
    pub fn of(p: &Project) -> Now<'_> {
        Now {
            p,
            reader: crate::reader::is_reader(p),
            dirs: BTreeMap::new(),
            seen: BTreeMap::new(),
            here: Vec::new(),
        }
    }

    /// The same for a hand-back, which looks at the caller's own checkouts too.
    pub fn at_handback(p: &Project) -> Now<'_> {
        let places = crate::verify::content::places_of(p, &[]).unwrap_or_default();
        let here = places
            .into_iter()
            .map(|place| (place.repo, checkout_id(&place.dir)))
            .collect();
        Now { here, ..Now::of(p) }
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
        let p = self.p;
        let dirs = self
            .dirs
            .entry(repo.to_string())
            .or_insert_with(|| checkouts(p, repo));
        let now = dirs
            .get(checkout)
            .and_then(|dir| crate::verify::content::disk_hash(dir, p.workspace).ok());
        self.seen.insert(key, now.clone());
        now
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
    let wanted = (!d.command.is_empty()).then(|| argv_of(&d.command).join(" "));
    let mut newest = None;
    let mut failed: Option<&Ran> = None;
    for r in book.ran.iter().rev() {
        let of_duty = r.duty == d.name && r.set == d.set && own_run(r.by.as_ref(), o);
        if !of_duty || wanted.as_ref().is_some_and(|w| *w != r.command) {
            continue;
        }
        match run_fault(r, now) {
            None => {
                let mut said = run_words(d, r);
                if let Some(f) = failed {
                    let parts = [
                        ("id", f.id.as_str()),
                        ("exit", &f.exit.to_string()),
                        ("place", &run_place(f)),
                    ];
                    said.push_str(&t("duties.proof.newer_failed", &parts));
                }
                return Met::Shown(said);
            }
            Some(why) => {
                if r.exit != 0 && r.seal != Seal::Broken {
                    failed = failed.or(Some(r));
                }
                newest = newest.or(Some((r, why)));
            }
        }
    }
    Met::Missing(newest.map(|(r, why)| {
        t(
            "duties.short",
            &[("proof", &run_words(d, r)), ("why", &why)],
        )
    }))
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
        _ => "duties.place.branch",
    };
    t(key, &[("repo", &r.repo), ("branch", &r.branch)])
}

fn run_words(d: &Duty, r: &Ran) -> String {
    let command = match d.command.as_str() {
        "" => &r.command,
        named => named,
    };
    let mut said = t(
        "duties.proof.receipt",
        &[
            ("id", &r.id),
            ("command", command),
            ("exit", &r.exit.to_string()),
            ("place", &run_place(r)),
        ],
    );
    if r.by.is_none() {
        said.push_str(&t("duties.proof.untold_runner", &[]));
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

/// Every proof of a duty for `bf duty list`, whoever gave it: each file, and the newest receipt of each runner.
pub fn all_proofs(book: &Book, d: &Duty, now: &mut Now) -> Vec<String> {
    let mut out = Vec::new();
    for a in &book.attached {
        if a.duty == d.name && a.set == d.set {
            out.push(file_words(a, now));
        }
    }
    let mut runners = Vec::new();
    for r in book.ran.iter().rev() {
        if r.duty != d.name || r.set != d.set || runners.contains(&r.by) {
            continue;
        }
        runners.push(r.by.clone());
        let words = run_words(d, r);
        out.push(match run_fault(r, now) {
            None => words,
            Some(why) => t("duties.short", &[("proof", &words), ("why", &why)]),
        });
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

/// What the end of a turn reads: the duties of one intent and what each was shown with, compared with no file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Quick {
    duties: Vec<Duty>,
    shown: Vec<QuickShown>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct QuickShown {
    duty: String,
    set: u64,
    by: Value,
    #[serde(default)]
    about: About,
}

fn quick_dir(state: &Path) -> PathBuf {
    state.join("duties.open")
}

fn quick_file(p: &Project) -> PathBuf {
    let name = [p.space(), p.intent(), "json"].join(".");
    quick_dir(&p.state_dir()).join(name)
}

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

fn quick_of(book: &Book) -> Quick {
    let of_duty = |name: &str, set: u64| {
        book.duties
            .iter()
            .find(|d| d.name == name && d.set == set)
            .cloned()
    };
    let mut shown: Vec<QuickShown> = Vec::new();
    let mut add = |duty: &str, set: u64, by: Option<&Who>, about: About| {
        let one = QuickShown {
            duty: duty.to_string(),
            set,
            by: who_json(by),
            about,
        };
        if !shown.contains(&one) {
            shown.push(one);
        }
    };
    for a in &book.attached {
        if of_duty(&a.duty, a.set).is_some() {
            add(&a.duty, a.set, a.by.as_ref(), a.about.clone());
        }
    }
    for r in &book.ran {
        let fits = of_duty(&r.duty, r.set)
            .is_some_and(|d| d.command.is_empty() || argv_of(&d.command).join(" ") == r.command);
        if fits && r.seal == Seal::Good && r.exit == 0 {
            add(&r.duty, r.set, r.by.as_ref(), About::default());
        }
    }
    Quick {
        duties: book.duties.clone(),
        shown,
    }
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

/// Takes the quick copy of an intent out, when it is archived: its duties hold nobody any more.
pub fn drop_quick(p: &Project, space: &str, intent: &str) {
    if let Ok(q) = p.clone().with_intent(space, intent) {
        let _ = write_quick(&q, &Book::default());
    }
}

/// The quick copy made whole from the lines of the intent's log, for a state folder that was lost. The receipts are
/// not among the lines: until the next read of the checklist a check counts as open.
pub fn copy_from(p: &Project, intent_events: &[Value]) -> std::io::Result<()> {
    write_quick(p, &fold(intent_events))
}

/// With no duty there is no file.
fn write_quick(p: &Project, book: &Book) -> std::io::Result<()> {
    if crate::reader::is_reader(p) || !p.layout.has_intent() {
        return Ok(());
    }
    let file = quick_file(p);
    let before = std::fs::read_to_string(&file).ok();
    if book.duties.is_empty() {
        if before.is_some() {
            std::fs::remove_file(&file)?;
        }
        return Ok(());
    }
    let text = serde_json::to_string(&quick_of(book))?;
    if before.as_deref() != Some(text.as_str()) {
        std::fs::create_dir_all(quick_dir(&p.state_dir()))?;
        util::atomic_write(&file, text.as_bytes())?;
    }
    Ok(())
}

/// Reads everything anew and keeps the quick copy, after a command that changed something.
pub fn renew_quick(cx: &mut Cx) {
    if let Ok(book) = book(cx) {
        keep_quick(cx, &book, false);
    }
}

/// Whether the quick copy in the state folder holds a duty at all. Every end of a turn asks this, so it is one
/// look at the state folder and no log.
pub(crate) fn any(state: &Path) -> bool {
    std::fs::read_dir(quick_dir(state)).is_ok_and(|mut d| d.next().is_some())
}

/// Whether a duty is for this one session.
fn names(d: &Duty, session: &str) -> bool {
    !session.is_empty() && matches!(&d.scope, Scope::Session { id } if id == session)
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

/// The command that shows a duty. `at` is the words that name the intent, for a caller who has none in hand.
pub fn how(d: &Duty, at: &str) -> String {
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

/// The open jobs whose hand-back gives a reason in place of a firm proof, or lists no duties although some apply.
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
    let (false, Ok(file)) = (crate::reader::is_reader(&p), file) else {
        return out;
    };
    let section: Vec<String> = crate::jobs::section(&file, &heading())
        .into_iter()
        .filter(|l| !l.trim().is_empty())
        .collect();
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
