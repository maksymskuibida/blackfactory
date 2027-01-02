//! The security passes of an intent: who looked, on which content, with what result, and whether a clean one stands on the
//! content now. It is a reminder, and no act asks for a pass. One act asks for a finding: the human's yes to a final
//! gate does, for one that is open and came after the page was opened ([`came_after`]).
//!
//! A pass is a line of the kind `check.remote` under the name [`NAME`] that holds a `content`. A machine without the key
//! leaves it in the file of its session (`own_lines`). For each repository the newest pass that covers it decides, by the
//! order of its log and between logs by the time it was recorded. Each open pass is one finding. It stays open until a newer clean pass, and one without a seal closes
//! no sealed finding, or until a decision marks it as fixed or sets it aside for later. What was set aside is told until it is marked as fixed.

use super::content::{files_between, tree_files_hash, Place};
use super::{own_lines, product};
use crate::flow::decide::{in_ranges, Content, RepoContent};
use crate::gitx;
use crate::log::kinds::flow::{
    DECISION_ADDED, FINDINGS, SECURITY_ASIDE, SECURITY_FIXED, VERIFY_RECORDED, VERIFY_STARTED,
};
use crate::log::kinds::lead::REMOTE_CHECK;
use crate::state::flow::{content_from_json, content_json, put_before};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The name of the line of a security pass.
pub const NAME: &str = "security";

const PASSED: &str = "passed";
const FAILED: &str = "failed";

/// Who did a pass or recorded it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Main,
    Agent,
    Session,
    Human,
    /// A session on a machine without the key, whose caller nobody named.
    Reader,
    Unknown,
}

impl Who {
    const ALL: [Who; 6] = [
        Who::Main,
        Who::Agent,
        Who::Session,
        Who::Human,
        Who::Reader,
        Who::Unknown,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Who::Main => "main",
            Who::Agent => "agent",
            Who::Session => "session",
            Who::Human => "human",
            Who::Reader => "reader",
            Who::Unknown => "unknown",
        }
    }

    fn of(word: &str) -> Who {
        let found = Who::ALL.into_iter().find(|w| w.word() == word);
        found.unwrap_or(Who::Unknown)
    }

    /// Who can be named as the one who did a pass that another caller records.
    pub fn named(word: &str) -> Option<Who> {
        Some(Who::of(word)).filter(|w| matches!(w, Who::Agent | Who::Session | Who::Human))
    }

    pub fn words(self) -> String {
        t(&["security.who", self.word()].join("."), &[])
    }
}

/// A repository as a pass saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Part {
    of: RepoContent,
    /// The files were not those of the commit.
    is_loose: bool,
}

/// One recorded pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    /// Made from its own line, so that a sync changes nothing in it.
    pub id: String,
    is_open: bool,
    /// Who did it, and who recorded it.
    did: Who,
    by: Who,
    pub saw: String,
    /// When it was recorded, in milliseconds.
    ms: u64,
    is_sealed: bool,
    parts: Vec<Part>,
    /// The number of its line, and the lines of another machine that a sync put before it and that it did not know.
    seq: u64,
    unknown: Vec<(u64, u64)>,
}

impl Pass {
    /// Whether it found something, so that its id is the id of that finding.
    pub fn is_finding(&self) -> bool {
        self.is_open
    }

    /// The second in which it was recorded.
    pub fn second(&self) -> u64 {
        self.ms / 1000
    }

    /// The number of its line in the log of the intent. None when it lies in the file of a machine without the key.
    pub fn line_in_log(&self) -> Option<u64> {
        self.is_sealed.then_some(self.seq)
    }

    /// Whether it stood in the records when this final gate was opened, so that its page could show it. A line of an engine
    /// that kept no findings tells by its place, or by the clock for a pass of a machine without the key.
    fn stood_at(&self, opening: &Value) -> bool {
        if opening[FINDINGS].is_array() {
            return crate::state::flow::strings_of(opening, FINDINGS).contains(&self.id);
        }
        match self.is_sealed {
            true => {
                let at = opening["seq"].as_u64().unwrap_or(0);
                self.seq < at && !in_ranges(&put_before(opening), self.seq)
            }
            false => util::rfc3339(self.second()).as_str() <= opening["at"].as_str().unwrap_or(""),
        }
    }
}

