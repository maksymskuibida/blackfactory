//! The workspace, space and rules page kinds (component: view workspace, S-1, S-3, S-4, D-32, D-33, D-47).
//! The workspace page is built from the data of `bf waiting` (`waits::list`), the space page from the
//! registry, the policy, the costs and the space's files, and the rules page from the rules ledger.
//! Every label is a key of the strings file `pages.toml` (D-62); no text is held here.

use super::index::when;
use super::intent as vi;
use super::shared::{base, fact, text};
use crate::decisions::audit::{rows as audit_rows, Scope};
use crate::events::{self, State as EvState};
use crate::intents::{Registry, State as IState};
use crate::refusal::{from_key, R};
use crate::rules::{self, St};
use crate::spacefiles::{self, edit, layers};
use crate::store::Project;
use crate::strings::t;
use crate::summary;
use crate::waits::{self, Entry, Kind};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The page kinds this module builds.
pub const KINDS: &[&str] = &["workspace", "space", "rules"];

/// Whether `kind` is one of the page kinds of this module.
pub fn handles(kind: &str) -> bool {
    KINDS.contains(&kind)
}

/// The data of a workspace, space or rules page.
pub fn build(p: &Project, kind: &str, arg: Option<&str>) -> R<Value> {
    match kind {
        "workspace" => workspace_page(p),
        "space" => space_page(p, &space_arg(p, arg)?),
        "rules" => rules_page(p, &space_arg(p, arg)?),
        _ => Err(crate::cli::not_built(kind)),
    }
}

fn space_arg(p: &Project, arg: Option<&str>) -> R<String> {
    let name = arg
        .map(str::to_string)
        .unwrap_or_else(|| p.space().to_string());
    if !Registry::load(p)?.spaces.contains_key(&name) {
        return Err(from_key("cli.spaces.unknown", &[("name", &name)]));
    }
    Ok(name)
}

// ---- small helpers ----

fn tag_text(text: &str, tone: &str) -> Option<Value> {
    (!text.is_empty()).then(|| json!({"text": text, "tone": tone}))
}

fn tag(key: &str, tone: &str) -> Option<Value> {
    tag_text(&t(key, &[]), tone)
}

fn tags(list: Vec<Option<Value>>) -> Vec<Value> {
    list.into_iter().flatten().collect()
}

fn section(id: &str, key: &str, open: bool, rows: Vec<Value>) -> Value {
    let hint = t(&format!("{key}.hint"), &[]);
    let mut s =
        json!({"id": id, "title": t(&format!("{key}.title"), &[]), "open": open, "rows": rows});
    if !hint.is_empty() {
        s["hint"] = json!(hint);
    }
    s
}

fn with_href(mut row: Value, href: &Option<String>) -> Value {
    if let Some(h) = href {
        row["href"] = json!(h);
    }
    row
}

fn money_text(spend: f64, unknown: u64, cap: f64, unit: &str) -> String {
    let amount = if unit.eq_ignore_ascii_case("tokens") {
        format!("{spend:.0}")
    } else {
        format!("{spend:.2}")
    };
    let word = t("page.cost.unknown", &[]);
    let count = unknown.to_string();
    if cap > 0.0 {
        let c = if unit.eq_ignore_ascii_case("tokens") {
            format!("{cap:.0}")
        } else {
            format!("{cap:.2}")
        };
        if unknown > 0 {
            return t(
                "page.money.spend_cap_plus_unknown",
                &[
                    ("spend", &amount),
                    ("cap", &c),
                    ("unit", unit),
                    ("count", &count),
                    ("unknown", &word),
                ],
            );
        }
        return t(
            "page.money.spend_cap",
            &[("spend", &amount), ("cap", &c), ("unit", unit)],
        );
    }
    if unknown > 0 {
        return t(
            "page.money.plus_unknown",
            &[
                ("spend", &amount),
                ("unit", unit),
                ("count", &count),
                ("unknown", &word),
            ],
        );
    }
    t("page.money.spend", &[("spend", &amount), ("unit", unit)])
}

/// What the sealed summary says of one intent.
struct Facts {
    state: IState,
    merged: bool,
    spend: Option<f64>,
    unknown: u64,
}

fn facts_of(p: &Project, space: &str, name: &str) -> Facts {
    match summary::read_state(p, space, name) {
        Ok(s) => Facts {
            state: s.state(),
            merged: s.merged,
            spend: s.spend,
            unknown: s.unknown,
        },
        Err(_) => Facts {
            state: IState::Design,
            merged: false,
            spend: None,
            unknown: 0,
        },
    }
}

fn state_tag(state: IState) -> Option<Value> {
    let tone = if state == IState::Complete {
        "ok"
    } else {
        "info"
    };
    tag(&format!("page.intent.state.{}", state.word()), tone)
}

/// The recorded links of the pages of the intents, read from each intent's log once.
struct Links<'a> {
    p: &'a Project,
    cache: BTreeMap<(String, String), BTreeMap<String, String>>,
}

impl<'a> Links<'a> {
    fn new(p: &'a Project) -> Self {
        Links {
            p,
            cache: BTreeMap::new(),
        }
    }

    fn pages(&mut self, space: &str, intent: &str) -> &BTreeMap<String, String> {
        let p = self.p;
        self.cache
            .entry((space.to_string(), intent.to_string()))
            .or_insert_with(|| {
                p.clone()
                    .with_intent(space, intent)
                    .ok()
                    .and_then(|q| events::replay(&q).ok())
                    .map(|st: EvState| {
                        st.pages
                            .iter()
                            .map(|(n, (u, _))| (n.clone(), u.clone()))
                            .collect()
                    })
                    .unwrap_or_default()
            })
    }

    fn of_intent(&mut self, space: &str, intent: &str, name: &str) -> Option<String> {
        self.pages(space, intent).get(name).cloned()
    }

    /// A page of a space, recorded by any intent of it.
    fn of_space(&mut self, reg: &Registry, space: &str, names: &[String]) -> Option<String> {
        for (i, _) in reg.of_space(space) {
            for n in names {
                if let Some(u) = self.of_intent(space, &i, n) {
                    return Some(u);
                }
            }
        }
        None
    }

    fn space_page(&mut self, reg: &Registry, space: &str) -> Option<String> {
        self.of_space(reg, space, &[format!("space-{space}"), "space".to_string()])
    }

    fn rules_page(&mut self, reg: &Registry, space: &str) -> Option<String> {
        self.of_space(reg, space, &[format!("rules-{space}"), "rules".to_string()])
    }
}

fn is_hold(e: &Entry) -> bool {
    matches!(e.kind, Kind::Policy | Kind::BudgetCap)
}

