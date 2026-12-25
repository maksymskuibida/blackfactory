//! `bf gate open`, `bf gate list` and `bf gate show` of the one flow.
//!
//! Opening a gate takes the snapshot of the promises, asks the deciding function whether a gate of that kind
//! may open, writes the page data beside the records and records `gate.opened`. The function says every "no";
//! this module adds no rule. A plain input error (a bad name, a record that does not parse) names the place.

use super::events::{
    content_json, gate_kind_name, gate_kind_of, gate_opened, list_shown, page_name, Decoded,
    GATE_OPENED, LIST_SHOWN,
};
use super::gather::{
    append, data_dir, gather_at, gather_log, parse_records, parse_refusal, read_records, Gathered,
    Want,
};
use super::listing::shown_of;
use super::moved::{proposed_rules, texts_of, Arrange, Moved};
use super::openlist::lists;
use super::pagedata::{
    built_name, group_of, render, render_json, set_apart, slug, Entry, GateData,
};
use super::reasons::refusal;
use super::said::{self, Said};
use super::snapshot::{also, also_json, take};
use crate::flow::decide::{answer, decide, Answer, GateKind, Outdated, Try};
use crate::flow::page::Page;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use crate::verify::content::places_of;
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The longest gate name: it is also the name of its page.
const NAME_MAX: usize = 60;

/// What `bf gate open` did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenedGate {
    pub name: String,
    pub kind: GateKind,
    pub round: u64,
    pub promises: usize,
    /// The name to build the page under, which no other run has.
    pub page: String,
    /// The page data as text of the record format, and in the JSON form the page template takes.
    pub data_md: PathBuf,
    pub data_json: PathBuf,
    /// The folder of the records.
    pub records: PathBuf,
}

fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= NAME_MAX
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Open a gate: the snapshot of the records now, the page data, the event.
pub fn open(cx: &mut Cx, name: &str, kind: &str, files: Option<&[PathBuf]>) -> R<OpenedGate> {
    open_at(cx, name, kind, files, &[])
}

/// `open`, with the folders the caller named for the repositories (`--dir`). Only the final gate reads them.
pub fn open_at(
    cx: &mut Cx,
    name: &str,
    kind: &str,
    files: Option<&[PathBuf]>,
    dirs: &[String],
) -> R<OpenedGate> {
    open_with(cx, name, kind, files, dirs, None)
}