/// A pass as its caller gives it.
pub struct New<'a> {
    pub is_open: bool,
    pub did: Who,
    pub by: Who,
    /// The recorder as the guard named it: the session, with the agent after a slash.
    pub by_id: &'a str,
    pub saw: &'a str,
    pub content: &'a Content,
    /// The repositories whose files were not those of their commit.
    pub loose: &'a [String],
}

/// The line of a pass. An engine from before it reads the line as a recorded check.
pub fn line(new: &New) -> Value {
    let repo = match new.content.repos.as_slice() {
        [only] => only.repo.as_str(),
        _ => "",
    };
    json!({
        "name": NAME,
        "result": if new.is_open { FAILED } else { PASSED },
        "repo": repo,
        "content": content_json(new.content),
        "loose": new.loose,
        "did": new.did.word(),
        "by_role": new.by.word(),
        "by": new.by_id,
        "saw": new.saw,
        "ms": util::now_ms(),
    })
}

/// Whether a line of the kind `check.remote` is a security pass. A check of that name that ran elsewhere names no content.
pub fn is_pass(line: &Value) -> bool {
    line["name"] == NAME && line["content"].is_object()
}

/// The id of the pass that a line holds.
pub fn id_of(line: &Value) -> String {
    let of = json!([line["ms"], line["by"], line["saw"], line["content"]]).to_string();
    ["S", &util::sha256_hex(of.as_bytes())[..6]].join("-")
}

fn pass_of(v: &Value, is_sealed: bool) -> Pass {
    let text = |key: &str| v[key].as_str().unwrap_or("").to_string();
    let loose = crate::state::flow::strings_of(v, "loose");
    let repos = content_from_json(&v["content"]).repos;
    let parts = repos.into_iter().map(|of| Part {
        is_loose: loose.contains(&of.repo),
        of,
    });
    Pass {
        id: id_of(v),
        is_open: v["result"] != PASSED,
        did: Who::of(&text("did")),
        by: Who::of(&text("by_role")),
        saw: text("saw"),
        ms: v["ms"].as_u64().unwrap_or(0),
        is_sealed,
        parts: parts.collect(),
        seq: v["seq"].as_u64().unwrap_or(0),
        unknown: put_before(v),
    }
}

/// Every pass of the intent, the newest last: those of its log and those of machines without the key. Within one log or one
/// file the order of the lines decides, whatever the clock said. Only between them do the times.
pub fn passes(p: &Project, log: &[Value]) -> Vec<Pass> {
    let sealed = log.iter().filter(|e| e["kind"] == REMOTE_CHECK);
    let sealed = sealed.filter(|e| is_pass(e)).map(|e| pass_of(e, true));
    let mut logs: BTreeMap<(String, String), Vec<Pass>> = BTreeMap::new();
    let own = own_lines::read(p).lines;
    for l in own.iter().filter(|l| l.act == REMOTE_CHECK) {
        if is_pass(&l.data) {
            let of = logs.entry((l.who.clone(), l.machine.clone())).or_default();
            of.push(pass_of(&l.data, false));
        }
    }
    let mut out: Vec<(u64, Pass)> = Vec::new();
    for of in std::iter::once(sealed.collect()).chain(logs.into_values()) {
        let mut last = 0;
        for pass in of {
            last = pass.ms.max(last);
            out.push((last, pass));
        }
    }
    out.sort_by_key(|(at, _)| *at);
    out.into_iter().map(|(_, pass)| pass).collect()
}

/// A decision that left a finding for later.
struct Aside {
    finding: String,
    by: Who,
    is_on_word: bool,
}

/// What the main session decided about findings.
struct Decided {
    /// Set aside, each once, and not marked as fixed.
    asides: Vec<Aside>,
    fixed: BTreeSet<String>,
}