fn entry_row(e: &Entry, links: &mut Links) -> Value {
    let name = vi::fallback_name(e);
    let href = if e.link.is_empty() {
        links.of_intent(&e.space, &e.intent, &name)
    } else {
        Some(e.link.clone())
    };
    let thing = if e.thing.is_empty() {
        e.kind.name().to_string()
    } else {
        e.thing.clone()
    };
    let mut body = Vec::new();
    if e.fields["decides_merge"] == true {
        body.push(text(&t("page.waits.note.decides_merge", &[])));
    }
    if let Some(r) = e.fields["reason"].as_str().filter(|r| !r.is_empty()) {
        body.push(text(r));
    }
    if href.is_none() {
        body.push(text(&t(
            "page.workspace.waiting.no_link",
            &[("page", &name)],
        )));
    }
    let row = json!({
        "id": format!("{}/{}:{}", e.space, e.intent, thing),
        "title": e.sentence(),
        "meta": when(&e.since),
        "needs_you": true,
        "tags": tags(vec![tag(&e.kind.page_word_key(), "wait")]),
        "body": body,
    });
    with_href(row, &href)
}

fn hold_row(h: &waits::Hold, reg: &Registry, links: &mut Links) -> Value {
    let space_href = links.space_page(reg, &h.space);
    let mut lines = Vec::new();
    let mut refs = Vec::new();
    for (name, state) in &h.intents {
        let word = t(&format!("page.intent.state.{state}"), &[]);
        lines.push(t(
            "page.waits.hold.line",
            &[("intent", name), ("state", &word)],
        ));
        refs.push(json!({"label": name, "tip": word,
            "target": links.of_intent(&h.space, name, "index")}));
    }
    let mut body = Vec::new();
    match h.kind {
        Kind::BudgetCap if h.variant == "unknown" => body.push(text(&t(
            "page.waits.hold.unknown",
            &[
                ("unknown", &h.unknown.to_string()),
                ("limit", &h.limit.to_string()),
            ],
        ))),
        Kind::BudgetCap => body.push(text(&t(
            "page.waits.hold.spend",
            &[
                ("spend", &format!("{:.2}", h.spend.unwrap_or(0.0))),
                ("cap", &format!("{:.2}", h.cap)),
                ("unit", &h.unit),
            ],
        ))),
        _ => {
            body.push(text(&t("page.waits.hold.diff", &[("space", &h.space)])));
            refs.push(json!({"label": t("page.waits.hold.diff_label", &[]), "target": space_href}));
        }
    }
    body.push(json!({"type": "list", "items": lines}));
    let row = json!({
        "id": h.space,
        "title": h.sentence(),
        "needs_you": true,
        "tags": tags(vec![tag(&h.kind.page_word_key(), "wait")]),
        "body": body,
        "refs": refs,
        "refs_label": t("page.waits.hold.intents", &[]),
    });
    with_href(row, &space_href)
}

// ---- the workspace page (S-1) ----

