//! What changed since an earlier page of a final gate, for the page of the next one: the files of each repository between
//! the commits that the two pages stand on, and the promises. It tells what git and the log say and decides nothing.

use crate::flow::decide::{decide, Content, Ev, GateKind};
use crate::flowcmd::events::{content_from_json, Opened, GATE_OPENED};
use crate::flowcmd::gather::{parse_refusal, Gathered};
use crate::flowcmd::pagedata::{row_id, Entry, Section};
use crate::flowcmd::snapshot::{take, Snap};
use crate::gitx;
use crate::refusal::R;
use crate::strings::t;
use crate::verify::content::{is_engines, Place};
use serde_json::Value;

/// How many files a row names before the rest goes behind a fold.
const NAMED: usize = 5;

/// An earlier page of a final gate.
struct Earlier<'a> {
    gate: &'a str,
    round: usize,
    /// The human approved it, and the approval counted.
    is_approved: bool,
    content: Content,
    promises: &'a [Snap],
}

/// The page to compare with: the final page that the human approved last, whatever was opened after it, and while there is
/// none the last one that got its link. An approval that did not count is none. None for a first page, and when the page
/// to compare with was recorded without its commit, as no older one is the last.
fn earlier<'a>(g: &'a Gathered, raw: &[Value]) -> Option<Earlier<'a>> {
    let events = &g.log.events;
    let is_opening = |e: &Ev| matches!(e, Ev::GateOpened { .. });
    let openings = events.iter().enumerate().filter(|(_, e)| is_opening(e));
    let openings: Vec<usize> = openings.map(|x| x.0).collect();
    let lines: Vec<&Value> = raw.iter().filter(|l| l["kind"] == GATE_OPENED).collect();
    // The three tell of the same openings. Where they do not, nothing is said.
    if openings.len() != g.log.opened.len() || lines.len() != openings.len() {
        return None;
    }
    // Where the approval stands, and which opening it is about.
    let mut approved: Option<(usize, usize)> = None;
    let mut linked = None;
    for (at, opened) in g.log.opened.iter().enumerate() {
        if opened.kind != GateKind::Final {
            continue;
        }
        // The round ends where the next one under the same name begins.
        let next = (at + 1..openings.len()).find(|n| g.log.opened[*n].gate == opened.gate);
        let end = next.map_or(events.len(), |n| openings[n]);
        let after = |upto: usize| {
            let mut input = g.input();
            input.events = &events[..upto];
            let gates = decide(&input).gates;
            let info = gates.into_iter().find(|i| i.name == opened.gate);
            info.map_or((false, false), |i| (i.approved, i.page_linked))
        };
        let (is_approved, is_linked) = after(end);
        if is_linked {
            linked = Some(at);
        }
        if is_approved {
            // What comes after an approval takes nothing back.
            let round: Vec<usize> = (openings[at] + 1..=end).collect();
            let word = openings[at] + 1 + round.partition_point(|upto| !after(*upto).0);
            approved = approved.max(Some((word, at)));
        }
    }
    let at = approved.map(|(_, at)| at).or(linked)?;
    let opened = &g.log.opened[at];
    let content = Some(&lines[at]["content"]).filter(|c| c.is_object())?;
    let same = |o: &&Opened| o.gate == opened.gate;
    Some(Earlier {
        gate: &opened.gate,
        round: g.log.opened[..=at].iter().filter(same).count(),
        is_approved: approved.is_some(),
        content: content_from_json(content),
        promises: &opened.snapshot,
    })
}

/// The files that differ between two commits, each with the key of the word for what became of it. None when git does not
/// say, as in a checkout that does not hold the older commit.
fn files_between(place: &Place, old: &str, new: &str) -> Option<Vec<(&'static str, String)>> {
    let mut args = vec!["diff-tree", "-r", "-z", "--no-renames", "--name-status"];
    args.extend([old, new, "--", "."]);
    let junk = gitx::junk_excludes();
    args.extend(junk.iter().map(String::as_str));
    let said = gitx::run(&place.dir, &args, &[]).ok().filter(|o| o.ok)?;
    let words: Vec<&str> = said.stdout.split('\0').collect();
    let files = words.as_chunks::<2>().0.iter().map(|pair| {
        let key = match pair[0] {
            "A" => "verify.since.added",
            "D" => "verify.since.removed",
            _ => "verify.since.edited",
        };
        (key, pair[1].to_string())
    });
    let files = files.filter(|(_, path)| place.whole || !is_engines(path));
    Some(files.collect())
}