impl Decided {
    fn of(log: &[Value]) -> Decided {
        let mut out = Decided {
            asides: Vec::new(),
            fixed: BTreeSet::new(),
        };
        for v in log.iter().filter(|e| e["kind"] == DECISION_ADDED) {
            if let Some(finding) = v[SECURITY_FIXED]["finding"].as_str() {
                out.fixed.insert(finding.to_string());
            }
            let v = &v[SECURITY_ASIDE];
            let finding = v["finding"].as_str().unwrap_or("");
            if finding.is_empty() || out.asides.iter().any(|a| a.finding == finding) {
                continue;
            }
            out.asides.push(Aside {
                finding: finding.to_string(),
                by: Who::of(v["by_role"].as_str().unwrap_or("")),
                is_on_word: v["word"].is_object(),
            });
        }
        // Another machine may have set one aside that this one marked as fixed. It is fixed whatever line came last.
        out.asides.retain(|a| !out.fixed.contains(&a.finding));
        out
    }

    /// Whether the finding of a pass is no longer open by a decision.
    fn holds(&self, pass: &Pass) -> bool {
        self.fixed.contains(&pass.id) || self.asides.iter().any(|a| a.finding == pass.id)
    }
}

/// The findings that were set aside and not marked as fixed: the id of each, and what was found.
pub fn set_aside(p: &Project, log: &[Value]) -> Vec<(String, String)> {
    let passes = passes(p, log);
    let one = |a: Aside| {
        let pass = passes.iter().find(|pass| pass.id == a.finding);
        let saw = pass.map(|pass| pass.saw.clone());
        (a.finding, saw.unwrap_or_default())
    };
    Decided::of(log).asides.into_iter().map(one).collect()
}

/// The findings that are still open in some repository and not set aside, the oldest first.
pub fn findings(p: &Project, log: &[Value]) -> Vec<Pass> {
    let (passes, decided) = (passes(p, log), Decided::of(log));
    let parts = passes.iter().flat_map(|pass| &pass.parts);
    let repos: BTreeSet<&str> = parts.map(|x| x.of.repo.as_str()).collect();
    let open: Vec<&Pass> = repos
        .iter()
        .flat_map(|repo| read(&passes, &decided, repo).0)
        .collect();
    let is_open = |pass: &&Pass| open.iter().any(|o| o.id == pass.id);
    passes.iter().filter(is_open).cloned().collect()
}

/// The findings that are open and came after the opening of a final gate, so nobody could see them on its page.
pub fn came_after(p: &Project, log: &[Value], opening: &Value) -> Vec<Pass> {
    let open = findings(p, log).into_iter();
    open.filter(|pass| !pass.stood_at(opening)).collect()
}

/// How the passes stand to one repository as it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Stand<'a> {
    Never,
    /// One that left nothing open saw these files.
    Clean(&'a Pass),
    /// The newest one that left nothing open saw other files.
    Older(&'a Pass),
    /// The findings that are open, never none.
    Open(Vec<&'a Pass>),
    /// No pass saw it, and its files are those from the start of the intent, so it needs none.
    AsBegun,
}

/// The findings of a repository that are open, and the passes since then that left nothing open: the clean ones, and
/// those whose finding was set aside or marked as fixed.
fn read<'a>(
    passes: &'a [Pass],
    decided: &Decided,
    repo: &str,
) -> (Vec<&'a Pass>, Vec<(&'a Pass, &'a Part)>) {
    let (mut open, mut settled) = (Vec::<&Pass>::new(), Vec::new());
    for pass in passes {
        let Some(part) = pass.parts.iter().find(|x| x.of.repo == repo) else {
            continue;
        };
        if pass.is_open && !decided.holds(pass) {
            settled.clear();
            open.push(pass);
            continue;
        }
        if !pass.is_open {
            let is_unknown = |f: &Pass| f.is_sealed && in_ranges(&pass.unknown, f.seq);
            open.retain(|f| (f.is_sealed && !pass.is_sealed) || is_unknown(f));
        }
        settled.push((pass, part));
    }
    (open, settled)
}

fn stand_of<'a>(passes: &'a [Pass], decided: &Decided, now: &RepoContent) -> Stand<'a> {
    let (open, settled) = read(passes, decided, &now.repo);
    if !open.is_empty() {
        return Stand::Open(open);
    }
    let same = |(_, part): &&(&Pass, &Part)| part.of.files_hash == now.files_hash;
    match (settled.iter().rev().find(same), settled.last()) {
        (Some((pass, _)), _) => Stand::Clean(pass),
        (None, Some((pass, _))) => Stand::Older(pass),
        (None, None) => Stand::Never,
    }
}