fn workspace_page(p: &Project) -> R<Value> {
    let w = waits::list(p)?;
    let reg = Registry::load(p)?;
    let mut links = Links::new(p);
    let proposals: usize = w
        .proposals
        .iter()
        .map(|x| x["count"].as_u64().unwrap_or(0) as usize)
        .sum();
    // Per intent: its facts and whether the list holds an entry for it.
    let waiting_set: BTreeSet<(String, String)> = w
        .entries
        .iter()
        .map(|e| (e.space.clone(), e.intent.clone()))
        .collect();
    let mut per: BTreeMap<(String, String), Facts> = BTreeMap::new();
    for (space, name) in reg.intents.keys() {
        per.insert((space.clone(), name.clone()), facts_of(p, space, name));
    }
    let building = reg
        .intents
        .iter()
        .filter(|(k, i)| !i.archived && per[*k].state == IState::Building)
        .count();
    let spaces_n = reg.spaces.values().filter(|s| !s.archived).count();

    let (status_text, tone) = if !w.entries.is_empty() {
        (
            t(
                "page.workspace.status.waits",
                &[("count", &w.entries.len().to_string())],
            ),
            "wait",
        )
    } else if !w.proposals.is_empty() {
        (t("page.workspace.status.proposals", &[]), "info")
    } else if !w.space_changes.is_empty() {
        (t("page.workspace.status.space_changes", &[]), "info")
    } else {
        (t("page.workspace.status.clear", &[]), "ok")
    };
    let mut v = base(
        p,
        "workspace",
        "workspace",
        vec![p.config.project.clone()],
        (&status_text, tone),
        &t("page.workspace.title", &[]),
        &t("page.workspace.lede", &[]),
        vec![
            fact(&t("page.workspace.fact.waiting", &[]), w.entries.len(), ""),
            fact(
                &t("page.workspace.fact.intents_waiting", &[]),
                w.intents_waiting(),
                "",
            ),
            fact(&t("page.workspace.fact.proposals", &[]), proposals, ""),
            fact(&t("page.workspace.fact.building", &[]), building, ""),
            fact(&t("page.workspace.fact.spaces", &[]), spaces_n, ""),
        ],
    );
    let built = v["built_at"].as_str().unwrap_or("").to_string();
    v["page"]["as_of"] = json!(t("page.as_of", &[("time", &when(&built))]));

    // Section 1: what waits. A hold is one row for its space, first among the rows of the space.
    let mut spaces_with: BTreeSet<String> = w.entries.iter().map(|e| e.space.clone()).collect();
    spaces_with.extend(w.holds.iter().map(|h| h.space.clone()));
    let mut rows: Vec<Value> = Vec::new();
    for space in &spaces_with {
        for h in w.holds.iter().filter(|h| &h.space == space) {
            rows.push(hold_row(h, &reg, &mut links));
        }
        let mut mine: Vec<&Entry> = w
            .entries
            .iter()
            .filter(|e| &e.space == space && !is_hold(e))
            .collect();
        mine.sort_by(|a, b| {
            (&a.intent, a.since.is_empty(), &a.since).cmp(&(
                &b.intent,
                b.since.is_empty(),
                &b.since,
            ))
        });
        for e in mine {
            rows.push(entry_row(e, &mut links));
        }
    }
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    for r in rows.iter_mut() {
        let id = r["id"].as_str().unwrap_or("").to_string();
        let n = seen.entry(id.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            r["id"] = json!(format!("{id}#{n}"));
        }
    }
    if rows.is_empty() {
        rows.push(
            json!({"id": "none", "title": t("page.workspace.waiting.none", &[]), "body": []}),
        );
    }
    let mut sections = vec![section("waiting", "page.workspace.waiting", true, rows)];

    // Section 2 and the changes of a space's files: information, no part of the filter.
    if !w.proposals.is_empty() {
        let rows = w
            .proposals
            .iter()
            .map(|x| {
                let space = x["space"].as_str().unwrap_or("");
                let href = x["link"].as_str().filter(|l| !l.is_empty()).map(String::from);
                with_href(
                    json!({"id": space,
                        "title": t("page.workspace.proposals.row", &[("space", space), ("count", &x["count"].to_string())]),
                        "tags": tags(vec![tag("page.rules.tag.proposed", "info")]), "body": []}),
                    &href,
                )
            })
            .collect();
        sections.push(section("proposals", "page.workspace.proposals", true, rows));
    }
    if !w.space_changes.is_empty() {
        let rows = w
            .space_changes
            .iter()
            .map(|x| {
                let space = x["space"].as_str().unwrap_or("");
                let href = x["link"].as_str().filter(|l| !l.is_empty()).map(String::from);
                with_href(
                    json!({"id": space,
                        "title": t("page.workspace.space_changes.row", &[("space", space), ("files", &x["files"].to_string())]),
                        "meta": when(x["since"].as_str().unwrap_or("")),
                        "tags": tags(vec![tag("page.space.tag.change_waits", "info")]),
                        "body": [text(&t("page.workspace.space_changes.listed", &[("time", &when(x["since"].as_str().unwrap_or("")))]))]}),
                    &href,
                )
            })
            .collect();
        sections.push(section(
            "space_changes",
            "page.workspace.space_changes",
            true,
            rows,
        ));
    }

    // Section 3: the spaces.
    let mut space_rows = Vec::new();
    for space in reg
        .spaces
        .iter()
        .filter(|(_, i)| !i.archived)
        .map(|(s, _)| s)
    {
        let mine: Vec<&(String, String)> = per.keys().filter(|(s, _)| s == space).collect();
        let count = |st: IState| {
            mine.iter()
                .filter(|k| {
                    !reg.intent(&k.0, &k.1).is_some_and(|i| i.archived) && per[**k].state == st
                })
                .count()
        };
        let m = money(p, &reg, space, &per);
        let held = w
            .holds
            .iter()
            .any(|h| &h.space == space && h.kind == Kind::BudgetCap);
        let policy_waits = w
            .holds
            .iter()
            .any(|h| &h.space == space && h.kind == Kind::Policy);
        let counts = t(
            "page.workspace.spaces.counts",
            &[
                ("design", &count(IState::Design).to_string()),
                ("building", &count(IState::Building).to_string()),
                ("complete", &count(IState::Complete).to_string()),
            ],
        );
        let href = links.space_page(&reg, space);
        space_rows.push(with_href(
            json!({"id": space, "title": space, "meta": money_text(m.spend, m.unknown, m.cap, &m.unit),
                "tags": tags(vec![
                    if policy_waits { tag("page.space.tag.policy_waits", "wait") } else { None },
                    if held { tag("page.space.tag.stopped", "wait") } else { None },
                    if reg.change_waits.contains(space) { tag("page.space.tag.change_waits", "info") } else { None },
                ]),
                "body": [text(&counts)]}),
            &href,
        ));
    }
    sections.push(section("spaces", "page.workspace.spaces", true, space_rows));

    // Section 4: the intents that are not archived, by space; then the folded archive.
    let mut intent_rows = Vec::new();
    let mut archived_rows = Vec::new();
    for ((space, name), info) in &reg.intents {
        let f = &per[&(space.clone(), name.clone())];
        let href = links.of_intent(space, name, "index");
        let id = format!("{space}/{name}");
        if info.archived {
            archived_rows.push(with_href(
                json!({"id": id, "title": name,
                    "tags": tags(vec![state_tag(f.state), tag("page.intent.state.archived", "none")]), "body": []}),
                &href,
            ));
            continue;
        }
        intent_rows.push(with_href(
            json!({"id": id, "title": name,
                "tags": tags(vec![
                    state_tag(f.state),
                    if f.merged { tag("page.intent.merged", "ok") } else { None },
                    if waiting_set.contains(&(space.clone(), name.clone())) { tag("page.intent.waits", "wait") } else { None },
                ]), "body": []}),
            &href,
        ));
    }
    sections.push(section(
        "intents",
        "page.workspace.intents",
        true,
        intent_rows,
    ));
    for space in reg
        .spaces
        .iter()
        .filter(|(_, i)| i.archived)
        .map(|(s, _)| s)
    {
        archived_rows.push(json!({"id": space, "title": space,
            "tags": tags(vec![tag("page.space.status.archived", "none")]), "body": []}));
    }
    if !archived_rows.is_empty() {
        sections.push(section(
            "archived",
            "page.workspace.archived",
            false,
            archived_rows,
        ));
    }
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": t("page.workspace.answer", &[])});
    Ok(v)
}

/// The spend and the cap of a space from the summaries of its intents and the workspace log.
struct Money {
    spend: f64,
    unknown: u64,
    cap: f64,
    unit: String,
    limit: u32,
}

fn money(
    p: &Project,
    reg: &Registry,
    space: &str,
    per: &BTreeMap<(String, String), Facts>,
) -> Money {
    let b = crate::cost::budget_of(p, space);
    let (wc, wu) = crate::cost::workspace_totals(p, space);
    let mut spend = wc;
    let mut unknown = wu;
    for (s, i) in reg.intents.keys() {
        if s == space {
            if let Some(f) = per.get(&(s.clone(), i.clone())) {
                spend += f.spend.unwrap_or(0.0);
                unknown += f.unknown;
            }
        }
    }
    Money {
        spend,
        unknown,
        cap: b.cap,
        unit: b.unit,
        limit: b.unknown_limit,
    }
}

// ---- the space page (S-3) ----

fn project_at(p: &Project, reg: &Registry, space: &str) -> Project {
    for (n, _) in reg.of_space(space) {
        if let Ok(mut q) = p.clone().with_intent(space, &n) {
            if q.reload_policy().is_ok() {
                return q;
            }
        }
    }
    p.clone()
}

fn workspace_events(p: &Project) -> Vec<Value> {
    events::load_workspace_log(p)
        .map(|l| l.events)
        .unwrap_or_default()
}

