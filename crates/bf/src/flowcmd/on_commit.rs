//! Which commit a final gate is about: the "no" for one that the trunk has gone on from, the words for one that is not the
//! trunk, and the jobs whose work it does not hold.

use super::events::{content_from_json, GATE_OPENED};
use super::gather::Gathered;
use super::pagedata::{row_id, Entry, Folded, Section};
use super::reasons::{refusal, words};
use crate::facts::trunk::{checkout_of, short, since, stands, After, Is, Since, Stand, With};
use crate::flow::decide::{
    answer, decide, Answer, Content, GateKind, Reason, RepoContent, Standing, Try,
};
use crate::refusal::{refuse_owned, Fail, R};
use crate::store::Project;
use crate::strings::t;
use crate::util::shell_word;
use crate::verify::content::{disk_hash, places_of, tree_files_hash, Place};
use serde_json::Value;
use std::path::Path;

/// What the jobs of the intent say to the commits of a content, one sentence for each branch that they do not hold. The
/// jobs belong to the caller.
pub type JobsOn<'a> = &'a dyn Fn(&[&Content]) -> Vec<String>;

fn values(s: &Stand) -> [(&str, &str); 4] {
    [
        ("repo", &s.repo),
        ("commit", short(&s.commit)),
        ("trunk", &s.trunk),
        ("tip", short(&s.tip)),
    ]
}

fn folder_word(repo: &str, dir: &Path) -> String {
    shell_word(&[repo, &dir.display().to_string()].join("="))
}

/// The folders as the flags of a command, one for each repository: with one left out the command would read the main
/// checkout of that repository.
fn flags(folders: &[String]) -> String {
    let flag = |folder: &String| t("flowcmd.on_commit.flag", &[("folder", folder)]);
    folders.iter().map(flag).collect::<Vec<_>>().join(" ")
}

/// The command that starts a verification in these folders.
fn start_in(folders: &[String]) -> String {
    t("flowcmd.on_commit.start", &[("folders", &flags(folders))])
}

/// Several things as a sentence names them.
fn all_of(names: &[String]) -> String {
    names.join(&t("flowcmd.on_commit.and", &[]))
}

/// The checkouts that some repositories need at some commits: the command that makes the ones that are not there, empty
/// when all are, and the folders of all repositories. One that needs none keeps its folder.
fn checkouts(p: &Project, needed: &[(&str, &str)], places: &[Place]) -> (String, Vec<String>) {
    let word = |p: &Path| shell_word(&p.display().to_string());
    let (mut made, mut folders) = (Vec::new(), Vec::new());
    for place in places {
        let need = needed.iter().find(|(repo, _)| *repo == place.repo);
        let Some((commit, repo)) = need.and_then(|(_, c)| Some((*c, p.repo(&place.repo).ok()?)))
        else {
            folders.push(folder_word(&place.repo, &place.dir));
            continue;
        };
        let (dir, is_new) = checkout_of(repo, commit, place.whole);
        folders.push(folder_word(&place.repo, &dir));
        if is_new {
            let (main, dir) = (word(&repo.path), word(&dir));
            let of = [
                ("main", main.as_str()),
                ("dir", &dir),
                ("tip", short(commit)),
            ];
            made.push(t("flowcmd.on_commit.made", &of));
        }
    }
    (made.join(" && "), folders)
}

/// The step that makes checkouts, when there is one to make. It stands alone, because the guard files a pass only for a
/// `bf verify start` that is a call of its own.
fn step_of(made: String) -> Vec<String> {
    let step = (!made.is_empty()).then(|| t("flowcmd.on_commit.made.step", &[("command", &made)]));
    step.into_iter().collect()
}

