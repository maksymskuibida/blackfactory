//! The policy of one space (C-8, R-16, R-18, D-56): the workspace's shared sections in the default
//! space's file, each space's own sections in its own file, the accepted copy of each, the policy in
//! force built from the two, the diff and the acceptance for one space, the file of a new space and
//! the check settings a new intent starts from.

use super::{Policy, SPACE_SECTIONS, WORKSPACE_SECTIONS};
use crate::events::{self, Event, Scope};
use crate::intents::{self, Registry, State as IntentState};
use crate::refusal::{from_key, R};
use crate::store::layout::{self, Layout, DEFAULT_SPACE};
use crate::store::{PolicyState, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use toml::Table;

fn layout_of(p: &Project, space: &str) -> Layout {
    let mut l = p.layout.clone();
    l.space = space.to_string();
    l
}

/// The policy file of a space: `factory/policy.toml` for the default space, else the file in the
/// space's folder.
pub fn file_of(p: &Project, space: &str) -> PathBuf {
    if space == DEFAULT_SPACE {
        layout::policy_file(&p.root)
    } else {
        layout_of(p, space).space_git().join("policy.toml")
    }
}

/// The accepted copy of a space's policy, in the state folder.
pub fn accepted_of(p: &Project, space: &str) -> PathBuf {
    if space == DEFAULT_SPACE {
        p.accepted_policy_path()
    } else {
        layout_of(p, space)
            .space_state(&p.state_dir())
            .join("policy.accepted.toml")
    }
}

/// The hash of an accepted copy that the sealed workspace log recorded: the last `policy.accepted`
/// of the space, or the hash its creation carried. A holder of the files cannot rewrite it together
/// with the copy.
fn recorded_hash(p: &Project, space: &str) -> Option<String> {
    let log = events::load_workspace_log(p).ok()?;
    log.events.iter().rev().find_map(|e| {
        if e["space"] != space {
            return None;
        }
        match e["kind"].as_str()? {
            "policy.accepted" => e["new"].as_str().map(str::to_string),
            "space.created" => e["policy"].as_str().map(str::to_string),
            _ => None,
        }
    })
}

/// The hash of the default space's copy that the head of the flat first intent holds, where one
/// exists. Without a flat intent there is no head to ask from another space.
fn default_head_check(p: &Project, copy: &[u8]) -> bool {
    if !p.layout.flat_exists {
        return true;
    }
    let Ok(q) = p.clone().with_intent(DEFAULT_SPACE, layout::FIRST_INTENT) else {
        return true;
    };
    events::read_head(&q).and_then(|h| h.policy_hash) == Some(util::sha256_hex(copy))
}

/// Write an accepted copy.
pub fn store_accepted(p: &Project, space: &str, bytes: &[u8]) -> R<()> {
    let path = accepted_of(p, space);
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    util::atomic_write(&path, bytes)?;
    Ok(())
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).to_string()
}

fn table_of(b: &[u8]) -> Option<Table> {
    toml::from_str::<Table>(&lossy(b)).ok()
}

