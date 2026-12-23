//! The policy of one space (C-8, R-16, R-18, D-56): the workspace's shared sections in the default
//! space's file, each space's own sections in its own file, the accepted copy of each, the policy in
//! force built from the two, the diff and the acceptance for one space, the file of a new space and
//! the check settings a new intent starts from.

use super::{Policy, SPACE_SECTIONS, WORKSPACE_SECTIONS};
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::layout::{self, Layout, DEFAULT_SPACE};
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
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

/// A settings file as the engine reads it: its accepted text, or the file as it is before one is accepted.
pub fn settings(p: &Project, file: &std::path::Path) -> Option<Vec<u8>> {
    match crate::rulefiles::settings_text(p, file) {
        Some(text) => text.map(String::into_bytes),
        None => fs::read(file).ok(),
    }
}

/// The policy of the one flow: the accepted texts of the files. A text that does not
/// read gives way to the copy accepted before the switch, and then to the defaults, so a slip in an edit
/// stops no command.
pub fn load_space(p: &Project) -> Policy {
    let space = p.space().to_string();
    let own = if space == DEFAULT_SPACE {
        None
    } else {
        settings(p, &file_of(p, &space)).and_then(|b| table_of(&b))
    };
    [
        settings(p, &layout::policy_file(&p.root)),
        fs::read(p.accepted_policy_path()).ok(),
    ]
    .into_iter()
    .filter_map(|b| table_of(&b?))
    .find_map(|def| compose(&def, own.as_ref()).ok())
    .unwrap_or_default()
}

// ---- the difference ----

/// Write a new space's policy file: the space sections of the default space's file as it is now. Returns the
/// hash, or none when the default space has no file that reads.
pub fn write_new_space(p: &Project, space: &str) -> R<Option<String>> {
    let Some(now) = settings(p, &layout::policy_file(&p.root)) else {
        return Ok(None);
    };
    let Some(def) = table_of(&now) else {
        return Ok(None);
    };
    let text = toml::to_string(&space_part(&def))
        .map_err(|e| crate::refusal::Fail::Error(e.to_string()))?;
    let file = file_of(p, space);
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    util::atomic_write(&file, text.as_bytes())?;
    Ok(Some(util::sha256_hex(text.as_bytes())))
}

/// What the policy files of the workspace say that is not taken as written, by space. Spaces with nothing to
/// say are left out.
pub fn notes(p: &Project) -> Vec<(String, super::check::Findings)> {
    notes_cx(&mut Cx::uncached(p))
}

/// The same for a command that has its context.
pub fn notes_cx(cx: &mut Cx) -> Vec<(String, super::check::Findings)> {
    let p = &cx.project().clone();
    let mut spaces = vec![DEFAULT_SPACE.to_string()];
    if let Ok(reg) = cx.registry_now() {
        spaces.extend(reg.spaces.keys().filter(|s| *s != DEFAULT_SPACE).cloned());
    }
    spaces
        .into_iter()
        .filter_map(|s| {
            let f = super::check::examine_bytes(&fs::read(file_of(p, &s)).ok()?);
            (!f.is_empty()).then_some((s, f))
        })
        .collect()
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