/// Refuses a final gate on a commit that the trunk has gone on from.
fn refuse_old(
    p: &Project,
    name: &str,
    stands: &[Stand],
    places: &[Place],
    n: Option<u64>,
) -> R<()> {
    let old: Vec<&Stand> = stands.iter().filter(|s| s.is == Is::Old).collect();
    if old.is_empty() {
        return Ok(());
    }
    let n = n.unwrap_or(0).to_string();
    let mut because: Vec<String> = Vec::new();
    let mut what: Vec<String> = Vec::new();
    for s in &old {
        let is_checkout = s.with == With::Checkout;
        let why = match is_checkout {
            true => "flowcmd.on_commit.old.because.checkout",
            false => "flowcmd.on_commit.old.because",
        };
        because.push(t(why, &[&values(s)[..], &[("n", n.as_str())]].concat()));
        if s.with == With::Fetched {
            because.push(t("flowcmd.on_commit.old.with.fetched", &values(s)));
        }
        let of = match is_checkout {
            true => "flowcmd.on_commit.old.what.checkout",
            false => "flowcmd.on_commit.old.what",
        };
        what.push(t(of, &values(s)));
    }
    let needed: Vec<(&str, &str)> = old.iter().map(|s| (s.repo.as_str(), &*s.tip)).collect();
    let (made, folders) = checkouts(p, &needed, places);
    let of = [
        ("what", all_of(&what)),
        ("command", start_in(&folders)),
        ("name", name.to_string()),
        ("folders", flags(&folders)),
    ];
    let of = of.each_ref().map(|(k, x)| (*k, x.as_str()));
    let then = match places.len() {
        0 | 1 => "flowcmd.on_commit.old.then",
        _ => "flowcmd.on_commit.old.then.several",
    };
    Err(refuse_owned(
        t("flowcmd.on_commit.old.refused", &[("name", name)]),
        because.join("; "),
        [
            step_of(made),
            vec![t("flowcmd.on_commit.old.step", &of), t(then, &of)],
        ]
        .concat(),
        t("flowcmd.on_commit.old.worked_when", &[("name", name)]),
    ))
}

/// Names what stands in the way in each repository in the "no" of a final gate: the folders that hold changes no commit
/// has, and both commits where the verification ran on another one than the gate would be opened on. The steps lead to
/// the one content or to the other, for all repositories at once.
fn with_commits(
    p: &Project,
    e: Fail,
    name: &str,
    reasons: &[Reason],
    g: &Gathered,
    st: &Standing,
    places: &[Place],
) -> Fail {
    let Fail::Refused(mut r) = e else {
        return e;
    };
    let open = open_folders(reasons, g, places);
    let mut because = vec![r.because.clone()];
    for place in &open {
        let dir = place.dir.display().to_string();
        let of = [("repo", place.repo.as_str()), ("dir", &dir)];
        because.push(t("flowcmd.on_commit.open", &of));
    }
    let verified = g
        .verified(st)
        .filter(|_| reasons.contains(&Reason::VerificationNotCurrent));
    let mut other: Vec<&RepoContent> = Vec::new();
    for now in &g.content.repos {
        let Some((n, content)) = &verified else {
            continue;
        };
        let before = content.repos.iter().find(|v| v.repo == now.repo);
        let Some(before) = before.filter(|v| v.files_hash != now.files_hash) else {
            continue;
        };
        other.push(before);
        // On the verified commit itself only open changes make other files, and those are named already.
        if before.commit != now.commit {
            let n = n.to_string();
            let of = [
                ("n", n.as_str()),
                ("repo", &now.repo),
                ("commit", short(&before.commit)),
                ("now", short(&now.commit)),
            ];
            because.push(t("flowcmd.on_commit.other", &of));
        }
    }
    if places.is_empty() || (open.is_empty() && other.is_empty()) {
        return Fail::Refused(r);
    }
    // The next "no" would be about these. A folder with open changes gets a commit of its own, which is not behind.
    let stands = stands(p, &g.content, places);
    let is_behind = |s: &&Stand| {
        let is_open = open.iter().any(|place| place.repo == s.repo);
        s.is == Is::Old && s.with != With::Checkout && !is_open
    };
    let behind: Vec<&Stand> = stands.iter().filter(is_behind).collect();
    because.extend(
        behind
            .iter()
            .map(|s| t("flowcmd.on_commit.behind", &values(s))),
    );
    // The steps below say with folders and commits what these say without.
    let general = [Reason::NotCleanCheckout, Reason::VerificationNotCurrent].map(|r| words(&r).1);
    r.do_this.retain(|step| !general.contains(step));
    let can_open = verified.is_some_and(|(_, content)| opens_on(p, g, content));
    if can_open && !other.is_empty() {
        let needed: Vec<(&str, &str)> = other.iter().map(|v| (&*v.repo, &*v.commit)).collect();
        let (made, folders) = checkouts(p, &needed, places);
        let commit = |v: &&RepoContent| {
            let of = [("commit", short(&v.commit)), ("repo", v.repo.as_str())];
            t("flowcmd.on_commit.of", &of)
        };
        let commits: Vec<String> = other.iter().map(commit).collect();
        let of = [
            ("name", name),
            ("was", &all_of(&commits)),
            ("folders", &flags(&folders)),
        ];
        r.do_this.extend(step_of(made));
        r.do_this.push(t("flowcmd.on_commit.was.step", &of));
    }
    let needed: Vec<(&str, &str)> = behind.iter().map(|s| (s.repo.as_str(), &*s.tip)).collect();
    let (made, folders) = checkouts(p, &needed, places);
    let trunks: Vec<String> = behind
        .iter()
        .map(|s| t("flowcmd.on_commit.old.what", &values(s)))
        .collect();
    let with = match trunks.is_empty() {
        true => String::new(),
        false => t(
            "flowcmd.on_commit.here.with",
            &[("trunks", &all_of(&trunks))],
        ),
    };
    let repos: Vec<String> = open.iter().map(|place| place.repo.clone()).collect();
    let key = match repos.is_empty() {
        true => "flowcmd.on_commit.here.step",
        false => "flowcmd.on_commit.here.step.open",
    };
    let (start, repos) = (start_in(&folders), all_of(&repos));
    let of = [
        ("command", start.as_str()),
        ("repos", &repos),
        ("with", &with),
    ];
    r.do_this.extend(step_of(made));
    r.do_this.push(t(key, &of));
    r.because = because.join("; ");
    Fail::Refused(r)
}

