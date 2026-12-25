//! The spaces of the registry (component: the registry, C-2): creating, archiving and unarchiving a
//! space on the human's quoted words. A space is archived only when every intent of it is archived,
//! and never the default space (R-19, D-29). A new space moves no session; its policy file is written
//! by the policy unit.

use crate::context::used::Said;
use crate::decisions::message::{decide, said_fields};
use crate::decisions::Kind;
use crate::events;
use crate::lock::guards;
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::layout::{self, DEFAULT_SPACE};
use crate::store::Project;
use serde_json::json;
use std::path::{Path, PathBuf};

/// What a creation made: the three folders of the space.
#[derive(Clone, Debug)]
pub struct Created {
    pub said: Said,
    pub folders: Vec<PathBuf>,
}

/// The first thing in a folder that is no folder, or the folder itself when it is none or cannot be read. A folder that is
/// not there holds nothing.
fn first_file(dir: &Path) -> Option<PathBuf> {
    let m = std::fs::symlink_metadata(dir).ok()?;
    let here = || Some(dir.to_path_buf());
    if !m.is_dir() {
        return here();
    }
    let Ok(all) = std::fs::read_dir(dir) else {
        return here();
    };
    let mut all: Vec<PathBuf> = all.flatten().map(|e| e.path()).collect();
    all.sort();
    all.iter().find_map(|x| first_file(x))
}

/// Refuse a new space whose folder holds files: a creation writes files there, and what they held would be lost.
fn refuse_used_folder(p: &Project, name: &str) -> R<()> {
    let folder = crate::spacefiles::space_dir(p, name);
    let Some(file) = first_file(&folder) else {
        return Ok(());
    };
    let shown = |x: &Path| p.layout.root_relative(x);
    let places = [
        ("name", name),
        ("folder", &shown(&folder)),
        ("file", &shown(&file)),
    ];
    Err(from_key("cli.spaces.folder_used", &places))
}

/// Create a space on the human's quoted words.
pub fn create(cx: &mut Cx, ctx: &crate::session::Ctx, name: &str, quote: &str) -> R<Created> {
    let p = &cx.project().clone();
    layout::check_space(name)?;
    if cx.registry_now()?.spaces.contains_key(name) {
        return Err(from_key("cli.spaces.name_taken", &[("name", name)]));
    }
    refuse_used_folder(p, name)?;
    let said = decide(cx, ctx, Kind::Create, quote, name, None, true, false)?;
    let mut held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    if held.cx().registry()?.spaces.contains_key(name) {
        return Err(from_key("cli.spaces.name_taken", &[("name", name)]));
    }
    refuse_used_folder(p, name)?;
    let mut l = p.layout.clone();
    l.space = name.to_string();
    let folders = vec![l.space_git(), l.space_bf(), l.space_state(&p.state_dir())];
    for f in &folders {
        std::fs::create_dir_all(f)?;
    }
    // The space's policy file takes its sections from the default space's file (D-10).
    let policy = crate::policy::space::write_new_space(p, name)?;
    let mut fields = said_fields(&said);
    fields["space"] = json!(name);
    if let Some(h) = &policy {
        fields["policy"] = json!(h);
    }
    // The copy of the default space's organisation and stage layers goes through the one write function,
    // so the limit holds it as it holds every write (R-20, D-65). Its hashes ride on the creation event.
    let copy = crate::spacefiles::new_space_copy(p);
    if copy.is_empty() {
        crate::context::record::append_to(
            p,
            &events::Scope::Workspace,
            events::Event::new("space.created", fields),
        )?;
    } else {
        crate::spacefiles::write(p, held.lock(), name, &copy, "space.created", fields)?;
    }
    if policy.is_some() {
        crate::rulefiles::accept_own(p, &crate::policy::space::file_of(p, name))?;
    }
    said.release();
    Ok(Created { said, folders })
}

/// Archive a space on the human's quoted words.
pub fn archive(cx: &mut Cx, ctx: &crate::session::Ctx, name: &str, quote: &str) -> R<Said> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    let Some(info) = reg.spaces.get(name) else {
        return Err(from_key("cli.spaces.unknown", &[("name", name)]));
    };
    if name == DEFAULT_SPACE {
        return Err(from_key("cli.spaces.default_never", &[]));
    }
    if info.archived {
        return Err(from_key("cli.spaces.already_archived", &[("name", name)]));
    }
    let open: Vec<String> = reg
        .of_space(name)
        .into_iter()
        .filter(|(_, i)| !i.archived)
        .map(|(n, _)| n)
        .collect();
    if !open.is_empty() {
        return Err(from_key(
            "cli.spaces.intents_open",
            &[("name", name), ("intents", &open.join(", "))],
        ));
    }
    let said = decide(cx, ctx, Kind::Archive, quote, name, None, true, false)?;
    let _held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let mut v = said_fields(&said);
    v["space"] = json!(name);
    crate::context::record::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new("space.archived", v),
    )?;
    said.release();
    Ok(said)
}

/// Unarchive a space on the human's quoted words.
pub fn unarchive(cx: &mut Cx, ctx: &crate::session::Ctx, name: &str, quote: &str) -> R<Said> {
    let p = &cx.project().clone();
    let reg = cx.registry_now()?.clone();
    match reg.spaces.get(name) {
        None => return Err(from_key("cli.spaces.unknown", &[("name", name)])),
        Some(i) if !i.archived => {
            return Err(from_key("cli.spaces.not_archived", &[("name", name)]))
        }
        _ => {}
    }
    let said = decide(cx, ctx, Kind::Unarchive, quote, name, None, true, false)?;
    let _held = guards::workspace(cx, &crate::strings::t("lock.step.write_workspace_log", &[]))?;
    let mut v = said_fields(&said);
    v["space"] = json!(name);
    crate::context::record::append_to(
        p,
        &events::Scope::Workspace,
        events::Event::new("space.unarchived", v),
    )?;
    said.release();
    Ok(said)
}