/// `open_at`, with who puts the records of a moved run in order for the page.
pub fn open_with(
    cx: &mut Cx,
    name: &str,
    kind: &str,
    files: Option<&[PathBuf]>,
    dirs: &[String],
    arrange: Option<Arrange>,
) -> R<OpenedGate> {
    if !name_ok(name) {
        return Err(from_key("flowcmd.gate.name", &[("name", name)]));
    }
    let Some(gate_kind) = gate_kind_of(kind) else {
        return Err(from_key("flowcmd.gate.kind", &[("kind", kind)]));
    };
    let is_final = gate_kind == GateKind::Final;
    if is_final && files.is_some() {
        return Err(from_key("flowcmd.gate.final_files", &[("name", name)]));
    }
    // Every record counts for the decision and for the list, also when the page shows only some of them.
    let g = gather_at(cx, None, Want { content: is_final }, dirs)?;
    if let Some(other) = g
        .log
        .opened
        .iter()
        .map(|o| o.gate.as_str())
        .find(|o| *o != name && alike(o) == alike(name))
    {
        let places = [("name", name), ("other", other)];
        return Err(from_key("flowcmd.gate.name_alike", &places));
    }
    let input = g.input();
    if let Answer::No(reasons) = answer(&input, &Try::OpenGate(gate_kind)) {
        return Err(refusal(
            t(
                "flowcmd.gate.open.refused",
                &[("kind", kind), ("name", name)],
            ),
            t("flowcmd.gate.open.worked_when", &[]),
            &reasons,
        ));
    }
    let mut standing = decide(&input);
    // The lines without a seal join the list after the function ran.
    let mut g = g;
    crate::standing::own::join(cx, &mut g, &mut standing)?;
    let mut lists = lists(&g, &standing);
    let (mut records, mut pages) = match files {
        Some(f) => {
            let records = read_records(cx.project(), Some(f))?;
            let (pages, _) = parse_records(&records)?;
            (records, pages)
        }
        None => (g.records.clone(), g.pages.clone()),
    };
    let snapshot = take(&pages).map_err(|e| parse_refusal(&e))?;
    let others = also_json(&also(&pages));
    let round = g.log.opened.iter().filter(|o| o.gate == name).count() as u64 + 1;
    let (mut caution, mut extra) = if is_final {
        let (caution, mut parts) = super::final_page::final_parts(cx, &g, &standing)?;
        let places = places_of(cx.project(), dirs)?;
        let since = super::since::section(&g, &cx.log_lines()?, &places)?;
        parts.splice(0..0, since);
        (caution, parts)
    } else {
        (String::new(), Vec::new())
    };
    lists.open.extend(skipped_lines(cx.project()));
    // An id that stands twice is refused on the records as they are, before any item is moved to another section.
    let mut used = ids_of_records(&pages)?;
    let mut moved = Moved::default();
    if let Some(arrange) = arrange {
        moved = arrange(&pages);
        moved.first.extend(proposed_rules(&mut lists.open));
        pages = std::mem::take(&mut moved.pages);
        used = ids_of_records(&pages)?;
        records = texts_of(&pages);
        caution = std::mem::take(&mut moved.caution);
        extra.append(&mut moved.last);
    }
    for s in &mut moved.first {
        set_apart(&mut used, "row", &mut s.entries);
    }
    set_apart(&mut used, "list", &mut lists.open);
    for s in &mut extra {
        set_apart(&mut used, "row", &mut s.entries);
    }
    set_apart(&mut used, "note", &mut lists.notes);
    let promises: BTreeSet<String> = snapshot.iter().map(|s| s.id.clone()).collect();
    let (page, caution) = own_page(cx.project(), name, round, caution);
    let data = GateData {
        caution: &caution,
        name,
        page: &page,
        kind,
        round,
        records: &records,
        open: &lists.open,
        notes: &lists.notes,
        promises: &promises,
        extra: &extra,
        first: &moved.first,
        labels: &moved.labels,
        texts: &moved.texts,
    };
    let (data_md, data_json, json_form) = write_data(cx.project(), &data, &mut pages)?;
    let mut payload = gate_opened(
        name,
        gate_kind,
        &snapshot,
        &lists.shown,
        &standing
            .open_changes
            .iter()
            .map(shown_of)
            .collect::<Vec<_>>(),
        &util::sha256_hex(json_form.as_bytes()),
    );
    payload["also"] = others;
    if is_final {
        // What the human approves with a final gate, so that a later merge can be compared with it.
        payload["content"] = content_json(&g.content);
        // Where it stands, to be read again when the human's word comes.
        payload["checkouts"] = said::checkouts_json(&places_of(cx.project(), dirs)?);
    }
    let mut lines = vec![(GATE_OPENED.to_string(), payload)];
    // As a list does: a change that was shown and is gone is not covered by older words when it returns.
    if !standing.shown_gone.is_empty() {
        let gone = list_shown(&standing.shown_gone, &[], &[]);
        lines.insert(0, (LIST_SHOWN.to_string(), gone));
    }
    append(cx, lines)?;
    Ok(OpenedGate {
        name: name.to_string(),
        kind: gate_kind,
        round,
        promises: snapshot.len(),
        page,
        data_md,
        data_json,
        records: cx.project().records_dir(),
    })
}

/// The name of the page of this gate, and the caution with the line about the rounds that stand in another page.
fn own_page(p: &Project, gate: &str, round: u64, caution: String) -> (String, String) {
    let page = built_name(p.space(), p.intent(), gate);
    match earlier_rounds(p, gate, &page).filter(|_| round > 1) {
        Some(line) => (page, [caution, line].join("\n").trim().to_string()),
        None => (page, caution),
    }
}

/// Write the page data in both forms: the two files, and the text of the second.
fn write_data(p: &Project, data: &GateData, pages: &mut [Page]) -> R<(PathBuf, PathBuf, String)> {
    let md = render(data);
    let dir = data_dir(p);
    fs::create_dir_all(&dir)?;
    place_pictures(pages, &p.records_dir(), &dir);
    let json_form = serde_json::to_string_pretty(&render_json(data, pages))?;
    let data_md = dir.join(format!("{}.md", page_name(data.name)));
    let data_json = data_path(p, data.name);
    util::atomic_write(&data_md, md.as_bytes())?;
    util::atomic_write(&data_json, json_form.as_bytes())?;
    Ok((data_md, data_json, json_form))
}

/// The line for a page that does not go on from the one of the rounds before: an engine of before built that under the name of
/// the gate alone, as the data of the last round says. The line stays until the page is built under its own name.
fn earlier_rounds(p: &Project, gate: &str, page: &str) -> Option<String> {
    let old = page_name(gate);
    let line = t("flowcmd.page.earlier", &[("page", &old)]);
    let last = fs::read_to_string(data_path(p, gate)).ok()?;
    let last: serde_json::Value = serde_json::from_str(&last).ok()?;
    let has_line = || {
        last["intro"]
            .as_str()
            .is_some_and(|s| s.lines().any(|l| l == line))
    };
    let is_built = || {
        layout::built_pages(&p.root)
            .join(page)
            .join("history.json")
            .is_file()
    };
    (last["name"] == old.as_str() || (has_line() && !is_built())).then_some(line)
}