/// Whether clean checkouts of the verified content get past what is wrong here: the verification counts there, and the
/// trunk has not gone on from it.
fn opens_on(p: &Project, g: &Gathered, verified: &Content) -> bool {
    let mut input = g.input();
    let content = Content {
        clean: true,
        ..verified.clone()
    };
    input.content = &content;
    let is_of_it = |r: &Reason| {
        matches!(
            r,
            Reason::VerificationNotCurrent | Reason::VerificationNotPassing
        )
    };
    let counts = match answer(&input, &Try::OpenGate(GateKind::Final)) {
        Answer::No(reasons) => !reasons.iter().any(is_of_it),
        _ => true,
    };
    counts && stands(p, &content, &[]).iter().all(|s| s.is != Is::Old)
}

/// The folders that hold changes no commit has, where the gate is refused for one. Empty when git cannot say which.
fn open_folders<'a>(reasons: &[Reason], g: &Gathered, places: &'a [Place]) -> Vec<&'a Place> {
    if !reasons.contains(&Reason::NotCleanCheckout) {
        return Vec::new();
    }
    let is_open = |place: &&Place| {
        let now = g.content.repos.iter().find(|r| r.repo == place.repo);
        now.is_some_and(|r| {
            // The content may name the files of the verification, so the folder itself is read.
            let files = tree_files_hash(&place.dir, &r.commit, place.whole);
            let on_disk = disk_hash(&place.dir, place.whole);
            files.is_ok_and(|files| on_disk.is_ok_and(|on_disk| files != on_disk))
        })
    };
    places.iter().filter(is_open).collect()
}

/// What is said of the trunk: that the verified commit is not it, or that the engine could not check it, what it was
/// compared with where that is not the local trunk, and that the fetched one holds what the local one lacks. The fetched
/// trunk itself is called by its name.
fn trunk_lines(stands: &[Stand], is_start: bool) -> Vec<String> {
    let said = |s| keys_of(s, is_start).into_iter().map(|key| say(key, s));
    stands.iter().flat_map(said).collect()
}