/// What is said of the security passes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Is {
    /// A clean pass stands on this content, or nothing of the product changed since the intent began.
    Quiet,
    /// No clean pass stands on this content.
    Lacking,
    Open,
}

/// The security passes held against a content, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    fact: String,
    /// The findings that were set aside.
    asides: Option<String>,
    is: Is,
    /// The repositories whose work seems to lie in another checkout than the one that was read, in words.
    elsewhere: Option<String>,
    /// The findings that are open and not set aside.
    open: Vec<String>,
}

impl Said {
    /// The fact, and on a line of its own what was set aside, for the page that the human reads. It names no command.
    pub fn lines(&self) -> String {
        let all = [Some(self.fact.clone()), self.asides.clone()];
        all.into_iter().flatten().collect::<Vec<_>>().join("\n")
    }

    /// Whether something that a pass found is still open.
    pub fn is_open(&self) -> bool {
        self.is == Is::Open
    }

    /// The fact with the one command that a session records a pass with, or nothing when there is nothing to remind of.
    /// `dirs`: the folders that the caller named for the repositories.
    pub fn reminder(&self, dirs: &[String]) -> Option<String> {
        let key = match self.is {
            Is::Quiet => return None,
            Is::Lacking => "security.next.lacking",
            Is::Open => "security.next.open",
        };
        let dirs = dirs.iter().map(|d| {
            let dir = util::shell_word(d);
            t("security.dir", &[("dir", &dir)])
        });
        let dirs: String = dirs.collect();
        let next = t(
            key,
            &[
                ("dirs", &dirs),
                ("id", &self.open.join(&t("security.or", &[]))),
            ],
        );
        let elsewhere = self.elsewhere.as_ref();
        let elsewhere = elsewhere.map(|of| t("security.next.elsewhere", &[("of", of)]));
        let elsewhere = elsewhere.unwrap_or_default();
        let all = [self.fact.as_str(), &next, &elsewhere];
        Some(all.join(" ").trim_end().to_string())
    }
}

/// Whether the intent is near its final gate: a verification was started once. What ends the reminder is for the caller.
pub fn is_near(log: &[Value]) -> bool {
    log.iter().any(|e| e["kind"] == VERIFY_STARTED)
}

/// The repositories among these whose files are those that its main branch had when the intent began. None where that cannot
/// be told.
fn as_begun(cx: &mut Cx, repos: &[&RepoContent]) -> Vec<String> {
    let p = cx.project().clone();
    let lines = match repos.is_empty() {
        true => Vec::new(),
        false => cx.workspace_lines().unwrap_or_default(),
    };
    let is_its = |e: &&Value| {
        e["kind"] == "intent.created" && e["space"] == p.space() && e["intent"] == p.intent()
    };
    let Some(begun) = lines.iter().rev().find(is_its) else {
        return Vec::new();
    };
    let is_same = |r: &&&RepoContent| {
        let commit = begun["main"][&r.repo].as_str().map(str::trim);
        let is_same = commit.and_then(|commit| {
            let dir = &p.repo(&r.repo).ok()?.path;
            let files = tree_files_hash(dir, commit, p.workspace).ok()?;
            Some(product::is_same_files(
                dir,
                p.workspace,
                &files,
                &r.files_hash,
            ))
        });
        is_same.unwrap_or(false)
    };
    let same = repos.iter().filter(is_same);
    same.map(|r| r.repo.clone()).collect()
}