fn part(t: &Table, names: &[&str]) -> Table {
    t.iter()
        .filter(|(k, _)| names.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// The workspace sections of a policy table.
pub fn workspace_part(t: &Table) -> Table {
    part(t, &WORKSPACE_SECTIONS)
}

/// The space sections of a policy table.
pub fn space_part(t: &Table) -> Table {
    part(t, &SPACE_SECTIONS)
}

/// The workspace sections found in a table, which another space's file may not hold.
pub fn foreign_sections(t: &Table) -> Vec<String> {
    WORKSPACE_SECTIONS
        .iter()
        .filter(|s| t.contains_key(**s))
        .map(|s| s.to_string())
        .collect()
}

/// The policy in force: the workspace sections of the default space's accepted copy and the space
/// sections of the space's accepted copy (or of the default's when the space has none).
pub fn compose(default_accepted: &Table, space_accepted: Option<&Table>) -> R<Policy> {
    let mut out = workspace_part(default_accepted);
    let src = space_accepted.unwrap_or(default_accepted);
    for (k, v) in space_part(src) {
        out.insert(k, v);
    }
    Ok(toml::Value::Table(out).try_into()?)
}

fn worse(a: PolicyState, b: PolicyState) -> PolicyState {
    use PolicyState::*;
    let rank = |s: &PolicyState| match s {
        Accepted => 0,
        NeverAccepted => 1,
        Changed => 2,
        CopyDamaged => 3,
    };
    if rank(&b) > rank(&a) {
        b
    } else {
        a
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    match (table_of(a), table_of(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

/// The policy in force for the space of a project that is not the default, with its state. A
/// workspace section that differs from the default space's accepted copy holds this space too; a
/// space section of the default space's file does not (D-56).
pub fn load_space(p: &Project) -> R<(Policy, PolicyState)> {
    let space = p.space().to_string();
    let def_disk = fs::read(layout::policy_file(&p.root)).unwrap_or_default();
    let Ok(def_acc) = fs::read(p.accepted_policy_path()) else {
        let pol = toml::from_str(&lossy(&def_disk)).unwrap_or_default();
        return Ok((pol, PolicyState::NeverAccepted));
    };
    let def_acc_t: Table = toml::from_str(&lossy(&def_acc))?;
    let mut state = PolicyState::Accepted;
    if !default_head_check(p, &def_acc) {
        state = worse(state, PolicyState::CopyDamaged);
    }
    match table_of(&def_disk) {
        Some(d) if workspace_part(&d) == workspace_part(&def_acc_t) => {}
        _ => state = worse(state, PolicyState::Changed),
    }
    let disk = fs::read(file_of(p, &space)).ok();
    let mut space_acc_t: Option<Table> = None;
    match fs::read(accepted_of(p, &space)) {
        Ok(acc) => {
            if recorded_hash(p, &space) != Some(util::sha256_hex(&acc)) {
                state = worse(state, PolicyState::CopyDamaged);
            }
            match &disk {
                None => state = worse(state, PolicyState::Changed),
                Some(d) => {
                    let wrong = table_of(d)
                        .map(|t| !foreign_sections(&t).is_empty())
                        .unwrap_or(true);
                    if wrong || !same(d, &acc) {
                        state = worse(state, PolicyState::Changed);
                    }
                }
            }
            space_acc_t = table_of(&acc);
        }
        // A space with no file and no accepted copy (made before spaces had a policy of their own)
        // reads the default space's accepted sections. A file with no acceptance waits for one.
        Err(_) => {
            if disk.is_some() {
                state = worse(state, PolicyState::Changed);
            }
            // A space the sealed log records an accepted copy for, with no copy now, is held: it
            // does not read the default's sections.
            if recorded_hash(p, &space).is_some() {
                state = worse(state, PolicyState::CopyDamaged);
            }
        }
    }
    Ok((compose(&def_acc_t, space_acc_t.as_ref())?, state))
}

/// The hash of a space's policy file on disk, or none when it is gone.
pub fn disk_hash(p: &Project, space: &str) -> Option<String> {
    fs::read(file_of(p, space))
        .ok()
        .map(|b| util::sha256_hex(&b))
}

// ---- the difference ----

fn flat(prefix: &str, v: &toml::Value, out: &mut BTreeMap<String, String>) {
    match v {
        toml::Value::Table(t) if !t.is_empty() => {
            for (k, x) in t {
                let key = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                flat(&key, x, out);
            }
        }
        other => {
            out.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn flatten(t: &Table) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    flat("", &toml::Value::Table(t.clone()), &mut out);
    out
}

/// The changed keys between two tables, as sentences of the strings file.
fn changed_keys(old: &Table, new: &Table) -> Vec<String> {
    let (a, b) = (flatten(old), flatten(new));
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    let none = t("policy.space.key.none", &[]);
    keys.into_iter()
        .filter(|k| a.get(*k) != b.get(*k))
        .map(|k| {
            t(
                "policy.space.key.line",
                &[
                    ("key", k),
                    ("old", a.get(k).unwrap_or(&none)),
                    ("new", b.get(k).unwrap_or(&none)),
                ],
            )
        })
        .collect()
}

/// What the difference of a space's file from its accepted copy holds.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub space: String,
    /// The hash of the file shown, empty when the file is gone.
    pub hash: String,
    pub file_gone: bool,
    /// The accepted copy is gone as well as the file, though the sealed log records one.
    pub copy_gone: bool,
    /// Changed keys of the space's own sections.
    pub keys: Vec<String>,
    /// Changed keys of the workspace sections (they hold every space).
    pub workspace_keys: Vec<String>,
    /// Workspace sections found in another space's file.
    pub foreign: Vec<String>,
    /// The intents of the space that build now.
    pub building: Vec<String>,
    /// The intents of other spaces that build now, as `space/intent`.
    pub others_building: Vec<String>,
    /// Unknown and retired keys and out-of-range values of the file on disk: named, never a change.
    pub findings: super::check::Findings,
}

impl Report {
    pub fn changed(&self) -> bool {
        self.file_gone
            || self.copy_gone
            || !self.keys.is_empty()
            || !self.workspace_keys.is_empty()
            || !self.foreign.is_empty()
    }
}

/// The intents that build, by space and name.
fn building(p: &Project) -> R<Vec<(String, String)>> {
    let reg = Registry::load(p)?;
    let mut out = Vec::new();
    for ((s, i), info) in &reg.intents {
        if info.archived {
            continue;
        }
        if let Ok(d) = intents::derive(p, s, i) {
            if d.state == IntentState::Building {
                out.push((s.clone(), i.clone()));
            }
        }
    }
    Ok(out)
}

/// The workspace keys that changed in the default space's file since its acceptance.
fn workspace_keys_changed(p: &Project) -> Vec<String> {
    let (Ok(acc), Ok(disk)) = (
        fs::read(p.accepted_policy_path()),
        fs::read(layout::policy_file(&p.root)),
    ) else {
        return vec![];
    };
    match (table_of(&acc), table_of(&disk)) {
        (Some(a), Some(d)) => changed_keys(&workspace_part(&a), &workspace_part(&d)),
        _ => vec![],
    }
}

/// Read what the file of a space differs by, and which intents build there.
pub fn report(p: &Project, space: &str) -> R<Report> {
    let mut r = Report {
        space: space.to_string(),
        ..Default::default()
    };
    let disk = fs::read(file_of(p, space)).ok();
    r.file_gone = disk.is_none();
    r.hash = disk
        .as_ref()
        .map(|b| util::sha256_hex(b))
        .unwrap_or_default();
    r.findings = disk
        .as_deref()
        .map(super::check::examine_bytes)
        .unwrap_or_default();
    let acc = fs::read(accepted_of(p, space)).ok();
    let (old, new) = (
        acc.as_deref().and_then(table_of).unwrap_or_default(),
        disk.as_deref().and_then(table_of).unwrap_or_default(),
    );
    if space == DEFAULT_SPACE {
        r.keys = changed_keys(&space_part(&old), &space_part(&new));
        r.workspace_keys = changed_keys(&workspace_part(&old), &workspace_part(&new));
    } else {
        r.foreign = foreign_sections(&new);
        if acc.is_some() || disk.is_some() {
            r.keys = changed_keys(&space_part(&old), &space_part(&new));
        }
        r.workspace_keys = workspace_keys_changed(p);
        // A space with no copy of its own and no record reads the default's; one the log records a
        // copy for is held.
        if acc.is_none() && disk.is_none() {
            if recorded_hash(p, space).is_some() {
                r.copy_gone = true;
            } else {
                r.file_gone = false;
            }
        }
    }
    let building = building(p)?;
    for (s, i) in building {
        if s == space {
            r.building.push(i);
        } else {
            r.others_building.push(format!("{s}/{i}"));
        }
    }
    Ok(r)
}

/// The text a human reads for a report.
pub fn report_text(r: &Report, hold: Option<&str>) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push(t("policy.space.diff.head", &[("space", &r.space)]));
    if r.copy_gone {
        lines.push(t("policy.space.diff.copy_gone", &[("space", &r.space)]));
    } else if r.file_gone {
        lines.push(t("policy.space.diff.file_gone", &[("space", &r.space)]));
    }
    if !r.keys.is_empty() {
        lines.push(t("cli.policy.diff.heading", &[]));
    }
    for k in &r.keys {
        lines.push(format!("  {k}"));
    }
    if !r.workspace_keys.is_empty() {
        lines.push(t("policy.space.diff.workspace", &[]));
        for k in &r.workspace_keys {
            lines.push(format!("  {k}"));
        }
    }
    for s in &r.foreign {
        lines.push(t("policy.space.diff.foreign", &[("section", s)]));
    }
    if !r.changed() {
        lines.push(t("cli.policy.diff.none", &[]));
    }
    lines.extend(r.findings.lines());
    lines.push(t(
        "cli.policy.diff.building.heading",
        &[("space", &r.space)],
    ));
    if r.building.is_empty() {
        lines.push(format!(
            "  {}",
            t("cli.policy.diff.building.none", &[("space", &r.space)])
        ));
    } else {
        for i in &r.building {
            lines.push(format!("  {i}"));
        }
        lines.push(t(
            "cli.policy.diff.building.note",
            &[("space", &r.space), ("intents", &r.building.join(", "))],
        ));
    }
    if !r.workspace_keys.is_empty() && !r.others_building.is_empty() {
        lines.push(t(
            "policy.space.diff.others_building",
            &[("intents", &r.others_building.join(", "))],
        ));
    }
    if !r.hash.is_empty() {
        lines.push(t("policy.space.diff.hash", &[("hash", &r.hash)]));
    }
    if let Some(h) = hold {
        lines.push(h.to_string());
    }
    lines.push(t("cli.policy.diff.footer", &[("space", &r.space)]));
    lines.join("\n")
}

/// The report as data.
pub fn report_json(r: &Report) -> Value {
    json!({
        "space": r.space,
        "hash": r.hash,
        "file_gone": r.file_gone,
        "copy_gone": r.copy_gone,
        "changed": r.changed(),
        "keys": r.keys,
        "workspace_keys": r.workspace_keys,
        "foreign": r.foreign,
        "building": r.building,
        "others_building": r.others_building,
        "unknown_keys": r.findings.unknown,
        "retired_keys": r.findings.retired,
        "out_of_range": r.findings.json()["out_of_range"],
    })
}

/// `bf policy diff` for one space: the report, and the hash of the file shown written to the
/// workspace log when something waits, so the acceptance can be refused when the file changed since.
pub fn diff(p: &Project, space: &str) -> R<Report> {
    check_space_exists(p, space)?;
    let r = report(p, space)?;
    if r.changed() && space == DEFAULT_SPACE && !p.layout.has_intent() {
        // A session of the default space with no intent opened the workspace: the listing lies in an
        // intent's log, which it has none of (D-51).
        return Err(from_key(
            "layout.space.session_needs_intent",
            &[("space", space)],
        ));
    }
    if r.changed() && space == DEFAULT_SPACE {
        // The default space's listing lies in the log of the intent in hand, so a project of today
        // gets no workspace log from a diff (R-9).
        events::append(
            p,
            "policy.listed",
            json!({"space": space, "hash": r.hash, "file_gone": r.file_gone, "against": accepted_hash(p, space)}),
        )?;
    } else if r.changed() {
        let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
        events::append_to(
            p,
            &Scope::Workspace,
            Event::new(
                "policy.listed",
                json!({"space": space, "hash": r.hash, "file_gone": r.file_gone, "against": accepted_hash(p, space)}),
            ),
        )?;
    }
    Ok(r)
}

fn check_space_exists(p: &Project, space: &str) -> R<()> {
    if !Registry::load(p)?.spaces.contains_key(space) {
        return Err(from_key("cli.spaces.unknown", &[("name", space)]));
    }
    Ok(())
}

/// The hash of the file the last diff of the space listed, if any.
fn listed(p: &Project, space: &str) -> Option<(String, String)> {
    let log = if space == DEFAULT_SPACE {
        events::load_log(p).ok()?
    } else {
        events::load_workspace_log(p).ok()?
    };
    let e = log
        .events
        .iter()
        .rev()
        .find(|e| e["kind"] == "policy.listed" && e["space"] == space)?;
    Some((
        e["hash"].as_str()?.to_string(),
        e["against"].as_str().unwrap_or("").to_string(),
    ))
}

/// The hash of the accepted copy of a space, empty when it has none.
fn accepted_hash(p: &Project, space: &str) -> String {
    fs::read(accepted_of(p, space))
        .map(|b| util::sha256_hex(&b))
        .unwrap_or_default()
}

/// The refusals every acceptance meets before the human's words are judged.
/// It returns the one read of the file, which is the one the acceptance stores.
fn before_accept(p: &Project, space: &str) -> R<Vec<u8>> {
    check_space_exists(p, space)?;
    let file = file_of(p, space);
    let shown = p.layout.root_relative(&file);
    let Some(disk) = fs::read(&file).ok() else {
        return Err(from_key(
            "policy.space.file_missing",
            &[("space", space), ("file", &shown)],
        ));
    };
    let table = match toml::from_str::<Table>(&lossy(&disk)) {
        Ok(tb) => tb,
        Err(e) => {
            return Err(from_key(
                "policy.space.invalid",
                &[
                    ("space", space),
                    ("file", &shown),
                    ("error", &e.to_string()),
                ],
            ))
        }
    };
    if toml::from_str::<Policy>(&lossy(&disk)).is_err() {
        return Err(from_key(
            "policy.space.invalid",
            &[("space", space), ("file", &shown), ("error", "")],
        ));
    }
    // A value outside its range is refused when it is new; one the accepted copy already holds is
    // only named (`bf doctor`, `bf policy diff`), so a project that runs is never stopped by it.
    let fresh =
        super::check::new_out_of_range(&disk, fs::read(accepted_of(p, space)).ok().as_deref());
    if !fresh.is_empty() {
        let items: Vec<String> = fresh.iter().map(super::check::item).collect();
        return Err(from_key(
            "policy.space.range",
            &[
                ("space", space),
                ("file", &shown),
                ("items", &items.join("\n")),
            ],
        ));
    }
    if space != DEFAULT_SPACE {
        if let Some(s) = foreign_sections(&table).first() {
            return Err(from_key(
                "policy.space.foreign",
                &[("section", s), ("file", &shown), ("space", space)],
            ));
        }
        if !p.accepted_policy_path().exists() {
            return Err(from_key("policy.space.no_default", &[]));
        }
    }
    // A file that differs from its accepted copy is accepted only as a diff listed it.
    let differs = match fs::read(accepted_of(p, space)) {
        Ok(acc) => !same(&disk, &acc),
        Err(_) => true,
    };
    if differs {
        match listed(p, space) {
            None => return Err(from_key("policy.space.not_listed", &[("space", space)])),
            Some((h, _)) if h != util::sha256_hex(&disk) => {
                return Err(from_key("policy.space.changed_since", &[("space", space)]))
            }
            // The diff was made against a copy that is no longer the accepted one.
            Some((_, against)) if against != accepted_hash(p, space) => {
                return Err(from_key("policy.space.listed_stale", &[("space", space)]))
            }
            _ => {}
        }
    }
    // A change of a workspace section holds the work of every space: refused while another space
    // builds. The refusal names no way past it.
    if space == DEFAULT_SPACE && !workspace_keys_changed(p).is_empty() {
        let others: Vec<String> = building(p)?
            .into_iter()
            .filter(|(s, _)| s != DEFAULT_SPACE)
            .map(|(s, i)| format!("{s}/{i}"))
            .collect();
        if !others.is_empty() {
            return Err(from_key(
                "policy.space.holds_other",
                &[("space", space), ("intents", &others.join(", "))],
            ));
        }
    }
    Ok(disk)
}

/// Accept the default space's file (and with it the workspace sections) on the human's words.
pub fn accept_default(p: &Project, quote: &str) -> R<Value> {
    let disk = before_accept(p, DEFAULT_SPACE)?;
    let mut v = crate::gates::accept_policy_bytes(p, quote, &disk)?;
    v["space"] = json!(DEFAULT_SPACE);
    Ok(v)
}

/// Accept the file of another space on the human's words, for that space only.
pub fn accept(p: &Project, ctx: &crate::session::Ctx, space: &str, quote: &str) -> R<Value> {
    let disk = before_accept(p, space)?;
    // The mark holds the hash of the listed file: a resend is a resend of the same content only (D-52).
    let said = intents::decide_on(
        p,
        ctx,
        crate::decisions::Kind::Policy,
        quote,
        space,
        None,
        true,
        false,
        Some(&util::sha256_hex(&disk)),
    )?;
    let _lock = crate::lock::workspace(p, &t("lock.step.write_workspace_log", &[]))?;
    // The file may have changed while the words were judged.
    if fs::read(file_of(p, space)).ok().as_deref() != Some(disk.as_slice()) {
        return Err(from_key("policy.space.changed_since", &[("space", space)]));
    }
    let old = fs::read(accepted_of(p, space))
        .map(|b| util::sha256_hex(&b))
        .unwrap_or_default();
    let new = util::sha256_hex(&disk);
    let mut fields = intents::said_fields(&said);
    fields["space"] = json!(space);
    fields["old"] = json!(old);
    fields["new"] = json!(new);
    events::append_to(p, &Scope::Workspace, Event::new("policy.accepted", fields))?;
    store_accepted(p, space, &disk)?;
    said.release();
    Ok(
        json!({"accepted": true, "space": space, "old": old, "new": new,
        "quote": said.quote, "message": said.text}),
    )
}

/// Write a new space's policy file from the default space's accepted copy, never from the file on
/// disk (TH-6), and take it as accepted. Returns the hash, or none when the default space has no
/// accepted copy yet.
pub fn write_new_space(p: &Project, space: &str) -> R<Option<String>> {
    let Ok(acc) = fs::read(p.accepted_policy_path()) else {
        return Ok(None);
    };
    let Some(def) = table_of(&acc) else {
        return Ok(None);
    };
    let text = toml::to_string(&space_part(&def))
        .map_err(|e| crate::refusal::Fail::Error(e.to_string()))?;
    let file = file_of(p, space);
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    util::atomic_write(&file, text.as_bytes())?;
    store_accepted(p, space, text.as_bytes())?;
    Ok(Some(util::sha256_hex(text.as_bytes())))
}

// ---- the check settings of a space (R-18) ----

fn defaults_file(p: &Project, space: &str) -> PathBuf {
    layout_of(p, space)
        .space_state(&p.state_dir())
        .join("checks.default.json")
}

/// The named checks a space has switched off as its default, with their reasons.
pub fn read_checks_default(p: &Project, space: &str) -> BTreeMap<String, String> {
    fs::read_to_string(defaults_file(p, space))
        .ok()
        .and_then(|s| serde_json::from_str::<BTreeMap<String, String>>(&s).ok())
        .unwrap_or_default()
}

/// Keep the default of a space, after the human's words changed it.
pub fn write_checks_default(p: &Project, space: &str, off: &BTreeMap<String, String>) -> R<()> {
    let f = defaults_file(p, space);
    if let Some(d) = f.parent() {
        fs::create_dir_all(d)?;
    }
    util::atomic_write(&f, serde_json::to_string_pretty(off)?.as_bytes())?;
    Ok(())
}

/// Give a new intent its space's default check settings: one event in its own log, so a later
/// change of the space's default changes none of an intent that exists (R-18).
pub fn give_checks_default(p: &Project, space: &str, intent: &str) -> R<()> {
    let off = read_checks_default(p, space);
    if off.is_empty() {
        return Ok(());
    }
    events::append_to(
        p,
        &Scope::Intent {
            space: space.to_string(),
            intent: intent.to_string(),
        },
        Event::new("checks.inherited", json!({"space": space, "off": off})),
    )?;
    Ok(())
}

/// What the policy files of the workspace say that is not taken as written, by space: the file on
/// disk and the accepted copy together, each key once. Spaces with nothing to say are left out.
pub fn notes(p: &Project) -> Vec<(String, super::check::Findings)> {
    let mut spaces = vec![DEFAULT_SPACE.to_string()];
    if let Ok(reg) = Registry::load(p) {
        spaces.extend(reg.spaces.keys().filter(|s| *s != DEFAULT_SPACE).cloned());
    }
    let mut out = Vec::new();
    for s in spaces {
        let mut f = super::check::Findings::default();
        for path in [file_of(p, &s), accepted_of(p, &s)] {
            let Ok(b) = fs::read(path) else { continue };
            let g = super::check::examine_bytes(&b);
            for k in g.unknown {
                if !f.unknown.contains(&k) {
                    f.unknown.push(k);
                }
            }
            for k in g.retired {
                if !f.retired.contains(&k) {
                    f.retired.push(k);
                }
            }
            for o in g.out_of_range {
                if !f.out_of_range.contains(&o) {
                    f.out_of_range.push(o);
                }
            }
        }
        if !f.is_empty() {
            out.push((s, f));
        }
    }
    out
}

/// The lines of `notes` for a person.
pub fn notes_lines(notes: &[(String, super::check::Findings)]) -> Vec<String> {
    let mut lines = Vec::new();
    for (s, f) in notes {
        lines.push(t("policy.check.notes.space", &[("space", s)]));
        lines.extend(f.lines());
    }
    lines
}

/// The notes as data.
pub fn notes_json(notes: &[(String, super::check::Findings)]) -> Value {
    Value::Array(
        notes
            .iter()
            .map(|(s, f)| {
                let mut v = f.json();
                v["space"] = json!(s);
                v
            })
            .collect(),
    )
}
