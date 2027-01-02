//! The duties of an intent as data: what the log and the receipts hold of them, and the quick copy that the end of a turn
//! reads.

use super::checks::{self, Lack, ARGV};
use super::flow::put_before;
use super::hooks::Scope;
use super::receipts::Receipt;
use super::who::Who;
use crate::flow::decide::in_ranges;
use crate::log::kinds::lead::FIRST_SEAL;
use crate::log::kinds::{Duties, Name};
use crate::store::Project;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
    /// The registered check that proves it; empty when the worker brings a command of its own.
    #[serde(default)]
    pub check: String,
    /// The command that an older engine kept in the duty itself. It holds until the duty is dropped.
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
    /// Whether a run is of the command that proves this duty. Which one that is stands in the check it names. The command
    /// that an older engine kept is a line for the shell: the engine hands it to one, and a worker who writes it out may
    /// leave the shell away where the words are the same without it.
    pub fn takes(&self, r: &Ran) -> bool {
        match (self.check.as_str(), self.command.as_str()) {
            ("", "") => true,
            // A receipt of an older engine keeps no words, only the line.
            ("", command) if r.argv.is_empty() => argv_of(command).join(" ") == r.command,
            ("", command) => r.argv == argv_of(command) || checks::shown(&r.argv) == command,
            (check, _) => r.check.as_deref() == Ok(check),
        }
    }

    /// The seal its line had first. A sync may give the line another number and another seal, and this stays.
    pub fn seal(&self) -> String {
        match text(&self.line, FIRST_SEAL) {
            first if first.is_empty() => text(&self.line, "h"),
            first => first,
        }
    }

    /// The number of the line that a receipt was made for, as it is now: the one of this duty when the receipt names
    /// its seal. A receipt of an older engine names the number alone, which says nothing once the line has moved.
    pub(crate) fn number_for(&self, seal: &str, set: u64) -> u64 {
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
    pub(crate) fn is_of(&self, d: &Duty, by: Option<&Who>, o: &Owner) -> bool {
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
    /// The same word by word. Empty in a receipt of an older engine.
    pub argv: Vec<String>,
    pub exit: i64,
    pub by: Option<Who>,
    pub repo: String,
    pub checkout: String,
    pub content: String,
    /// The branch it ran on, or the commit when it was on none.
    pub branch: String,
    /// The commit its checkout stood on. Empty in a receipt of an older engine.
    pub commit: String,
    /// The hash of that commit's files: the run was on other ones when it is not `content`.
    pub commit_files: String,
    /// The session that the environment named to a run whose caller nobody told. It may have been an agent of it.
    pub session: String,
    pub seal: Seal,
    /// When it was made, by the clock of the machine that made it. None when the receipt holds no time.
    pub at: Option<u64>,
    /// The name of the registered check it is of, or why it is of none that stands.
    pub check: Result<String, Lack>,
}

impl Ran {
    /// Whether two runs were on the same files of one repository, and so on the same commit when both were on one.
    pub fn is_on_files_of(&self, other: &Ran) -> bool {
        self.repo == other.repo && !self.content.is_empty() && self.content == other.content
    }
}

/// Puts the runs in the order of their times, the newest last. The name of a sealed receipt counts up and says which of
/// two of one second came later. The name of one without a seal is random and says nothing: there the one that failed
/// goes last, so that it is never the one left out.
pub fn by_time(runs: &mut [Ran]) {
    runs.sort_by_key(|r| (r.at, r.seal == Seal::None && r.exit != 0));
}

/// Everything the intent holds on duties.
#[derive(Clone, Debug, Default)]
pub struct Book {
    pub duties: Vec<Duty>,
    pub attached: Vec<Attached>,
    /// How many notes of this machine on what was attached cannot be read.
    pub torn: usize,
    /// The runs in the order of their times, the newest last. The clocks of two machines may disagree.
    pub ran: Vec<Ran>,
    /// The sealed line of the last hand-back of each job.
    pub handbacks: BTreeMap<String, Value>,
    /// The checks that the duties name.
    pub checks: checks::Book,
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

pub(crate) fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or("").to_string()
}

pub fn who_json(who: Option<&Who>) -> Value {
    who.map_or(
        Value::Null,
        |w| json!({"session": w.session, "agent": w.agent, "role": w.role}),
    )
}

pub(crate) fn who_of(v: &Value) -> Option<Who> {
    let who = Who {
        session: text(v, "session"),
        agent: text(v, "agent"),
        role: text(v, "role"),
    };
    (!who.session.is_empty()).then_some(who)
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

pub(crate) fn attached_of(v: &Value, sealed: bool) -> Attached {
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

/// The check that a receipt is of. A machine without the key runs what is written out on the line and seals nothing, so
/// for its receipts the words themselves say it, on every machine that reads them. What one counts for is said by its seal.
fn check_of(r: &Receipt, checks: &checks::Book) -> Result<String, Lack> {
    let of = checks.of_receipt(r).map(|c| c.name.clone());
    if of != Err(Lack::NoCheck) || r.v["sealed"] != json!(false) {
        return of;
    }
    let argv = super::flow::strings_of(&r.v, ARGV);
    let same = |c: &&checks::Check| c.argv == argv && c.repo == text(&r.v, "repo");
    let found = checks.standing().find(same);
    found.map(|c| c.name.clone()).ok_or(Lack::Other)
}

pub(crate) fn ran_of(r: &Receipt, reader: bool, checks: &checks::Book) -> Option<Ran> {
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
        argv: super::flow::strings_of(&r.v, ARGV),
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
        commit: text(&r.v, "duty_commit"),
        commit_files: text(&r.v, "duty_commit_files"),
        session: text(&r.v, "ran_in"),
        seal: if r.seal_ok {
            Seal::Good
        } else if r.v["sealed"] == json!(false) {
            Seal::None
        } else if reader {
            Seal::Unchecked
        } else {
            Seal::Broken
        },
        at: r.v["at"].as_str().and_then(util::secs_of),
        check: check_of(r, checks),
    })
}

/// The duties, the attached files and the hand-backs of the log.
pub fn fold(log: &[Value]) -> Book {
    let mut book = Book {
        checks: checks::fold(log),
        ..Book::default()
    };
    for ev in log {
        let Some(Name::Duties(kind)) = Name::of(ev["kind"].as_str().unwrap_or("")) else {
            continue;
        };
        match kind {
            Duties::Added => {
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
            Duties::Dropped => {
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
            Duties::Proved => book.attached.push(attached_of(ev, true)),
            Duties::HandedBack => {
                book.handbacks.insert(text(ev, "name"), ev.clone());
            }
            // Neither is about a duty.
            Duties::RemoteCheck | Duties::LetGo => {}
        }
    }
    book
}

/// What the end of a turn reads: the duties of one intent and what each was shown with, compared with no file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Quick {
    pub(crate) duties: Vec<Duty>,
    pub(crate) shown: Vec<QuickShown>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct QuickShown {
    pub(crate) duty: String,
    pub(crate) set: u64,
    pub(crate) by: Value,
    #[serde(default)]
    pub(crate) about: About,
}

pub(crate) fn quick_dir(state: &Path) -> PathBuf {
    state.join("duties.open")
}

pub(crate) fn quick_file(p: &Project) -> PathBuf {
    let name = [p.space(), p.intent(), "json"].join(".");
    quick_dir(&p.state_dir()).join(name)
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
        let fits = of_duty(&r.duty, r.set).is_some_and(|d| d.takes(r));
        if fits && r.seal == Seal::Good && r.exit == 0 {
            add(&r.duty, r.set, r.by.as_ref(), About::default());
        }
    }
    Quick {
        duties: book.duties.clone(),
        shown,
    }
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
pub(crate) fn write_quick(p: &Project, book: &Book) -> std::io::Result<()> {
    if crate::store::machine::is_reader(p) || !p.layout.has_intent() {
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

/// Whether the quick copy in the state folder holds a duty at all. Every end of a turn asks this, so it is one
/// look at the state folder and no log.
pub(crate) fn any(state: &Path) -> bool {
    std::fs::read_dir(quick_dir(state)).is_ok_and(|mut d| d.next().is_some())
}

/// Whether a duty is for this one session.
pub(crate) fn names(d: &Duty, session: &str) -> bool {
    !session.is_empty() && matches!(&d.scope, Scope::Session { id } if id == session)
}