/// Whether a verification or a pass of this intent was about other files of a repository than those of now. Then the work may
/// lie in another checkout, and that the files here are those of the start says nothing of it.
fn is_known_elsewhere(
    passes: &[Pass],
    log: &[Value],
    now: &RepoContent,
    place: Option<&Place>,
) -> bool {
    let is_same = |r: &RepoContent| {
        r.files_hash == now.files_hash
            || place.is_some_and(|place| product::is_same(place, r, &now.files_hash))
    };
    let is_other = |r: &RepoContent| r.repo == now.repo && !is_same(r);
    let of_verify = |e: &&Value| e["kind"] == VERIFY_STARTED || e["kind"] == VERIFY_RECORDED;
    let verified = log.iter().filter(of_verify);
    let mut verified = verified.flat_map(|e| content_from_json(&e["content"]).repos);
    let mut seen = passes.iter().flat_map(|pass| &pass.parts);
    verified.any(|r| is_other(&r)) || seen.any(|part| is_other(&part.of))
}

/// A number of things, with the word for one and for many.
fn count(key: &str, n: usize, of: &str) -> String {
    let form = if n == 1 { "one" } else { "many" };
    t(&[key, form].join("."), &[("n", &n.to_string()), ("of", of)])
}

/// How many commits lead from one to the other, those that touch only the engine's own files left out.
fn commits_between(place: &Place, old: &str, new: &str) -> Option<usize> {
    let range = [old, new].join("..");
    let mut args = vec!["rev-list", "--count", &range, "--", "."];
    if !place.whole {
        args.extend([":(exclude)factory", ":(exclude).bf"]);
    }
    let said = gitx::run(&place.dir, &args, &[]).ok().filter(|o| o.ok)?;
    said.stdout.trim().parse().ok()
}

/// What sets a repository apart from the content that a pass saw.
struct Change {
    said: String,
    /// The commit of now goes on from the one of the pass, so what the pass saw is older.
    is_later: bool,
}

/// How much changed in a repository since a pass saw it, or how far the two are apart where the one does not go on from the
/// other, as when the pass was made in another checkout. `of`: its name in the sentence, empty when there is one alone.
fn changed(place: Option<&Place>, was: &Part, now: &RepoContent, of: &str) -> Change {
    let apart = |key: &str| Change {
        said: t(key, &[("of", of)]),
        is_later: false,
    };
    // Counted from its commit, the amount would hold what the pass did see.
    if was.is_loose {
        return apart("security.changed.loose");
    }
    let read = place.and_then(|p| {
        let files = files_between(p, &was.of.commit, &now.commit)?;
        let of_commit = tree_files_hash(&p.dir, &now.commit, p.whole).ok()?;
        let is_same = product::is_same_files(&p.dir, p.whole, &of_commit, &now.files_hash);
        Some((p, files.len(), !is_same))
    });
    let Some((place, files, has_more)) = read else {
        return apart("security.changed.unknown");
    };
    let args = ["merge-base", "--is-ancestor", &was.of.commit, &now.commit];
    let is_later = gitx::run(&place.dir, &args, &[]).is_ok_and(|o| o.ok);
    let said = match (files, is_later, has_more) {
        (0, _, true) => t("security.changed.uncommitted", &[("of", of)]),
        (0, _, false) => return apart("security.changed.unknown"),
        (n, false, _) => count("security.changed.differ", n, of),
        (n, true, _) => {
            let files = count("security.files", n, "");
            let commits = commits_between(place, &was.of.commit, &now.commit).unwrap_or(0);
            let commits = count("security.commits", commits, "");
            let of = [("files", files.as_str()), ("commits", &commits), ("of", of)];
            t("security.changed.since", &of)
        }
    };
    let said = match has_more && files > 0 {
        true => t("security.changed.more", &[("said", &said)]),
        false => said,
    };
    Change { said, is_later }
}

/// Who did a pass, in words, with who says so where that is another one.
fn who_words(pass: &Pass) -> String {
    let who = match pass.did == pass.by {
        true => pass.did.words(),
        false => t(
            "security.who.told",
            &[("who", &pass.did.words()), ("by", &pass.by.words())],
        ),
    };
    match pass.is_sealed {
        true => who,
        false => t("security.who.unsealed", &[("who", &who)]),
    }
}