/// The entry of the open list that names the lines the engine left out, when there are any.
fn skipped_lines(p: &Project) -> Option<Entry> {
    let left_out = crate::standing::own::read(p).left_out();
    (!left_out.is_empty()).then(|| Entry {
        id: "lines-skipped".into(),
        kind: "note".into(),
        sentence: left_out.join(" "),
        parts: Vec::new(),
    })
}

/// A gate name as the folder of its page and a file system that ignores case see it.
fn alike(name: &str) -> String {
    slug(&name.to_ascii_lowercase())
}

/// The ids of every item of the records, as the page builds an address from each. Two items with one address are
/// refused with their places: marks are stored by it, and the page cannot be built.
fn ids_of_records(pages: &[Page]) -> R<BTreeSet<String>> {
    let mut seen: HashMap<String, String> = HashMap::new();
    for page in pages {
        for it in &page.items {
            let line = it.line.to_string();
            let place = [("file", page.file.as_str()), ("line", line.as_str())];
            let here = t("flowcmd.gate.id_twice.record", &place);
            if let Some(other) = seen.insert(slug(&it.id), here) {
                return Err(from_key(
                    "flowcmd.gate.id_twice",
                    &[
                        ("id", &it.id),
                        ("file", &page.file),
                        ("line", &line),
                        ("other", &other),
                    ],
                ));
            }
        }
    }
    // The id of a group heading cannot be that of an item. Groups may share one.
    let mut groups: BTreeSet<String> = BTreeSet::new();
    for page in pages {
        for h in page.sections.iter().flat_map(|s| &s.groups) {
            let (id, _) = group_of(&h.name);
            if id.is_empty() {
                continue;
            }
            if let Some(other) = seen.get(&slug(&id)) {
                let line = h.line.to_string();
                let places = [
                    ("id", id.as_str()),
                    ("file", &page.file),
                    ("line", &line),
                    ("other", other),
                ];
                return Err(from_key("flowcmd.gate.id_twice", &places));
            }
            groups.insert(slug(&id));
        }
    }
    Ok(seen.into_keys().chain(groups).collect())
}

/// The way from one folder to a path, with no part of it absolute.
fn way_to(from: &Path, to: &Path) -> PathBuf {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let up = a[same..].iter().map(|_| Component::ParentDir);
    up.chain(b[same..].iter().copied()).collect()
}

/// A picture is named from the folder of its record. The page is built from the data folder, so its path is
/// written from there.
pub fn place_pictures(pages: &mut [Page], records: &Path, data: &Path) {
    for page in pages {
        let file = records.join(&page.file);
        let folder = file.parent().unwrap_or(records);
        for (name, text) in page.items.iter_mut().flat_map(|i| i.parts.iter_mut()) {
            if name == "picture" {
                *text = placed(text, folder, data);
            }
        }
    }
}

/// The text of one picture, named from `folder`, with its path written from the data folder.
pub fn placed(text: &str, folder: &Path, data: &Path) -> String {
    if text.starts_with("data:") {
        return text.to_string();
    }
    let real = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let (path, rest) = match text.split_once('|') {
        Some((p, r)) => (p.trim(), format!(" | {}", r.trim())),
        None => (text.trim(), String::new()),
    };
    let at = real(folder).join(path);
    let at = match (at.parent(), at.file_name()) {
        (Some(dir), Some(name)) => real(dir).join(name),
        _ => at,
    };
    format!("{}{rest}", way_to(&real(data), &at).display())
}

/// The words `bf gate open` prints.
pub fn opened_text(o: &OpenedGate) -> String {
    let kind = gate_kind_name(o.kind);
    let round = o.round.to_string();
    let count = o.promises.to_string();
    let places = [
        ("kind", kind),
        ("name", o.name.as_str()),
        ("round", round.as_str()),
        ("count", count.as_str()),
    ];
    let data = o.data_json.display().to_string();
    [
        t("flowcmd.gate.opened.line", &places),
        t("flowcmd.gate.opened.data", &[("path", &data)]),
        super::gather::records_line(&o.records),
        t(
            "flowcmd.gate.opened.next",
            &[
                ("name", &o.name),
                ("page", &o.page),
                ("path", &crate::remote::shown_dir(&o.data_json)),
            ],
        ),
    ]
    .join("\n")
}

/// One gate as `list` and `show` tell it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GateRow {
    pub name: String,
    pub kind: GateKind,
    pub round: u64,
    pub approved: bool,
    pub page_linked: bool,
    pub url: Option<String>,
    pub promises: usize,
    /// The human's word for the gate as it was opened last.
    pub said: Option<Said>,
    /// The word came, and the gate does not count as approved.
    pub outdated: Option<Outdated>,
}