/// The sentence of one of these keys, with the branches and the commits of where the verified commit stands.
fn say(key: &str, s: &Stand) -> String {
    let fetched = s.fetched.as_ref();
    let of = [
        ("branch", s.branch.as_str()),
        ("fetched", fetched.map_or("", |f| short(&f.commit))),
    ];
    t(key, &[&values(s)[..], &of].concat())
}

/// The same lines for a page: each in words, without a commit, with the line that names them. The page shows the
/// words in the open and the other line in a fold under them.
fn page_lines(stands: &[Stand]) -> Vec<Folded> {
    let lines = |s| {
        keys_of(s, false).into_iter().map(|key| {
            let words = key.replacen("on_commit.", "on_commit.page.", 1);
            Folded {
                words: say(&words, s),
                full: say(key, s),
                of: "commits",
            }
        })
    };
    stands.iter().flat_map(lines).collect()
}

/// Which sentences there are to say.
fn keys_of(s: &Stand, is_start: bool) -> Vec<&'static str> {
    let fetched = s.fetched.as_ref();
    // The main checkout is not the trunk, so only its "no" says anything.
    if s.with == With::Nothing || (s.with == With::Checkout && s.is != Is::Old) {
        return vec!["flowcmd.on_commit.unknown.no_trunk"];
    }
    if s.is == Is::Unknown {
        return vec!["flowcmd.on_commit.unknown"];
    }
    if fetched.is_some_and(|f| f.commit == s.commit) {
        return vec!["flowcmd.on_commit.is_fetched"];
    }
    let mut out = Vec::new();
    match s.is {
        Is::Old if is_start && s.with == With::Checkout => {
            return vec!["flowcmd.on_commit.old.start.checkout"];
        }
        Is::Old if is_start => out.push("flowcmd.on_commit.old.start"),
        Is::Beside if !is_start => out.push(match s.branch.is_empty() {
            true => "flowcmd.on_commit.not_trunk.no_branch",
            false => "flowcmd.on_commit.not_trunk",
        }),
        _ => {}
    }
    if s.with == With::Fetched {
        out.push("flowcmd.on_commit.with.fetched");
    }
    match fetched.map(|f| f.is_held) {
        Some(true) => out.push("flowcmd.on_commit.fetched.held"),
        Some(false) => out.push("flowcmd.on_commit.fetched"),
        None if s.is_fetched_unknown => out.push("flowcmd.on_commit.fetched.unknown"),
        None => {}
    }
    out
}

/// The lines for an approval of a final gate whose trunk has gone on since the gate was opened: that takes nothing back.
pub fn moved_since(p: &Project, log: &[Value], gate: &str) -> Vec<String> {
    let of_gate = |e: &&Value| e["kind"] == GATE_OPENED && e["gate"] == gate;
    let opened = log
        .iter()
        .rfind(of_gate)
        .filter(|e| e["content"].is_object());
    let content = opened.map(|e| content_from_json(&e["content"]));
    let stands = content.map(|c| stands(p, &c, &[])).unwrap_or_default();
    // The main checkout is not the trunk, and says nothing of where that went.
    let moved = stands
        .iter()
        .filter(|s| s.is == Is::Old && s.with != With::Checkout);
    moved
        .map(|s| t("flowcmd.on_commit.moved_since", &values(s)))
        .collect()
}