/// Words that somebody wrote, as the end of a sentence.
fn with_stop(text: &str) -> String {
    let text = text.trim();
    match text.ends_with(['.', '!', '?']) {
        true => text.to_string(),
        false => [text, "."].concat(),
    }
}

/// The sentence of one pass. `of`: the repositories it is about, `changed`: what became of them since.
fn sentence(key: &str, pass: &Pass, of: &str, changed: &str) -> String {
    let at = util::rfc3339(pass.ms / 1000);
    let values = [
        ("who", who_words(pass)),
        ("at", at),
        ("saw", with_stop(&pass.saw)),
        ("id", pass.id.clone()),
        ("of", of.to_string()),
        ("changed", changed.to_string()),
    ];
    t(key, &values.each_ref().map(|(k, v)| (*k, v.as_str())))
}

/// The findings that were set aside, as one sentence, or nothing.
fn asides_said(asides: &[Aside], passes: &[Pass]) -> Option<String> {
    let one = |a: &Aside| {
        let found = passes.iter().find(|pass| pass.id == a.finding);
        let saw = found.map_or("", |pass| pass.saw.trim().trim_end_matches('.'));
        let key = match a.is_on_word {
            true => "security.aside.on_word",
            false => "security.aside.by",
        };
        let of = [
            ("id", a.finding.as_str()),
            ("who", &a.by.words()),
            ("saw", saw),
        ];
        t(key, &of).trim().to_string()
    };
    let all: Vec<String> = asides.iter().map(one).collect();
    let (n, all) = (all.len().to_string(), all.join("; "));
    let key = match asides.len() {
        0 => return None,
        1 => "security.aside.one",
        _ => "security.aside.many",
    };
    Some(t(key, &[("n", &n), ("all", &all)]))
}

/// What the passes say of the content now, and which findings were set aside. `places`: where the repositories were read.
pub fn said(cx: &mut Cx, log: &[Value], now: &Content, places: &[Place]) -> Said {
    let decided = Decided::of(log);
    let mut said = passes_said(cx, log, now, places, &decided);
    said.asides = asides_said(&decided.asides, &passes(cx.project(), log));
    said
}

/// The passes that some repositories rest on, each once with those repositories, in the order of the repositories.
type Rests<'a> = Vec<(&'a Pass, Vec<&'a RepoContent>)>;

fn rest_on<'a>(all: &mut Rests<'a>, pass: &'a Pass, repo: &'a RepoContent) {
    match all.iter_mut().find(|(p, _)| *p == pass) {
        Some((_, repos)) => repos.push(repo),
        None => all.push((pass, vec![repo])),
    }
}

/// Something said that has nothing beside its fact.
fn plain(is: Is, fact: Vec<String>) -> Said {
    Said {
        fact: fact.join(" "),
        asides: None,
        is,
        elsewhere: None,
        open: Vec::new(),
    }
}

/// How the repositories are named: not at all where there is one alone.
struct Words {
    is_many: bool,
}

impl Words {
    fn of_names(&self, names: &[&str]) -> String {
        match self.is_many && !names.is_empty() {
            true => t("security.of", &[("repos", &names.join(", "))]),
            false => String::new(),
        }
    }

    fn of(&self, repos: &[&RepoContent]) -> String {
        let names: Vec<&str> = repos.iter().map(|r| r.repo.as_str()).collect();
        self.of_names(&names)
    }

    /// The sentences where nothing is lacking. `untouched`: the repositories that need no pass.
    fn quiet(&self, clean: &Rests, untouched: &[&str], decided: &Decided) -> Vec<String> {
        let one = |(pass, repos): &(&Pass, Vec<&RepoContent>)| {
            let key = match pass.is_open {
                true if decided.fixed.contains(&pass.id) => "security.settled.fixed",
                true => "security.settled",
                false if !decided.asides.is_empty() => "security.clean.beside",
                false => "security.clean",
            };
            sentence(key, pass, &self.of(repos), "")
        };
        let mut fact: Vec<String> = clean.iter().map(one).collect();
        if !untouched.is_empty() {
            let repos = untouched.join(", ");
            fact.push(t("security.untouched", &[("repos", &repos)]));
        }
        fact
    }
}

