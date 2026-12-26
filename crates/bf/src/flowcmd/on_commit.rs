//! Which commit a final gate is about: the "no" for one that the trunk has gone on from, the words for one that is not the
//! trunk, and the jobs whose work it does not hold.

use super::events::{content_from_json, GATE_OPENED};
use super::gather::Gathered;
use super::pagedata::{row_id, Entry, Section};
use super::reasons::refusal;
use crate::facts::trunk::{checkout_of, short, stands, Is, Stand, With};
use crate::flow::decide::{answer, decide, Answer, Content, GateKind, Reason, Standing, Try};
use crate::refusal::{refuse_owned, Fail, R};
use crate::store::Project;
use crate::strings::t;
use crate::util::shell_word;
use crate::verify::content::{places_of, Place};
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

/// The command that starts a verification in a folder.
fn start_in(repo: &str, dir: &Path) -> String {
    t(
        "flowcmd.on_commit.start",
        &[("folder", &folder_word(repo, dir))],
    )
}

/// The commands for the trunk: the one that starts its verification, after the one that makes its checkout where there is
/// none, and the words that name that checkout to the gate.
fn on_the_trunk(p: &Project, s: &Stand) -> Option<(String, String)> {
    let repo = p.repo(&s.repo).ok()?;
    let (dir, is_new) = checkout_of(repo, &s.tip);
    let start = start_in(&s.repo, &dir);
    let folder = folder_word(&s.repo, &dir);
    if !is_new {
        return Some((start, folder));
    }
    let word = |p: &Path| shell_word(&p.display().to_string());
    let of = [
        ("main", word(&repo.path)),
        ("dir", word(&dir)),
        ("tip", short(&s.tip).to_string()),
        ("command", start),
    ];
    let of = of.each_ref().map(|(k, x)| (*k, x.as_str()));
    Some((t("flowcmd.on_commit.made", &of), folder))
}

/// Refuses a final gate on a commit that the trunk has gone on from.
fn refuse_old(p: &Project, name: &str, stands: &[Stand], n: Option<u64>) -> R<()> {
    let old: Vec<&Stand> = stands.iter().filter(|s| s.is == Is::Old).collect();
    if old.is_empty() {
        return Ok(());
    }
    let n = n.unwrap_or(0).to_string();
    let mut because: Vec<String> = Vec::new();
    let mut steps: Vec<String> = Vec::new();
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
        let (command, folder) = on_the_trunk(p, s).unwrap_or_default();
        let more = [
            ("command", command.as_str()),
            ("name", name),
            ("folder", &folder),
        ];
        let of = [&values(s)[..], &more].concat();
        let step = match is_checkout {
            true => "flowcmd.on_commit.old.step.checkout",
            false => "flowcmd.on_commit.old.step",
        };
        steps.push(t(step, &of));
        steps.push(t("flowcmd.on_commit.old.then", &of));
    }
    Err(refuse_owned(
        t("flowcmd.on_commit.old.refused", &[("name", name)]),
        because.join("; "),
        steps,
        t("flowcmd.on_commit.old.worked_when", &[("name", name)]),
    ))
}

/// Names both commits in the "no" for a verification that ran on other files than the gate would be opened on.
fn with_commits(
    e: Fail,
    reasons: &[Reason],
    g: &Gathered,
    st: &Standing,
    places: &[Place],
) -> Fail {
    let Fail::Refused(mut r) = e else {
        return e;
    };
    let verified = g
        .verified(st)
        .filter(|_| reasons.contains(&Reason::VerificationNotCurrent));
    let Some((n, verified)) = verified else {
        return Fail::Refused(r);
    };
    let n = n.to_string();
    for now in &g.content.repos {
        let before = verified.repos.iter().find(|v| v.repo == now.repo);
        let Some(before) = before.filter(|v| v.files_hash != now.files_hash) else {
            continue;
        };
        let of = [
            ("n", n.as_str()),
            ("repo", &now.repo),
            ("commit", short(&before.commit)),
            ("now", short(&now.commit)),
        ];
        r.because = [r.because, t("flowcmd.on_commit.other", &of)].join("; ");
        let Some(place) = places.iter().find(|p| p.repo == now.repo) else {
            continue;
        };
        let start = start_in(&now.repo, &place.dir);
        let of = [&of[..], &[("command", start.as_str())]].concat();
        r.do_this.push(t("flowcmd.on_commit.other.step", &of));
    }
    Fail::Refused(r)
}

/// What is said of the trunk: that the verified commit is not it, or that the engine could not check it, what it was
/// compared with where that is not the local trunk, and that the fetched one holds what the local one lacks. The fetched
/// trunk itself is called by its name.
fn trunk_lines(stands: &[Stand], is_start: bool) -> Vec<String> {
    stands.iter().flat_map(|s| lines_of(s, is_start)).collect()
}

fn lines_of(s: &Stand, is_start: bool) -> Vec<String> {
    let fetched = s.fetched.as_ref();
    let of = [
        ("branch", s.branch.as_str()),
        ("fetched", fetched.map_or("", |f| short(&f.commit))),
    ];
    let say = |key: &str| t(key, &[&values(s)[..], &of].concat());
    // The main checkout is not the trunk, so only its "no" says anything.
    if s.with == With::Nothing || (s.with == With::Checkout && s.is != Is::Old) {
        return vec![say("flowcmd.on_commit.unknown.no_trunk")];
    }
    if s.is == Is::Unknown {
        return vec![say("flowcmd.on_commit.unknown")];
    }
    if fetched.is_some_and(|f| f.commit == s.commit) {
        return vec![say("flowcmd.on_commit.is_fetched")];
    }
    let mut out = Vec::new();
    match s.is {
        Is::Old if is_start && s.with == With::Checkout => {
            return vec![say("flowcmd.on_commit.old.start.checkout")];
        }
        Is::Old if is_start => out.push(say("flowcmd.on_commit.old.start")),
        Is::Beside if !is_start => out.push(say(match s.branch.is_empty() {
            true => "flowcmd.on_commit.not_trunk.no_branch",
            false => "flowcmd.on_commit.not_trunk",
        })),
        _ => {}
    }
    if s.with == With::Fetched {
        out.push(say("flowcmd.on_commit.with.fetched"));
    }
    match fetched.map(|f| f.is_held) {
        Some(true) => out.push(say("flowcmd.on_commit.fetched.held")),
        Some(false) => out.push(say("flowcmd.on_commit.fetched")),
        None if s.is_fetched_unknown => out.push(say("flowcmd.on_commit.fetched.unknown")),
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
        folded: false,
        face: String::new(),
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
        return Err(with_commits(no, &reasons, g, &standing, &places));
    }
    if !is_final {
        return Ok(About::default());
    }
    let stands = stands(p, &g.content, &places_of(p, dirs)?);
    refuse_old(p, name, &stands, g.verified(&standing).map(|v| v.0))?;
    Ok(About {
        trunk: trunk_lines(&stands, false),
        jobs: jobs_lines(g, &standing, jobs),
    })
}
