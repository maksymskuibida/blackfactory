//! `bf gate open`, `bf gate list` and `bf gate show` of the one flow.
//!
//! Opening a gate takes the snapshot of the promises, asks the deciding function whether a gate of that kind
//! may open, writes the page data beside the records and records `gate.opened`. The function says every "no";
//! this module adds no rule. A plain input error (a bad name, a record that does not parse) names the place.

use super::built;
use super::events::{
    content_json, gate_kind_name, gate_kind_of, gate_opened, list_shown, page_name, Built, Decoded,
    CHECKS, GATE_OPENED, LIST_SHOWN, PAGE_HASH, REMOVED, REPORT, VERIFY_RECORDED,
};
use super::final_facts::{self, FINAL};
use super::gather::{
    append, data_dir, gather_at, gather_log, parse_records, parse_refusal, read_records, Gathered,
    Want,
};
use super::kept_page::{self, APPROVED_PAGE};
use super::kept_rounds::{self, VERSIONS};
use super::listing::shown_of;
use super::on_commit::{jobs_section, may_open, JobsOn};
use super::openlist::{lists, removed_with_words, Lists, CHANGE_PREFIX};
use super::pagedata::{
    built_name, group_of, render, render_json, set_apart, slug, which_json, Entry, Folded,
    GateData, Section, WHICH,
};
use super::said::{self, Said};
use super::snapshot::{also, also_json, take, Snap};
use super::word::press::{self, PRESS};
use super::yes;
use crate::facts::security;
use crate::flow::decide::{decide, Act, Ev, GateKind, NoWhy, Outdated, Standing};
use crate::flow::page::Page;
use crate::log::kinds::flow::FINDINGS;
use crate::refusal::{from_key, R};
use crate::standing::glossary::{self, Glossary};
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
/// The field of the page data with the fingerprint of each promise. The page tool keeps them with an article, and knows by them which text a fix came from.
const PRINTS: &str = "fingerprints";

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
    /// What there is to say of the trunk and the verified commit, the jobs whose work it does not hold, and the reminder of
    /// the security pass.
    pub about: Vec<String>,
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