/// How the passes stand to each repository, and the repositories whose files are those from the start of the intent, asked
/// only of those that no clean pass stands on.
fn stands_of<'a>(
    cx: &mut Cx,
    log: &[Value],
    now: &'a Content,
    places: &[Place],
    passes: &'a [Pass],
    decided: &Decided,
) -> (Vec<(&'a RepoContent, Stand<'a>)>, Vec<String>) {
    let stands = now.repos.iter().map(|r| (r, stand_of(passes, decided, r)));
    let mut stands: Vec<(&RepoContent, Stand)> = stands.collect();
    let not_clean = stands.iter().filter(|(_, s)| !matches!(s, Stand::Clean(_)));
    let not_clean: Vec<&RepoContent> = not_clean.map(|(r, _)| *r).collect();
    let begun = as_begun(cx, &not_clean);
    for (r, stand) in &mut stands {
        let is_begun = *stand == Stand::Never && begun.contains(&r.repo);
        let place = places.iter().find(|place| place.repo == r.repo);
        if is_begun && !is_known_elsewhere(passes, log, r, place) {
            *stand = Stand::AsBegun;
        }
    }
    (stands, begun)
}

/// Give what the passes saw the hash of now, where the two are the same product: an update of the harness makes no pass older.
fn name_as_now(passes: &mut [Pass], now: &Content, places: &[Place]) {
    for part in passes.iter_mut().flat_map(|pass| &mut pass.parts) {
        let now = now.repos.iter().find(|r| r.repo == part.of.repo);
        let place = places.iter().find(|place| place.repo == part.of.repo);
        if let (Some(now), Some(place)) = (now, place) {
            if product::is_same(place, &part.of, &now.files_hash) {
                part.of.files_hash = now.files_hash.clone();
            }
        }
    }
}