fn policy_day(p: &Project, reg: &Registry, space: &str, ws: &[Value]) -> Option<String> {
    let mut best: Option<String> = None;
    let mut take = |at: &str| {
        if best.as_deref().is_none_or(|b| at > b) {
            best = Some(at.to_string());
        }
    };
    for e in ws {
        if e["space"] == space
            && (e["kind"] == "policy.accepted"
                || (e["kind"] == "space.created" && e["policy"].is_string()))
        {
            take(e["at"].as_str().unwrap_or(""));
        }
    }
    for (n, _) in reg.of_space(space) {
        if let Ok(q) = p.clone().with_intent(space, &n) {
            if let Ok(l) = events::load_log(&q) {
                for e in l.events.iter().filter(|e| e["kind"] == "policy.accept") {
                    take(e["at"].as_str().unwrap_or(""));
                }
            }
        }
    }
    best.filter(|b| !b.is_empty())
        .map(|b| b.chars().take(10).collect())
}

/// The intents of a space that build, as a line from `key` and a list of their names, or the line that
/// none builds.
fn building_blocks(names: &[String], key: &str) -> Vec<Value> {
    if names.is_empty() {
        vec![text(&t("page.space.policy.building_none", &[]))]
    } else {
        vec![text(&t(key, &[])), json!({"type": "list", "items": names})]
    }
}

fn put_back_row(r: &Value) -> Value {
    let word = r["word"].as_str().unwrap_or("changed");
    let found = r["found"].as_str().unwrap_or("");
    let n = r["n"].as_u64().unwrap_or(0).to_string();
    let mut body =
        vec![json!({"type": "code", "text": t("page.put_back.show_hint", &[("n", &n)])})];
    if !found.is_empty() {
        body.push(text(&t(&format!("page.put_back.found.{found}"), &[])));
    }
    if r["cut"] == true {
        body.push(text(&t(
            "page.put_back.text_cut",
            &[("size", &r["size"].as_u64().unwrap_or(0).to_string())],
        )));
    } else if r["removed"] == true {
        body.push(text(&t("page.put_back.text_removed", &[])));
    }
    json!({"id": r["path"].as_str().unwrap_or(""), "title": r["path"].as_str().unwrap_or(""),
        "meta": when(r["at"].as_str().unwrap_or("")),
        "tags": tags(vec![tag(&format!("page.put_back.kind.{word}"), "wait")]),
        "body": body})
}