/// `open_at`, with who knows the jobs of the intent.
pub fn open_with(
    cx: &mut Cx,
    name: &str,
    kind: &str,
    files: Option<&[PathBuf]>,
    dirs: &[String],
    jobs: Option<JobsOn>,
) -> R<OpenedGate> {
    if !name_ok(name) {
        return Err(from_key("flowcmd.gate.name", &[("name", name)]));
    }
    let Some(gate_kind) = gate_kind_of(kind) else {
        return Err(from_key("flowcmd.gate.kind", &[("kind", kind)]));
    };
    refuse_half_moved(cx, name)?;
    let is_final = gate_kind == GateKind::Final;
    if is_final && files.is_some() {
        return Err(from_key("flowcmd.gate.final_files", &[("name", name)]));
    }
    // Every record counts for the decision and for the list, also when the page shows only some of them.
    let g = gather_at(cx, None, Want { content: is_final }, dirs)?;
    refuse_alike(&g, name)?;
    if is_final {
        names_checks(&g, &cx.log_lines()?)?;
    }
    let of = (name, kind);
    let about = may_open(cx.project(), &g, of, gate_kind, dirs, jobs)?;
    let mut g = g;
    if super::word::later::note_no(cx, &g, name)? {
        g = gather_at(cx, None, Want { content: is_final }, dirs)?;
    }
    let mut standing = decide(&g.input());
    // The lines without a seal join the list after the function ran.
    crate::standing::own::join(cx, &mut g, &mut standing)?;
    let mut lists = lists(&g, &standing);
    let (records, mut pages) = match files {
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
    let (of_checks, seals) = checks_of(cx, &standing, is_final.then_some(dirs))?;
    let mut of_checks = Some(of_checks);
    let (mut caution, mut folded, mut extra) = match is_final {
        true => final_sections(cx, &g, &standing, dirs, of_checks.take())?,
        false => Default::default(),
    };
    folded.extend(about.page);
    lists.open.extend(skipped_lines(cx.project()));
    let mut names = glossary::of_gate(cx, &g, &standing, &lists, (name, gate_kind), &pages)?;
    // An id that stands twice in the records is refused.
    let mut used = ids_of_records(&pages)?;
    extra.extend(of_checks);
    caution = after_a_word(&g, name, caution);
    caution = [&about.trunk[..], &[caution]]
        .concat()
        .join("\n")
        .trim()
        .to_string();
    let (caution, reminder, findings) = with_security(cx, &g, is_final.then_some(dirs), caution)?;
    let top: Vec<String> = caution.lines().map(str::to_string).collect();
    extra.splice(0..0, jobs_section(&about.jobs));
    let removed = removed_with_words(&g, &standing);
    let of_page = (&snapshot[..], &removed[..]);
    let closes = yes::Closes::of(cx.project(), &lists, &standing, of_page);
    let open_note = open_list(&closes, &mut used, &names, &mut lists);
    for s in &mut extra {
        set_apart(&mut used, "row", &mut s.entries);
    }
    set_apart(&mut used, "note", &mut lists.notes);
    let rows = extra.iter().flat_map(|s| &s.entries);
    for e in rows.chain(&lists.open).chain(&lists.notes) {
        names.add_row(e);
    }
    let promises: BTreeSet<String> = snapshot.iter().map(|s| s.id.clone()).collect();
    let (page, caution) = own_page(cx.project(), name, round, caution);
    let data = GateData {
        caution: &caution,
        folded: &folded,
        name,
        page: &page,
        kind,
        round,
        records: &records,
        open: &lists.open,
        open_note: &open_note,
        notes: &lists.notes,
        promises: &promises,
        extra: &extra,
    };
    let facts = match is_final {
        true => {
            // The article shows the words in the open and the names under them.
            let in_words = |line: String| {
                let found = folded.iter().find(|f| f.full == line);
                found.map_or(line, |f| f.words.clone())
            };
            let top = top.into_iter().map(in_words);
            let top: Vec<String> = top.chain(about.jobs.clone()).collect();
            let mut facts = final_facts::of(cx, &g, &standing, &top, &extra)?;
            facts[WHICH] = which_json(&folded);
            Some(facts)
        }
        false => None,
    };
    let of_log = (&g.log, facts, &removed[..], &snapshot[..]);
    let (data_md, data_json, json_form, press, no_page) =
        write_data(cx.project(), &data, &mut pages, names, of_log)?;
    let changes: Vec<_> = standing.open_changes.iter().map(shown_of).collect();
    let mut payload = gate_opened(
        name,
        gate_kind,
        &snapshot,
        &lists.shown,
        &changes,
        &util::sha256_hex(json_form.as_bytes()),
    );
    add(
        &mut payload,
        [
            ("also", others),
            ("checks", seals),
            (PRESS, press::for_log(&press)),
            ("without_text", json!(lists.without_text)),
            (REMOVED, json!(removed)),
        ],
    );
    if is_final {
        add_content(cx, &mut payload, (&g, findings), dirs)?;
    }
    append(cx, lines_of(payload, &standing))?;
    let lines = [about.trunk, about.jobs, reminder, no_page];
    let about = to_say(lines, cx.project(), &extra);
    Ok(OpenedGate {
        name: name.to_string(),
        kind: gate_kind,
        round,
        promises: snapshot.len(),
        page,
        data_md,
        data_json,
        records: cx.project().records_dir(),
        about,
    })
}

/// What the opening says beside the page, and what the page lacks.
fn to_say(lines: [Vec<String>; 4], p: &Project, extra: &[Section]) -> Vec<String> {
    let lacks = super::final_page::built_warning(p, extra);
    lines.into_iter().flatten().chain(lacks).collect()
}

/// The open list as the page shows it: each row under an id of its own, and those that a yes does not answer marked as waiting for
/// the human. Gives the note above it.
fn open_list(
    closes: &yes::Closes,
    used: &mut BTreeSet<String>,
    names: &Glossary,
    lists: &mut Lists,
) -> String {
    // A promise that is gone stands on the page by its id too, so an entry of the same id gets another here.
    let entries = lists.open.iter().chain(&lists.notes);
    let shared = entries.filter(|e| names.is_shared(&e.id));
    used.extend(shared.map(|e| slug(&e.id)));
    let open = &mut lists.open;
    set_apart(used, "list", open);
    let note = closes.note(open);
    closes.mark(open);
    note
}

/// The lines that the opening writes. As a list does: a change that was shown and is gone is not covered by older words when it
/// returns.
fn lines_of(payload: Value, standing: &Standing) -> Vec<(String, Value)> {
    let mut lines = vec![(GATE_OPENED.to_string(), payload)];
    if !standing.shown_gone.is_empty() {
        let gone = list_shown(&standing.shown_gone, &[], &[]);
        lines.insert(0, (LIST_SHOWN.to_string(), gone));
    }
    lines
}

/// What the human approves with a final gate, so that a later merge can be compared with it, and where it stands, to be read again
/// when the human's word comes. `findings`: the ids of the security findings that its page could show.
fn add_content(
    cx: &Cx,
    payload: &mut Value,
    (g, findings): (&Gathered, Value),
    dirs: &[String],
) -> R<()> {
    payload[FINDINGS] = findings;
    payload["content"] = content_json(&g.content);
    payload["checkouts"] = said::checkouts_json(&places_of(cx.project(), dirs)?);
    Ok(())
}

fn add(payload: &mut Value, fields: [(&str, Value); 5]) {
    for (key, value) in fields {
        payload[key] = value;
    }
}

/// Refuses a gate of an intent to which an old run was not moved to the end: nobody held the new records against the
/// approved words, and this engine cannot.
pub(super) fn refuse_half_moved(cx: &mut Cx, name: &str) -> R<()> {
    let to = [cx.project().space(), cx.project().intent()].join("/");
    let runs = crate::standing::old_runs::half_moved(&cx.workspace_lines()?, &to);
    if runs.is_empty() {
        return Ok(());
    }
    // Without the log of the run the engine that can finish the move takes no command for it.
    let root = &cx.project().root;
    let gone = runs.iter().filter_map(|run| {
        let (space, intent) = run.split_once('/')?;
        let log = crate::project::runs::log_file(root, space, intent)?;
        // The first intent of an older project lies beside those of the workspace, so there only the log is named.
        let own = log.parent()?;
        let own = match own.parent()?.ends_with(intent) {
            true => own.parent()?,
            false => own,
        };
        let folder = own.strip_prefix(root).ok()?;
        (!log.is_file()).then(|| folder.to_string_lossy().into_owned())
    });
    let gone = gone.collect::<Vec<_>>().join(" ");
    let key = match gone.is_empty() {
        true => "flowcmd.gate.half_moved",
        false => "flowcmd.gate.half_moved_gone",
    };
    let places = [
        ("name", name),
        ("runs", &*runs.join(", ")),
        ("to", &*to),
        ("gone", &*gone),
    ];
    Err(from_key(key, &places))
}

/// Refuses the name of a gate that differs from another one only in case or signs.
fn refuse_alike(g: &Gathered, name: &str) -> R<()> {
    let mut names = g.log.opened.iter().map(|o| o.gate.as_str());
    match names.find(|o| *o != name && alike(o) == alike(name)) {
        Some(other) => {
            let places = [("name", name), ("other", other)];
            Err(from_key("flowcmd.gate.name_alike", &places))
        }
        None => Ok(()),
    }
}

/// The human's last word on this gate, in any round of it: where it stands, and why when it is a no.
fn last_word(events: &[Ev], name: &str) -> Option<(usize, Option<NoWhy>)> {
    let of_gate = |(at, e): (usize, &Ev)| {
        let Ev::Word {
            human: true, acts, ..
        } = e
        else {
            return None;
        };
        acts.iter().find_map(|a| match a {
            Act::TurnDown { gate, why } => (gate == name).then_some((at, Some(*why))),
            Act::ApproveGate { gate, .. } => (gate == name).then_some((at, None)),
            _ => None,
        })
    };
    events.iter().enumerate().rev().find_map(of_gate)
}

/// Why the yes that stands at this place did not count when it was recorded. None when it did.
fn not_counted(g: &Gathered, name: &str, at: usize) -> Option<Outdated> {
    let mut input = g.input();
    input.events = &g.log.events[..=at];
    let info = decide(&input).gates.into_iter().find(|i| i.name == name)?;
    if info.approved {
        return None;
    }
    // Without a reason of its own the word did not know the opening, the link or a no: only a sync puts such lines before it.
    let is_joined = |e: &Ev| matches!(e, Ev::Part { hides, .. } if !hides.is_empty());
    let joined = Outdated {
        elsewhere: input.events.iter().any(is_joined),
        ..Outdated::default()
    };
    info.outdated.or(Some(joined).filter(|d| d.elsewhere))
}

/// The line on a yes that did not count. Files that changed are the whole reason also when they were not committed or were
/// verified since.
fn not_counted_line(d: &Outdated) -> String {
    let of_files = Outdated {
        content: true,
        unclean: d.unclean,
        verification: d.verification,
        ..Outdated::default()
    };
    match *d == of_files {
        true => t("flowcmd.page.not_counted.files", &[]),
        false => t(
            "flowcmd.page.not_counted",
            &[("why", &said::outdated_words(d))],
        ),
    }
}

/// Refuses a final gate on a record that has receipts and names no check: an older engine wrote it.
fn names_checks(g: &Gathered, raw: &[Value]) -> R<()> {
    let Some(v) = decide(&g.input()).verification else {
        return Ok(());
    };
    let is_of = |e: &&Value| e["kind"] == VERIFY_RECORDED && e["n"].as_u64() == Some(v.n);
    let has = |i: &Value| i["receipts"].as_array().is_some_and(|r| !r.is_empty());
    let is_older = |e: &Value| {
        let items = e["items"].as_array();
        e.get(CHECKS).is_none() && items.is_some_and(|i| i.iter().any(has))
    };
    match raw.iter().rfind(is_of).is_some_and(is_older) {
        true => Err(from_key(
            "checks.no.older_record",
            &[("n", &v.n.to_string())],
        )),
        false => Ok(()),
    }
}

/// The caution of a page, which says itself why the human's last word on the gate was no yes or did not count.
fn after_a_word(g: &Gathered, name: &str, caution: String) -> String {
    let line = match last_word(&g.log.events, name) {
        Some((_, Some(why))) => Some(t(&format!("flowcmd.page.turned_down.{}", why.word()), &[])),
        Some((at, None)) => not_counted(g, name, at).map(|d| not_counted_line(&d)),
        None => None,
    };
    match line {
        Some(line) => [line, caution].join("\n").trim().to_string(),
        None => caution,
    }
}

/// What the engine writes itself on a final page: the caution for its top, and its sections with the one on the checks
/// before what was built and the cleanup list.
fn final_sections(
    cx: &mut Cx,
    g: &Gathered,
    standing: &Standing,
    dirs: &[String],
    of_checks: Option<Section>,
) -> R<(String, Vec<Folded>, Vec<Section>)> {
    let (caution, folded, mut parts) = super::final_page::final_parts(cx, g, standing)?;
    let at = parts.len() - 2;
    parts.splice(at..at, of_checks);
    let places = places_of(cx.project(), dirs)?;
    let since = super::since::section(g, &cx.log_lines()?, &places)?;
    parts.splice(0..0, since);
    Ok((caution, folded, parts))
}

/// The caution with the line on the security pass, what to remind the session of and the ids of the findings that are open. It
/// stops nothing. `dirs`: the folders named for a final gate; any other gate says nothing of it.
fn with_security(
    cx: &mut Cx,
    g: &Gathered,
    dirs: Option<&[String]>,
    caution: String,
) -> R<(String, Vec<String>, Value)> {
    let Some(dirs) = dirs else {
        return Ok((caution, Vec::new(), Value::Null));
    };
    let (log, places) = (cx.log_lines()?, places_of(cx.project(), dirs)?);
    // Read before the line is made: one that comes meanwhile then counts as not shown.
    let open = security::findings(cx.project(), &log);
    let open = open.iter().map(|pass| pass.id.as_str()).collect();
    let said = security::said(cx, &log, &g.content, &places);
    let caution = [caution, said.lines()].join("\n");
    let reminder = said.reminder(dirs).into_iter().collect();
    Ok((caution.trim().to_string(), reminder, open))
}

/// The section on the checks, and the seals of the lines it shows. `dirs`: the folders named for a final gate.
fn checks_of(cx: &mut Cx, standing: &Standing, dirs: Option<&[String]>) -> R<(Section, Value)> {
    let raw = cx.log_lines()?;
    let checks = crate::state::checks::fold(&raw);
    let p = cx.project();
    let n = standing.verification.as_ref().map(|v| v.n);
    let places = places_of(p, dirs.unwrap_or(&[])).unwrap_or_default();
    let n = standing.under_way.or(n);
    let section = crate::verify::checks::section(p, &raw, &checks, &places, n);
    Ok((section, crate::verify::checks::seals_standing(&checks)))
}

/// The name of the page of this gate, and the caution with the line about the rounds that stand in another page.
fn own_page(p: &Project, gate: &str, round: u64, caution: String) -> (String, String) {
    let page = built_name(p.space(), p.intent(), gate);
    match earlier_rounds(p, gate, &page).filter(|_| round > 1) {
        Some(line) => (page, [caution, line].join("\n").trim().to_string()),
        None => (page, caution),
    }
}

/// Write the page data in both forms: the two files, the text of the second and what the buttons of the page send. That one holds what each id on the page
/// stands for, so the page can say it. The last part has the lines to say when an article of a round before cannot be named in it.
fn write_data(
    p: &Project,
    data: &GateData,
    pages: &mut [Page],
    names: Glossary,
    (log, facts, removed, snapshot): (&Decoded, Option<Value>, &[String], &[Snap]),
) -> R<(PathBuf, PathBuf, String, Value, Vec<String>)> {
    let md = render(data);
    let dir = data_dir(p);
    fs::create_dir_all(&dir)?;
    place_pictures(pages, &p.records_dir(), &dir);
    let mut json_form = render_json(data, pages);
    json_form["glossary"] = names.used_in(&json_form.to_string()).json();
    // The page of a result is not the next version of the page of a design that had its name.
    let is_final = |kind: GateKind| kind == GateKind::Final;
    let before = log.opened.iter().rfind(|o| o.gate == data.name);
    let is_alike = before.map(|o| is_final(o.kind)) == gate_kind_of(data.kind).map(is_final);
    let last_yes = log.last_yes.get(data.name).filter(|_| is_alike);
    let (approved, no_page) = kept_page::for_data(p, data.name, last_yes);
    if let Some(page) = approved {
        json_form[APPROVED_PAGE] = page;
    }
    let of_gate = log.rounds.iter().filter(|r| r.gate == data.name);
    kept_rounds::keep(p, data.name, of_gate)?;
    let of_result = data.kind == gate_kind_name(GateKind::Final);
    let (versions, other_text) = kept_rounds::for_data(p, data.name, of_result, &log.rounds);
    if !versions.is_empty() {
        json_form[VERSIONS] = Value::Array(versions);
    }
    if let Some(facts) = facts {
        json_form[FINAL] = facts;
    }
    if !removed.is_empty() {
        json_form[REMOVED] = removed_json(removed, data.open);
    }
    let prints = snapshot.iter().map(|s| (s.id.clone(), json!(s.fp)));
    json_form[PRINTS] = Value::Object(prints.collect());
    // The buttons of the page name its data, so they are made last.
    let of = (data.name, data.kind);
    let press = press::of_page(of, p.intent(), data.round, data.promises.len(), &json_form);
    json_form[PRESS] = press.clone();
    let json_form = serde_json::to_string_pretty(&json_form)?;
    let data_md = dir.join(format!("{}.md", page_name(data.name)));
    let data_json = data_path(p, data.name);
    util::atomic_write(&data_md, md.as_bytes())?;
    util::atomic_write(&data_json, json_form.as_bytes())?;
    let no_page = no_page.into_iter().chain(other_text).collect();
    Ok((data_md, data_json, json_form, press, no_page))
}

/// What the page tool demands of a page about the removed promises: each with the entry of the open list that says that it is gone.
fn removed_json(removed: &[String], open: &[Entry]) -> Value {
    let entry_of = |id: &String| {
        let filed = [CHANGE_PREFIX, id].concat();
        let is_own = |(name, text): &(String, String)| name == "id" && *text == filed;
        // The page gives an entry another id when a record holds an item with its own.
        let set_apart = open.iter().find(|e| e.parts.iter().any(is_own));
        let item = set_apart.map_or(filed.clone(), |e| e.id.clone());
        json!({"id": id, "item": item})
    };
    Value::Array(removed.iter().map(entry_of).collect())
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
    let first = [
        vec![match o.promises {
            1 => t("flowcmd.gate.opened.line.one", &places),
            _ => t("flowcmd.gate.opened.line", &places),
        }],
        o.about.clone(),
    ]
    .concat();
    [
        first.join("\n"),
        t("flowcmd.gate.opened.data", &[("path", &data)]),
        super::gather::records_line(&o.records),
        t(
            "flowcmd.gate.opened.next",
            &[
                ("name", &o.name),
                ("page", &o.page),
                ("path", &crate::remote::shown_dir(&o.data_json)),
                ("text", &crate::remote::shown_dir(&o.data_md)),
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
    /// The article that the link leads to, when it was linked with `--built`.
    pub built: Option<Built>,
    /// The hash of the article that it was approved on.
    pub approved_on: Option<String>,
    pub promises: usize,
    /// The human's word for the gate as it was opened last.
    pub said: Option<Said>,
    /// The word came, and the gate does not count as approved.
    pub outdated: Option<Outdated>,
    /// The human's last word on it is a no, and why.
    pub turned_down: Option<NoWhy>,
    /// The human approved all it asked on a later page.
    pub answered_later: bool,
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
                built: g
                    .log
                    .built
                    .get(&info.name)
                    .filter(|_| info.page_linked)
                    .cloned(),
                approved_on: g
                    .log
                    .approved_on
                    .get(&info.name)
                    .filter(|_| info.approved)
                    .cloned(),
                promises: last,
                said: g
                    .log
                    .said
                    .get(&info.name)
                    .filter(|_| info.approved || info.outdated.is_some())
                    .cloned(),
                outdated: info.outdated.clone(),
                turned_down: info.turned_down,
                answered_later: info.answered_later,
            }
        })
        .collect()
}

fn state_key(r: &GateRow) -> &'static str {
    if r.approved {
        "approved"
    } else if r.outdated.is_some() {
        "outdated"
    } else if r.answered_later {
        "answered_later"
    } else if r.turned_down.is_some() {
        "turned_down"
    } else if r.page_linked {
        "waiting_word"
    } else {
        "waiting_page"
    }
}