fn passes_said(
    cx: &mut Cx,
    log: &[Value],
    now: &Content,
    places: &[Place],
    decided: &Decided,
) -> Said {
    let mut passes = passes(cx.project(), log);
    name_as_now(&mut passes, now, places);
    let w = Words {
        is_many: cx.project().repos.len() > 1,
    };
    if now.repos.is_empty() && !passes.is_empty() {
        return plain(Is::Lacking, vec![t("security.unread", &[])]);
    }
    let (stands, begun) = stands_of(cx, log, now, places, &passes, decided);
    let (mut clean, mut older, mut open) = (Rests::new(), Rests::new(), Rests::new());
    let (mut never, mut untouched) = (Vec::new(), Vec::new());
    for (r, stand) in &stands {
        match stand {
            Stand::Clean(pass) => rest_on(&mut clean, pass, r),
            Stand::Older(pass) => rest_on(&mut older, pass, r),
            Stand::Open(all) => all.iter().for_each(|pass| rest_on(&mut open, pass, r)),
            Stand::Never => never.push(*r),
            Stand::AsBegun => untouched.push(r.repo.as_str()),
        }
    }
    if older.is_empty() && open.is_empty() && never.is_empty() {
        if clean.is_empty() {
            return plain(Is::Quiet, vec![t("security.as_begun", &[])]);
        }
        return plain(Is::Quiet, w.quiet(&clean, &untouched, decided));
    }
    // The work of these may lie in another checkout.
    let mut elsewhere: Vec<&str> = Vec::new();
    let is_begun = |r: &RepoContent| begun.contains(&r.repo);
    // What sets the content of now apart from the one that a pass saw, only of the repositories that rest on it.
    let mut apart = |pass: &Pass, repos: &[&'_ RepoContent]| {
        let (mut all, mut is_later) = (Vec::new(), true);
        for r in repos {
            let Some(part) = pass.parts.iter().find(|x| x.of.repo == r.repo) else {
                continue;
            };
            if part.of.files_hash == r.files_hash {
                continue;
            }
            let place = places.iter().find(|place| place.repo == r.repo);
            let change = changed(place, part, r, &w.of(&[r]));
            if !change.is_later && is_begun(r) {
                elsewhere.extend(
                    now.repos
                        .iter()
                        .find(|n| n.repo == r.repo)
                        .map(|n| n.repo.as_str()),
                );
            }
            is_later &= change.is_later;
            all.push(change.said);
        }
        (all.join("; "), is_later)
    };
    open.sort_by_key(|(pass, _)| passes.iter().position(|p| p == *pass));
    let mut fact = Vec::new();
    for (pass, repos) in &open {
        let tail = match apart(pass, repos).0 {
            changes if changes.is_empty() => changes,
            changes => t("security.open.other", &[("changed", &changes)]),
        };
        fact.push(sentence("security.open", pass, &w.of(repos), &tail));
    }
    for (pass, repos) in &older {
        let (changes, is_later) = apart(pass, repos);
        let key = match is_later {
            true => "security.older",
            false => "security.other",
        };
        fact.push(sentence(key, pass, &w.of(repos), &changes));
    }
    elsewhere.extend(
        never
            .iter()
            .filter(|r| is_begun(r))
            .map(|r| r.repo.as_str()),
    );
    if passes.is_empty() {
        fact.push(t("security.none", &[]));
    } else if !never.is_empty() {
        let names: Vec<&str> = never.iter().map(|r| r.repo.as_str()).collect();
        fact.push(t("security.partly", &[("repos", &names.join(", "))]));
    }
    elsewhere.sort_unstable();
    elsewhere.dedup();
    let is = if open.is_empty() {
        Is::Lacking
    } else {
        Is::Open
    };
    Said {
        elsewhere: (!elsewhere.is_empty()).then(|| w.of_names(&elsewhere)),
        open: open.iter().map(|(pass, _)| pass.id.clone()).collect(),
        ..plain(is, fact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(seq: u64, result: &str, saw: &str) -> Value {
        json!({"kind": REMOTE_CHECK, "name": NAME, "result": result, "saw": saw, "ms": 1, "seq": seq,
            "content": {"repos": [{"repo": "app", "commit": "c", "files_hash": "h"}]}})
    }

    fn open_of(lines: &[Value]) -> usize {
        let passes: Vec<Pass> = lines.iter().map(|l| pass_of(l, true)).collect();
        read(&passes, &Decided::of(&[]), "app").0.len()
    }

    #[test]
    fn a_clean_pass_closes_no_finding_of_another_machine_that_it_did_not_know() {
        let (found, mut clean) = (line(5, FAILED, "x"), line(6, PASSED, "y"));
        assert_eq!(open_of(&[found.clone(), clean.clone()]), 0);
        clean["put_before"] = json!([{"from": 4, "to": 5}]);
        assert_eq!(open_of(&[found.clone(), clean.clone()]), 1);
        assert_eq!(open_of(&[found, clean, line(7, PASSED, "z")]), 0);
    }

    #[test]
    fn what_stood_at_an_opening_is_what_it_names_or_what_lies_before_it_in_an_old_log() {
        let found = line(5, FAILED, "x");
        let (sealed, own) = (pass_of(&found, true), pass_of(&found, false));
        let mut opening = json!({"seq": 6, "at": "2026-01-01T00:00:00Z"});
        assert!(sealed.stood_at(&opening) && own.stood_at(&opening));
        opening["put_before"] = json!([{"from": 4, "to": 5}]);
        assert!(!sealed.stood_at(&opening));
        assert!(!sealed.stood_at(&json!({"seq": 4})));
        assert!(!own.stood_at(&json!({"seq": 6, "at": "1969-12-31T00:00:00Z"})));
        opening[FINDINGS] = json!([sealed.id]);
        assert!(sealed.stood_at(&opening) && own.stood_at(&opening));
        // A pass of another machine can be older than the opening and come after it.
        let none = json!({"seq": 6, "at": "2026-01-01T00:00:00Z", FINDINGS: []});
        assert!(!sealed.stood_at(&none) && !own.stood_at(&none));
    }
}