/// The gates of the intent as the log tells them, in the order they were first opened.
pub fn rows(g: &Gathered) -> Vec<GateRow> {
    let st = decide(&g.input());
    st.gates
        .iter()
        .map(|info| {
            let last = g
                .log
                .opened
                .iter()
                .rev()
                .find(|o| o.gate == info.name)
                .map(|o| o.snapshot.len())
                .unwrap_or(0);
            GateRow {
                name: info.name.clone(),
                kind: info.kind,
                round: g.log.opened.iter().filter(|o| o.gate == info.name).count() as u64,
                approved: info.approved,
                page_linked: info.page_linked,
                url: if info.page_linked {
                    g.log.urls.get(&info.name).cloned()
                } else {
                    None
                },
                promises: last,
                said: g
                    .log
                    .said
                    .get(&info.name)
                    .filter(|_| info.approved || info.outdated.is_some())
                    .cloned(),
                outdated: info.outdated.clone(),
            }
        })
        .collect()
}

fn state_key(r: &GateRow) -> &'static str {
    if r.approved {
        "approved"
    } else if r.outdated.is_some() {
        "outdated"
    } else if r.page_linked {
        "waiting_word"
    } else {
        "waiting_page"
    }
}

pub fn row_json(r: &GateRow) -> Value {
    let mut row = json!({
        "name": r.name,
        "kind": gate_kind_name(r.kind),
        "round": r.round,
        "state": state_key(r),
        "approved": r.approved,
        "page_linked": r.page_linked,
        "url": r.url,
        "promises": r.promises,
    });
    if let Some(s) = &r.said {
        said::put(&mut row, s);
    }
    if let Some(d) = &r.outdated {
        row["outdated"] = json!(said::outdated_words(d));
    }
    row
}

/// The line of a gate in `bf gate list`.
pub fn row_text(r: &GateRow) -> String {
    t(
        "flowcmd.gate.list.line",
        &[
            ("name", &r.name),
            ("kind", gate_kind_name(r.kind)),
            ("round", &r.round.to_string()),
            (
                "state",
                &t(&format!("flowcmd.gate.state.{}", state_key(r)), &[]),
            ),
        ],
    )
}

/// `bf gate list`.
pub fn list(cx: &mut Cx) -> R<Vec<GateRow>> {
    Ok(rows(&gather_log(cx)?))
}

/// `bf gate show NAME`: one gate and its snapshot.
pub fn show(cx: &mut Cx, name: &str) -> R<(GateRow, Vec<super::snapshot::Snap>)> {
    let g = gather_log(cx)?;
    let Some(row) = rows(&g).into_iter().find(|r| r.name == name) else {
        return Err(from_key("flowcmd.gate.unknown", &[("name", name)]));
    };
    let snap = last_snapshot(&g.log, name);
    Ok((row, snap))
}

fn last_snapshot(log: &Decoded, name: &str) -> Vec<super::snapshot::Snap> {
    log.opened
        .iter()
        .rev()
        .find(|o| o.gate == name)
        .map(|o| o.snapshot.clone())
        .unwrap_or_default()
}

/// The words `bf gate show` prints.
pub fn show_text(r: &GateRow, data: &std::path::Path) -> String {
    let mut lines = vec![
        row_text(r),
        t(
            "flowcmd.gate.show.promises",
            &[("count", &r.promises.to_string())],
        ),
    ];
    if let Some(s) = &r.said {
        lines.extend(said::lines(s));
    }
    if let Some(d) = &r.outdated {
        lines.push(said::outdated_line(&r.name, d));
    }
    lines.push(match &r.url {
        Some(url) => t("flowcmd.gate.show.page", &[("url", url)]),
        None => t("flowcmd.gate.show.no_page", &[("name", &r.name)]),
    });
    lines.push(t(
        "flowcmd.gate.show.data",
        &[("path", &data.display().to_string())],
    ));
    lines.join("\n")
}

/// The folder of the page data of a gate, for `show`.
pub fn data_path(p: &Project, name: &str) -> PathBuf {
    data_dir(p).join(format!("{}.json", page_name(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_between_two_folders_names_no_root() {
        let way = way_to(Path::new("/w/i/data"), Path::new("/w/i/records/x/a.png"));
        assert_eq!(way, Path::new("../records/x/a.png"));
    }

    #[test]
    fn names_that_differ_only_in_case_or_signs_are_alike() {
        assert_eq!(alike("Plan.2"), alike("plan-2"));
        assert_ne!(alike("plan"), alike("plan-2"));
    }
}