/// The key of the words for the state. A no says what it was.
fn state_text_key(r: &GateRow) -> String {
    let key = format!("flowcmd.gate.state.{}", state_key(r));
    match r.turned_down.filter(|_| state_key(r) == "turned_down") {
        Some(why) => format!("{key}.{}", why.word()),
        None => key,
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
    if let Some(b) = &r.built {
        row[PAGE_HASH] = json!(b.page_hash);
        row[REPORT] = json!(b.has_report);
    }
    if let Some(hash) = &r.approved_on {
        row["approved_page_hash"] = json!(hash);
    }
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
            ("state", &t(&state_text_key(r), &[])),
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
        match r.promises {
            1 => t("flowcmd.gate.show.promises.one", &[]),
            n => t("flowcmd.gate.show.promises", &[("count", &n.to_string())]),
        },
    ];
    if let Some(s) = &r.said {
        lines.extend(said::lines(s));
    }
    if let Some(d) = &r.outdated {
        lines.push(said::outdated_line(&r.name, d));
    }
    lines.push(match &r.url {
        Some(url) if url == super::in_chat::IN_CHAT => t("flowcmd.gate.show.chat", &[]),
        Some(url) => t("flowcmd.gate.show.page", &[("url", url)]),
        None => t("flowcmd.gate.show.no_page", &[("name", &r.name)]),
    });
    match (&r.built, &r.url) {
        (Some(b), _) => {
            lines.push(built::checked_line(&b.page_hash));
            lines.push(built::report_line(b.has_report));
        }
        (None, Some(url)) if url != super::in_chat::IN_CHAT => {
            lines.push(t("flowcmd.gate.show.not_checked", &[]));
        }
        _ => {}
    }
    if let Some(hash) = &r.approved_on {
        let start = hash.get(..8).unwrap_or(hash);
        lines.push(t("flowcmd.gate.show.approved_on", &[("hash", start)]));
    }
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