/// One row: what changed, by name while there are few, and all of them behind a fold when there are more.
fn row(
    id: String,
    one: &str,
    many: &str,
    places: &[(&str, &str)],
    all: &[(&str, String)],
) -> Entry {
    let names: Vec<&str> = all
        .iter()
        .take(NAMED)
        .map(|(_, name)| name.as_str())
        .collect();
    let mut names = names.join(", ");
    if let Some(more) = all.len().checked_sub(NAMED).filter(|n| *n > 0) {
        names = t(
            "verify.since.and_more",
            &[("names", &names), ("n", &more.to_string())],
        );
    }
    // The page folds this part.
    let lines = all.iter().map(|(key, name)| t(key, &[("name", name)]));
    let lines: Vec<String> = lines.collect();
    let parts = vec![("more".to_string(), lines.join("\n"))];
    let n = all.len().to_string();
    let mut of = places.to_vec();
    of.extend([("n", n.as_str()), ("names", &names)]);
    Entry {
        id,
        kind: t("verify.since.kind", &[]),
        sentence: t(if all.len() == 1 { one } else { many }, &of),
        parts,
    }
}

/// The rows of the repositories whose files are others than on the earlier page.
fn repos(old: &Content, now: &Content, places: &[Place]) -> Vec<Entry> {
    let mut out = Vec::new();
    let plain = |repo: &str, key: &str| Entry {
        id: row_id("since", repo),
        kind: t("verify.since.kind", &[]),
        sentence: t(key, &[("repo", repo)]),
        parts: Vec::new(),
    };
    for r in &now.repos {
        let Some(before) = old.repos.iter().find(|b| b.repo == r.repo) else {
            out.push(plain(&r.repo, "verify.since.repo_new"));
            continue;
        };
        if before.files_hash == r.files_hash {
            continue;
        }
        let place = places.iter().find(|p| p.repo == r.repo);
        let files = place.and_then(|p| files_between(p, &before.commit, &r.commit));
        // The two hashes differ, so a list without a file is none either.
        out.push(match files.filter(|f| !f.is_empty()) {
            Some(files) => row(
                row_id("since", &r.repo),
                "verify.since.file",
                "verify.since.files",
                &[("repo", &r.repo)],
                &files,
            ),
            None => plain(&r.repo, "verify.since.unlisted"),
        });
    }
    let gone = |b: &&crate::flow::decide::RepoContent| !now.repos.iter().any(|r| r.repo == b.repo);
    let gone = old.repos.iter().filter(gone);
    out.extend(gone.map(|b| plain(&b.repo, "verify.since.repo_gone")));
    out
}

/// The promises that were edited, added or taken out since the earlier page.
fn promises(old: &[Snap], now: &[Snap]) -> Option<Entry> {
    let mut all: Vec<(&str, String)> = Vec::new();
    for p in now {
        match old.iter().find(|o| o.id == p.id) {
            None => all.push(("verify.since.added", p.id.clone())),
            Some(o) if o.fp != p.fp => all.push(("verify.since.edited", p.id.clone())),
            Some(_) => {}
        }
    }
    let gone = old.iter().filter(|o| !now.iter().any(|p| p.id == o.id));
    all.extend(gone.map(|o| ("verify.since.removed", o.id.clone())));
    let (one, many) = ("verify.since.promise", "verify.since.promises");
    (!all.is_empty()).then(|| row("since-promises".into(), one, many, &[], &all))
}

/// The section that says what changed since the earlier page, or none for a first one.
pub fn section(g: &Gathered, raw: &[Value], places: &[Place]) -> R<Option<Section>> {
    let Some(earlier) = earlier(g, raw) else {
        return Ok(None);
    };
    let now = take(&g.pages).map_err(|e| parse_refusal(&e))?;
    let mut entries = repos(&earlier.content, &g.content, places);
    entries.extend(promises(earlier.promises, &now));
    let round = earlier.round.to_string();
    let of = [("name", earlier.gate), ("round", round.as_str())];
    let (title, with) = match earlier.is_approved {
        true => ("verify.since.title", "verify.since.with"),
        false => ("verify.since.title_open", "verify.since.with_open"),
    };
    let mut note = t(with, &of);
    if entries.is_empty() {
        note = [note, t("verify.since.none", &[])].join(" ");
    }
    Ok(Some(Section {
        name: t(title, &[]),
        note,
        entries,
        folded: false,
        face: String::new(),
    }))
}