/// What the status says of the fetched trunk once the final gate is approved: that it holds what the local one lacks, and
/// whether the approved commit has it, or what git could not compare.
pub fn fetched_beside(p: &Project, approved: &Value) -> Vec<String> {
    let line = |s: &Since| {
        let key = match (s.is, &s.local) {
            (After::Approved, _) => "flowcmd.on_commit.approved.is_fetched",
            (After::Held, _) => "flowcmd.on_commit.approved.fetched.held",
            (After::More, Some(_)) => "flowcmd.on_commit.approved.fetched",
            (After::More, None) => "flowcmd.on_commit.approved.alone",
            (After::Unknown, Some(_)) => "flowcmd.on_commit.approved.fetched.unknown",
            (After::Unknown, None) => "flowcmd.on_commit.approved.alone.unknown",
            (After::Apart, _) => "flowcmd.on_commit.approved.apart",
        };
        let of = [
            ("repo", s.repo.as_str()),
            ("commit", short(&s.commit)),
            ("trunk", &s.trunk),
            ("tip", s.local.as_deref().map_or("", short)),
            ("fetched", short(&s.fetched)),
        ];
        t(key, &of)
    };
    let all = since(p, &content_from_json(approved));
    all.iter().map(line).collect()
}

/// The jobs whose work the verified commit does not hold.
fn jobs_lines(g: &Gathered, st: &Standing, jobs: Option<JobsOn>) -> Vec<String> {
    let Some(jobs) = jobs else {
        return Vec::new();
    };
    let mut on = vec![&g.content];
    // The gate may stand on a later commit with the same files, such as the one of a merge.
    on.extend(g.verified(st).map(|(_, content)| content));
    jobs(&on)
}

/// The same as a section of the page. None when there is nothing to name.
pub fn jobs_section(lines: &[String]) -> Option<Section> {
    let entry = |(i, line): (usize, &String)| Entry {
        id: row_id("job", &(i + 1).to_string()),
        kind: t("flowcmd.on_commit.jobs.kind", &[]),
        sentence: line.clone(),
        parts: Vec::new(),
    };
    (!lines.is_empty()).then(|| Section {
        answered: false,
        as_written: false,
        name: t("flowcmd.on_commit.jobs.title", &[]),
        note: t("flowcmd.on_commit.jobs.note", &[]),
        entries: lines.iter().enumerate().map(entry).collect(),
    })
}

/// The lines for the start of a verification: that the trunk has gone on from its commit or that this could not be
/// checked, what it was compared with, and that the fetched trunk is another one than the local.
pub fn start_lines(p: &Project, content: &Content, places: &[Place]) -> Vec<String> {
    trunk_lines(&stands(p, content, places), true)
}

/// What a final gate says of the commit it is about.
#[derive(Default)]
pub struct About {
    /// That it is not the trunk or that this could not be checked, what it was compared with, and that the fetched trunk is
    /// another one than the local.
    pub trunk: Vec<String>,
    /// The same for the page: the words without commits, each with the line that names them.
    pub page: Vec<Folded>,
    /// The jobs whose work it does not hold.
    pub jobs: Vec<String>,
}

/// Asks the deciding function whether the gate may open, and refuses a final one on a commit that the trunk has gone on
/// from. Gives what is to be said of the commit.
pub fn may_open(
    p: &Project,
    g: &Gathered,
    (name, kind): (&str, &str),
    try_of: GateKind,
    dirs: &[String],
    jobs: Option<JobsOn>,
) -> R<About> {
    let input = g.input();
    let standing = decide(&input);
    let is_final = try_of == GateKind::Final;
    if let Answer::No(reasons) = answer(&input, &Try::OpenGate(try_of)) {
        let of = [("kind", kind), ("name", name)];
        let refused = t("flowcmd.gate.open.refused", &of);
        let no = refusal(refused, t("flowcmd.gate.open.worked_when", &[]), &reasons);
        let places = places_of(p, dirs).unwrap_or_default();
        return Err(with_commits(p, no, name, &reasons, g, &standing, &places));
    }
    if !is_final {
        return Ok(About::default());
    }
    let places = places_of(p, dirs)?;
    let stands = stands(p, &g.content, &places);
    refuse_old(
        p,
        name,
        &stands,
        &places,
        g.verified(&standing).map(|v| v.0),
    )?;
    Ok(About {
        trunk: trunk_lines(&stands, false),
        page: page_lines(&stands),
        jobs: jobs_lines(g, &standing, jobs),
    })
}