fn space_page(p: &Project, space: &str) -> R<Value> {
    let reg = Registry::load(p)?;
    let w = waits::list(p)?;
    let mut links = Links::new(p);
    let ws = workspace_events(p);
    let archived = reg.spaces.get(space).is_some_and(|s| s.archived);
    let mut per: BTreeMap<(String, String), Facts> = BTreeMap::new();
    for (s, n) in reg.intents.keys().filter(|(s, _)| s == space) {
        per.insert((s.clone(), n.clone()), facts_of(p, s, n));
    }
    let m = money(p, &reg, space, &per);
    let stop = waits::cap_rule(m.cap, m.limit as u64, &m.unit, m.spend, m.unknown);
    let q = project_at(p, &reg, space);
    let policy_waits = w
        .holds
        .iter()
        .any(|h| h.space == space && h.kind == Kind::Policy)
        || crate::policy::space::report(p, space).is_ok_and(|r| r.changed());
    let mine: Vec<&Entry> = w.entries.iter().filter(|e| e.space == space).collect();
    let waiting_set: BTreeSet<&str> = mine.iter().map(|e| e.intent.as_str()).collect();
    let change = w.space_changes.iter().find(|c| c["space"] == space);
    let building = edit::building_intents(p, space);
    let count = |st: IState| {
        per.iter()
            .filter(|(k, f)| !reg.intent(&k.0, &k.1).is_some_and(|i| i.archived) && f.state == st)
            .count()
    };

    let (status_text, tone) = if archived {
        (t("page.space.status.archived", &[]), "info")
    } else if stop.as_ref().is_some_and(|s| s.variant.is_empty()) {
        (t("page.space.status.stopped", &[]), "wait")
    } else if stop.is_some() {
        (t("page.space.status.held_unknown", &[]), "wait")
    } else if policy_waits {
        (t("page.space.status.policy", &[]), "wait")
    } else if !mine.is_empty() {
        (
            t(
                "page.space.status.waits",
                &[("count", &mine.len().to_string())],
            ),
            "wait",
        )
    } else if change.is_some() {
        (t("page.space.status.change_waits", &[]), "info")
    } else {
        (t("page.space.status.ok", &[]), "ok")
    };
    let mut v = base(
        p,
        "space",
        &format!("space-{space}"),
        vec![t("page.crumb.workspace", &[]), space.to_string()],
        (&status_text, tone),
        &t("page.space.title", &[("space", space)]),
        &t("page.space.lede", &[]),
        vec![
            fact(&t("page.space.fact.design", &[]), count(IState::Design), ""),
            fact(
                &t("page.space.fact.building", &[]),
                count(IState::Building),
                "",
            ),
            fact(
                &t("page.space.fact.complete", &[]),
                count(IState::Complete),
                "",
            ),
            fact(
                &t("page.space.fact.cap", &[]),
                if m.cap > 0.0 {
                    money_text(m.cap, 0, 0.0, &m.unit)
                } else {
                    t("page.money.no_cap", &[])
                },
                "",
            ),
            fact(
                &t("page.space.fact.spend", &[]),
                money_text(m.spend, 0, 0.0, &m.unit),
                "",
            ),
            fact(
                &t("page.space.fact.unknown_cost", &[]),
                m.unknown.to_string(),
                "",
            ),
        ],
    );
    v["space"] = json!(space);
    v["page"]["context_label"] = json!(t("page.context.label", &[]));
    v["page"]["context"] = json!([{"label": t("page.context.space", &[]), "value": space}]);
    v["page"]["crumb_hrefs"] = json!([
        links.of_space(&reg, space, &["workspace".to_string()]),
        Value::Null
    ]);
    let mut sections: Vec<Value> = Vec::new();
    if archived {
        sections.push(
            json!({"id": "archived", "title": t("page.space.status.archived", &[]), "open": true,
            "rows": [{"id": "archived", "title": t("page.space.archived.note", &[]), "body": []}]}),
        );
    }

    // 1 The policy.
    let mut prow = Vec::new();
    let day = policy_day(p, &reg, space, &ws);
    let kinds: Vec<&str> = crate::policy::WORK_KINDS
        .iter()
        .copied()
        .chain(["fix_designer", "knowledge_writer", "rule_proposer"])
        .collect();
    let table = json!({"type": "table",
        "head": [t("page.space.policy.kind", &[]), t("page.space.policy.tier", &[]), t("page.space.policy.effort", &[])],
        "rows": kinds.iter().map(|k| vec![t(&format!("page.space.policy.kind.{k}"), &[]), q.policy.tiers.get(k).to_string(), q.policy.efforts.get(k).to_string()]).collect::<Vec<_>>()});
    prow.push(
        json!({"id": "policy", "title": t("page.space.policy.accepted", &[]),
        "meta": day.clone().unwrap_or_default(),
        "body": [text(&match &day {
            Some(d) => t("page.space.policy.accepted_on", &[("day", d)]),
            None => t("page.space.policy.never", &[]),
        }), table]}),
    );
    if policy_waits {
        let mut pbody = building_blocks(&building, "page.space.policy.building");
        pbody.push(
            json!({"type": "code", "text": t("page.space.policy.diff", &[("space", space)])}),
        );
        prow.push(
            json!({"id": "policy-waits", "title": t("page.space.policy.waits", &[("space", space)]),
            "needs_you": true, "tags": tags(vec![tag("page.space.tag.policy_waits", "wait")]),
            "body": pbody}),
        );
    }
    sections.push(section("policy", "page.space.policy", true, prow));

    // 2 The budget.
    let mut blocks = Vec::new();
    let full = stop.as_ref().is_some_and(|s| s.variant.is_empty());
    if m.cap > 0.0 {
        let value = if full { m.cap } else { m.spend.min(m.cap) };
        blocks.push(
            json!({"type": "meter", "label": t("page.space.budget.meter", &[]),
            "value": value, "max": m.cap, "unit": m.unit}),
        );
    }
    let mut brow = Vec::new();
    if m.cap <= 0.0 {
        brow.push(json!({"id": "no-cap", "title": t("page.space.budget.no_cap", &[]), "body": []}));
    }
    for ((_, name), f) in &per {
        let title = t("page.space.budget.intent", &[("intent", name)]);
        let meta = match f.spend {
            Some(s) => money_text(s, f.unknown, 0.0, &m.unit),
            None => t("page.cost.unknown", &[]),
        };
        brow.push(json!({"id": format!("spend-{name}"), "title": title, "meta": meta, "body": []}));
    }
    let (mut work, mut sess_spend, mut sess_unknown) =
        (BTreeMap::<String, f64>::new(), 0.0f64, 0i64);
    for e in ws
        .iter()
        .filter(|e| e["kind"] == "cost.recorded" && e["space"] == space)
    {
        if e["what"] == "session" {
            sess_spend += e["delta"].as_f64().unwrap_or(0.0);
            sess_unknown +=
                i64::from(e["counts_unknown"] == true) - i64::from(e["was_unknown"] == true);
        } else {
            let role = e["role"].as_str().unwrap_or("").replace('-', "_");
            if matches!(role.as_str(), "knowledge_writer" | "rule_proposer") {
                *work.entry(role).or_default() += e["delta"].as_f64().unwrap_or(0.0);
            }
        }
    }
    for role in ["knowledge_writer", "rule_proposer"] {
        brow.push(json!({"id": format!("work-{role}"),
            "title": t(&format!("page.space.budget.work.{role}"), &[]),
            "meta": money_text(work.get(role).copied().unwrap_or(0.0), 0, 0.0, &m.unit), "body": []}));
    }
    let word = t("page.cost.unknown", &[]);
    let sess_meta = if sess_unknown > 0 {
        t(
            "page.space.budget.no_intent_unknown",
            &[
                ("spend", &format!("{sess_spend:.2}")),
                ("unit", &m.unit),
                ("count", &sess_unknown.to_string()),
                ("unknown", &word),
            ],
        )
    } else {
        money_text(sess_spend, 0, 0.0, &m.unit)
    };
    brow.push(
        json!({"id": "no-intent", "title": t("page.space.budget.no_intent_sessions", &[]),
        "meta": sess_meta, "body": []}),
    );
    let unknown_text = if m.cap > 0.0 {
        t(
            "page.space.budget.unknown_limit",
            &[
                ("count", &m.unknown.to_string()),
                ("unknown", &word),
                ("limit", &m.limit.to_string()),
            ],
        )
    } else {
        t(
            "page.space.budget.unknown_count",
            &[("count", &m.unknown.to_string()), ("unknown", &word)],
        )
    };
    brow.push(
        json!({"id": "unknown", "title": t("page.space.budget.unknown_line", &[]),
        "meta": unknown_text, "body": []}),
    );
    if let Some(s) = &stop {
        let line = if s.variant.is_empty() {
            t("page.space.budget.stopped", &[])
        } else {
            t(
                "page.space.budget.held_unknown",
                &[
                    ("unknown", &m.unknown.to_string()),
                    ("limit", &m.limit.to_string()),
                ],
            )
        };
        brow.push(json!({"id": "stopped", "title": line, "needs_you": false,
            "tags": tags(vec![tag(&Kind::BudgetCap.page_word_key(), "wait")]), "body": []}));
    }
    let mut bsec = section("budget", "page.space.budget", true, brow);
    bsec["blocks"] = json!(blocks);
    sections.push(bsec);

    // 3 The intents.
    let mut irows = Vec::new();
    for ((s, name), f) in &per {
        let info = reg.intent(s, name);
        let archived_i = info.is_some_and(|i| i.archived);
        irows.push(with_href(
            json!({"id": format!("{s}/{name}"), "title": name,
                "tags": tags(vec![
                    if archived_i { tag("page.intent.state.archived", "none") } else { state_tag(f.state) },
                    if f.merged { tag("page.intent.merged", "ok") } else { None },
                    if waiting_set.contains(name.as_str()) { tag("page.intent.waits", "wait") } else { None },
                ]), "body": []}),
            &links.of_intent(s, name, "index"),
        ));
    }
    if irows.is_empty() {
        irows.push(json!({"id": "none", "title": t("page.space.intents.none", &[]), "body": []}));
    }
    sections.push(section("intents", "page.space.intents", true, irows));

    // The change of the space's files and the writes put back.
    let mut crow: Vec<Value> = Vec::new();
    if let Some(c) = change {
        let listed = ws
            .iter()
            .rev()
            .find(|e| e["kind"] == "space.edit.listed" && e["space"] == space);
        let words: BTreeMap<String, String> = listed
            .and_then(|e| e["files"].as_object())
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap_or("changed").to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let paths: Vec<String> = listed
            .and_then(|e| e["paths"].as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default();
        let n = |w: &str| {
            words
                .values()
                .filter(|x| x.as_str() == w)
                .count()
                .to_string()
        };
        let since = when(c["since"].as_str().unwrap_or(""));
        let mut body = vec![text(&t(
            "page.space.change.counts",
            &[
                ("changed", &n("changed")),
                ("added", &n("new")),
                ("deleted", &n("deleted")),
                ("time", &since),
            ],
        ))];
        body.extend(building_blocks(&building, "page.space.change.building"));
        body.push(json!({"type": "code", "text": t("page.space.change.diff_hint", &[])}));
        body.push(json!({"type": "note", "text": t("page.space.change.hint", &[])}));
        crow.push(json!({"id": "change", "title": t("page.space.change.row", &[]), "meta": since,
            "needs_you": true, "tags": tags(vec![tag("page.space.tag.change_waits", "info")]), "body": body}));
        // One row for each file: its path as the id in the mono face, and the tag of what the change does.
        for path in &paths {
            let word = words.get(path).map(String::as_str).unwrap_or("changed");
            crow.push(json!({"id": path, "title": path,
                "tags": tags(vec![tag(&format!("page.space.change.kind.{word}"), "info")]),
                "body": []}));
        }
    } else if edit::has_copy(p, space) {
        let at = edit::read_base(p, space).map(|b| b.0).unwrap_or_default();
        crow.push(json!({"id": "copy", "title": t("page.space.change.copy_only", &[("time", &when(&at))]), "body": []}));
    } else {
        crow.push(json!({"id": "none", "title": t("page.space.change.none", &[]), "body": []}));
    }
    let mut csec = section("change", "page.space.change", true, crow);
    csec.as_object_mut().map(|o| o.remove("hint"));
    sections.push(csec);
    let pb = edit::put_back_rows(p, space);
    if !pb.is_empty() {
        sections.push(
            json!({"id": "put_back", "title": t("page.space.put_back.label", &[]),
            "hint": t("page.put_back.hint", &[]), "open": true,
            "rows": pb.iter().map(put_back_row).collect::<Vec<_>>()}),
        );
    }

    // 4 The rules: nine layers.
    let ledger = rules::ledger(p).unwrap_or_default();
    let acc = spacefiles::accepted(p, space).unwrap_or_default();
    let waiting_rules = rules::waiting(&ledger, space);
    let rules_href = links.rules_page(&reg, space);
    let rrows: Vec<Value> = spacefiles::LAYERS
        .iter()
        .map(|l| {
            let rel = spacefiles::layer_path(l).unwrap_or_default();
            let empty = acc.get(&rel).is_none_or(|a| a.size == 0);
            let n = rules::in_force(&ledger, space, Some(l)).len();
            let props = waiting_rules.iter().filter(|r| r.suggested == *l).count();
            with_href(
                json!({"id": l, "title": t(&format!("page.layer.{l}"), &[]),
                    "meta": t("page.space.rules.row", &[("layer", &t(&format!("page.layer.{l}"), &[])), ("count", &n.to_string()), ("proposals", &props.to_string())]),
                    "tags": tags(vec![if empty && n == 0 { tag("page.space.layer.empty", "none") } else { None }]),
                    "body": []}),
                &rules_href,
            )
        })
        .collect();
    sections.push(section("rules", "page.space.rules", true, rrows));

    // 5 The templates, 6 the documents, 7 the knowledge of the code.
    let none_row =
        || vec![json!({"id": "none", "title": t("page.space.folder.none", &[]), "body": []})];
    let mut trows = Vec::new();
    for (path, _) in acc.iter().filter(|(k, _)| k.starts_with("templates/")) {
        let kind = layers::template_kind(path);
        let known = kind.is_some_and(|k| layers::TEMPLATE_KINDS.contains(&k));
        trows.push(json!({"id": path, "title": path,
            "meta": if known { t("page.space.template.kind", &[("kind", kind.unwrap_or(""))]) } else { String::new() },
            "tags": tags(vec![if known { None } else { tag("page.space.template.not_used", "none") }]), "body": []}));
    }
    if trows.is_empty() {
        trows = none_row();
    }
    sections.push(section("templates", "page.space.templates", true, trows));
    let mut drows = Vec::new();
    for d in layers::documents(p, space) {
        let (key, reason) = match d.not_read {
            None => ("page.space.document.read", String::new()),
            Some(k) => ("page.space.document.not_read", t(k, &[])),
        };
        let body = if reason.is_empty() {
            vec![]
        } else {
            vec![text(&reason)]
        };
        drows.push(json!({"id": d.path, "title": d.path,
            "tags": tags(vec![tag(key, if reason.is_empty() { "ok" } else { "none" })]), "body": body}));
    }
    if drows.is_empty() {
        drows = none_row();
    }
    sections.push(section("documents", "page.space.documents", true, drows));
    let notes = crate::knowledge::views(p, space);
    let mut krows = Vec::new();
    for r in &q.repos {
        let view = notes.iter().find(|n| n.repo == r.name);
        let (tg, body) = match view {
            None => (
                tag("page.space.code.none", "none"),
                vec![text(&t("page.space.code.no_commit", &[]))],
            ),
            Some(n) if n.changed => (
                tag("page.space.code.changed_outside", "wait"),
                vec![text(&t(
                    "page.space.code.changed_outside.note",
                    &[("repo", &n.repo)],
                ))],
            ),
            Some(n) if n.marked => (
                tag("page.space.code.marked", "info"),
                vec![text(&t(
                    "page.space.code.read_at",
                    &[("commit", &n.commit)],
                ))],
            ),
            Some(n) if n.fresh => (
                tag("page.space.code.fresh", "ok"),
                vec![text(&t(
                    "page.space.code.read_at",
                    &[("commit", &n.commit)],
                ))],
            ),
            Some(n) => (
                tag("page.space.code.stale", "info"),
                vec![text(&t(
                    "page.space.code.stale_at",
                    &[("commit", &n.commit), ("main", &n.main)],
                ))],
            ),
        };
        krows.push(json!({"id": r.name, "title": r.name, "tags": tags(vec![tg]), "body": body}));
    }
    if krows.is_empty() {
        krows = none_row();
    }
    sections.push(section("code", "page.space.code", true, krows));
    // One line under sections 4 to 7, said once, as the hint of a section with no rows.
    sections.push(
        json!({"id": "guidance", "title": t("page.space.guidance", &[]), "open": true,
        "rows": []}),
    );

    // 8 The human's decisions for the space.
    // Each decision with the log it came from: the workspace's own, or one intent's. Ids are qualified by
    // the intent (D-47), the row ids hold the source so two logs never share one, and a row leads to its
    // intent's page, or to none for the workspace's own log.
    let scope = Scope::Space {
        space: space.to_string(),
    };
    let mut decisions: Vec<(Option<String>, Value)> = audit_rows(&ws, &scope)
        .into_iter()
        .map(|r| (None, r))
        .collect();
    for (s, n) in reg.intents.keys().filter(|(s, _)| s == space) {
        if let Ok(l) = p
            .clone()
            .with_intent(s, n)
            .and_then(|q| events::load_log(&q))
        {
            decisions.extend(
                audit_rows(&l.events, &scope)
                    .into_iter()
                    .map(|r| (Some(n.clone()), r)),
            );
        }
    }
    decisions.sort_by(|a, b| b.1["day"].as_str().cmp(&a.1["day"].as_str()));
    let mut drows: Vec<Value> = Vec::new();
    for (i, (from, r)) in decisions.iter().enumerate() {
        let mut r = r.clone();
        if let (Some(n), Some(ids)) = (from, r["ids"].as_array()) {
            let q: Vec<Value> = ids
                .iter()
                .filter_map(|x| x.as_str())
                .map(|x| json!(format!("{n}:{x}")))
                .collect();
            r["ids"] = json!(q);
        }
        let mut row = vi::decision_row(i, &r);
        let seq = r["seq"].as_u64().unwrap_or(i as u64 + 1);
        row["id"] = json!(match from {
            Some(n) => format!("decision-{n}:{seq}"),
            None => format!("decision-workspace-{seq}"),
        });
        match from
            .as_ref()
            .and_then(|n| links.of_intent(space, n, "index"))
        {
            Some(h) => row["href"] = json!(h),
            None => {
                row.as_object_mut().map(|o| o.remove("href"));
            }
        }
        drows.push(row);
    }
    if drows.is_empty() {
        drows.push(json!({"id": "none", "title": t("page.space.decisions.none", &[]), "body": []}));
    }
    sections.push(section("decisions", "page.space.decisions", false, drows));
    v["sections"] = json!(sections);
    Ok(v)
}

// ---- the rules page (S-4) ----

/// The lines of the findings a rule comes from, each plain text, with the chip that leads to its page.
fn finding_body(
    p: &Project,
    links: &mut Links,
    space: &str,
    intent: &str,
    ids: &[String],
    cache: &mut BTreeMap<String, Vec<Value>>,
) -> (Vec<Value>, Vec<Value>) {
    let found = cache.entry(intent.to_string()).or_insert_with(|| {
        p.clone()
            .with_intent(space, intent)
            .ok()
            .and_then(|q| rules::review_findings(&q).ok())
            .unwrap_or_default()
    });
    let mut lines = Vec::new();
    let mut refs = Vec::new();
    for id in ids {
        let qualified = format!("{intent}:{id}");
        match found.iter().find(|f| f["id"] == id.as_str()) {
            Some(f) => {
                let state = t(
                    &format!(
                        "page.finding.state.{}",
                        f["state"].as_str().unwrap_or("open")
                    ),
                    &[],
                );
                lines.push(t(
                    "page.rules.findings.line",
                    &[
                        ("id", &qualified),
                        ("title", f["title"].as_str().unwrap_or("")),
                        ("state", &state),
                    ],
                ));
                // What the human gave with an accept, after the line, as plain text (R-109).
                for l in f["accept_lines"].as_array().into_iter().flatten() {
                    if let Some(l) = l.as_str() {
                        lines.push(l.to_string());
                    }
                }
            }
            None => lines.push(t("page.rules.findings.unknown", &[("id", &qualified)])),
        }
        let ck = found
            .iter()
            .find(|f| f["id"] == id.as_str())
            .and_then(|f| f["checkpoint"].as_str())
            .unwrap_or("");
        let target = if ck.is_empty() {
            None
        } else {
            links.of_intent(space, intent, &format!("checkpoint-{ck}"))
        };
        refs.push(json!({"label": qualified, "target": target}));
    }
    let body = if lines.is_empty() {
        vec![]
    } else {
        vec![
            json!({"type": "note", "label": t("page.rules.findings.label", &[]), "text": ""}),
            json!({"type": "list", "items": lines}),
        ]
    };
    (body, refs)
}

fn rules_page(p: &Project, space: &str) -> R<Value> {
    let reg = Registry::load(p)?;
    let mut links = Links::new(p);
    let ledger = rules::ledger(p)?;
    let all = rules::of_space(&ledger, space);
    let waiting = rules::waiting(&ledger, space);
    let in_force = rules::in_force(&ledger, space, None);
    let retired = all.iter().filter(|r| r.state == St::Retired).count();
    let ws = events::replay_workspace(p)?;
    let (status_text, tone) = if waiting.is_empty() {
        (t("page.rules.status.clear", &[]), "ok")
    } else {
        (
            t(
                "page.rules.status.waits",
                &[("count", &waiting.len().to_string())],
            ),
            "info",
        )
    };
    let mut v = base(
        p,
        "rules",
        &format!("rules-{space}"),
        vec![
            t("page.crumb.workspace", &[]),
            space.to_string(),
            t("page.crumb.rules", &[]),
        ],
        (&status_text, tone),
        &t("page.rules.title", &[("space", space)]),
        &t("page.rules.lede", &[]),
        vec![
            fact(&t("page.rules.fact.waiting", &[]), waiting.len(), ""),
            fact(&t("page.rules.fact.in_force", &[]), in_force.len(), ""),
            fact(&t("page.rules.fact.retired", &[]), retired, ""),
        ],
    );
    v["space"] = json!(space);
    v["page"]["context_label"] = json!(t("page.context.label", &[]));
    v["page"]["context"] = json!([{"label": t("page.context.space", &[]), "value": space}]);
    v["page"]["crumb_hrefs"] = json!([Value::Null, links.space_page(&reg, space), Value::Null]);
    let mut cache: BTreeMap<String, Vec<Value>> = BTreeMap::new();

    // 1 The proposals that wait.
    let mut prows = Vec::new();
    for r in &waiting {
        let (mut body, refs) = {
            let mut b = vec![json!({"type": "code", "text": r.text, "wrap": true})];
            let (fb, refs) = finding_body(p, &mut links, space, &r.intent, &r.findings, &mut cache);
            b.extend(fb);
            (b, refs)
        };
        // What the proposer wrote is shown as written: `none` is none, an id of a rule in force is that
        // rule, and anything else stands under one neutral key, never filed under a kind it was not.
        let said = r.touches.trim();
        let touches = if said.is_empty() || said.eq_ignore_ascii_case("none") {
            t("page.rules.touches.none", &[])
        } else if in_force.iter().any(|f| f.id == said) {
            t("page.rules.touches.rule", &[("id", said)])
        } else {
            t("page.rules.touches.text", &[("text", said)])
        };
        body.push(text(&touches));
        let origin = p
            .clone()
            .with_intent(space, &r.intent)
            .ok()
            .and_then(|q| rules::round_origin(&q, r.round));
        match origin {
            Some(Some(c)) => body.push(text(&t(
                "page.rules.round.from_checkpoint",
                &[("intent", &r.intent), ("checkpoint", &c)],
            ))),
            Some(None) => body.push(text(&t(
                "page.rules.round.from_run_end",
                &[("intent", &r.intent)],
            ))),
            None => {}
        }
        if !r.suggested.is_empty() {
            body.push(text(&t(
                "page.rules.suggested",
                &[("layer", &t(&format!("page.layer.{}", r.suggested), &[]))],
            )));
        }
        body.push(text(&t("page.rules.layer_note", &[])));
        let first = r
            .text
            .split_terminator(['.', '\n'])
            .next()
            .unwrap_or(&r.text)
            .trim();
        let mut row = json!({"id": r.id, "title": first, "needs_you": true,
            "tags": tags(vec![tag("page.rules.tag.proposed", "info")]), "body": body,
            "picks": [{"key": "accept", "text": t("page.rules.pick.accept", &[])},
                      {"key": "decline", "text": t("page.rules.pick.decline", &[])}]});
        if !refs.is_empty() {
            row["refs"] = json!(refs);
        }
        prows.push(row);
    }
    if prows.is_empty() {
        prows.push(json!({"id": "none", "title": t("page.rules.proposed.none", &[]), "body": []}));
    }
    let mut sections = vec![section("proposed", "page.rules.proposed", true, prows)];

    // 2 The rules in force, layer by layer.
    let lv = rules::layers_view(p, space, &ledger);
    let change = ws.waiting.get(space);
    let space_href = links.space_page(&reg, space);
    let mut grows = Vec::new();
    for l in &lv {
        let layer = l["layer"].as_str().unwrap_or("");
        let roles = rules::roles_of(layer);
        let mut rows: Vec<Value> = Vec::new();
        for r in rules::in_force(&ledger, space, Some(layer)) {
            let day = r
                .accepted
                .as_ref()
                .map(|a| a.at.chars().take(10).collect::<String>())
                .unwrap_or_default();
            let (mut body, refs) = {
                let mut b = vec![json!({"type": "code", "text": r.text, "wrap": true})];
                let (fb, refs) =
                    finding_body(p, &mut links, space, &r.intent, &r.findings, &mut cache);
                b.extend(fb);
                (b, refs)
            };
            body.push(text(&t("page.rules.rule.added", &[("day", &day)])));
            let first = r
                .text
                .split_terminator(['.', '\n'])
                .next()
                .unwrap_or(&r.text)
                .trim();
            let mut row = json!({"id": r.id, "title": first, "meta": day, "body": body});
            if !refs.is_empty() {
                row["refs"] = json!(refs);
            }
            rows.push(row);
        }
        let own = l["own"].as_str().unwrap_or("");
        if !own.is_empty() {
            rows.push(
                json!({"id": format!("own-{layer}"), "title": t("page.rules.own_text", &[]),
                "tags": tags(vec![tag("page.rules.own_text", "none")]),
                "body": [{"type": "code", "text": own, "wrap": true}]}),
            );
        }
        if rows.is_empty() {
            rows.push(json!({"id": format!("empty-{layer}"), "title": t("page.rules.layer.empty", &[]), "body": []}));
        }
        // Two lines under the layer's name, neither part of the filter of what needs the human: the roles
        // whose briefs carry the layer, and a change of the layer's files that waits, with the link of
        // the space page that shows it.
        let mut lines: Vec<Value> = vec![json!({"id": format!("roles-{layer}"),
            "title": t("page.rules.layer.roles", &[]),
            "body": [{"type": "list", "items": roles}]})];
        let rel = spacefiles::layer_path(layer).unwrap_or_default();
        if let Some(c) = change.filter(|c| c.paths.contains(&rel)) {
            lines.push(json!({"id": format!("change-{layer}"),
                "title": t("page.rules.layer.change_waits", &[("time", &when(&c.at))]),
                "tags": tags(vec![tag("page.space.tag.change_waits", "info")]),
                "refs": [{"label": t("page.rules.layer.change_link", &[]), "target": space_href}],
                "body": []}));
        }
        lines.extend(rows);
        grows.push(
            json!({"id": format!("layer-{layer}"), "title": t(&format!("page.layer.{layer}"), &[]),
            "rows": lines}),
        );
    }
    let mut in_sec = section("in_force", "page.rules.in_force", true, vec![]);
    in_sec["rows"] = json!([]);
    sections.push(in_sec);
    for g in grows {
        let mut s = g;
        s["open"] = json!(true);
        sections.push(s);
    }
    sections.push(json!({"id": "briefs_note", "title": t("page.rules.briefs_note", &[]), "open": true, "rows": []}));

    // 3 Declined and retired.
    let mut crows = Vec::new();
    for r in all
        .iter()
        .filter(|r| matches!(r.state, St::Declined | St::Retired))
    {
        let day = |d: &Option<rules::Decided>| {
            d.as_ref()
                .map(|d| d.at.chars().take(10).collect::<String>())
                .unwrap_or_default()
        };
        let quote =
            |d: &Option<rules::Decided>| d.as_ref().map(|d| d.quote.clone()).unwrap_or_default();
        let mut body = vec![json!({"type": "code", "text": r.text, "wrap": true})];
        if r.accepted.is_some() {
            body.push(text(&t(
                "page.rules.closed.accepted_on",
                &[("day", &day(&r.accepted)), ("quote", &quote(&r.accepted))],
            )));
        }
        let (end, key) = if r.state == St::Retired {
            (&r.retired, "page.rules.closed.retired_on")
        } else {
            (&r.declined, "page.rules.closed.declined_on")
        };
        body.push(text(&t(key, &[("day", &day(end)), ("quote", &quote(end))])));
        if let Some(d) = end {
            body.push(json!({"type": "note", "label": t("page.rules.closed.message", &[]), "text": d.message}));
        }
        let tg = if r.state == St::Retired {
            "page.rules.closed.retired"
        } else {
            "page.rules.closed.declined"
        };
        crows.push(json!({"id": r.id, "title": r.text.split_terminator(['.', '\n']).next().unwrap_or(&r.text).trim(),
            "meta": day(end), "tags": tags(vec![tag(tg, "none")]), "body": body}));
    }
    if !crows.is_empty() {
        sections.push(section("closed", "page.rules.closed", false, crows));
    }
    v["sections"] = json!(sections);
    v["answer"] = json!({"how": "chat", "prompt": t("page.rules.answer", &[])});
    Ok(v)
}
