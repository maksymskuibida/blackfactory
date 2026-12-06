//! `bf preset`: the legal presets. A preset is one data file per document and language in a
//! `presets/` folder: `<kind>.<language>.toml` with the title, the draft mark, the named blanks and
//! the body. `bf preset list` shows them; `bf preset fill <kind> <language> <values-file> [<out>]`
//! fills the blanks from a JSON or TOML file of values and writes a draft that always carries the
//! draft mark at the top and at the end. A new document or language is a new file; no engine code
//! changes (R-21, C-10).
//!
//! Where the presets are looked up, in this order: `presets/` beside the running engine (and one or
//! two folders above it), the folder named by `BF_PRESETS_DIR`, and `presets/` in the current
//! folder and the folders above it up to the repository root (the first folder with `.git`; with
//! none, the current folder only). The first file for a kind and language wins and a later file for
//! the same kind and language is refused as invalid, so a file elsewhere cannot replace a shipped
//! preset. A file whose kind and language do not match its name is refused, and so is a draft mark
//! that does not say DRAFT or ENTWURF. `fill` prints the file it used.

use crate::refusal::{err, refuse, R};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// One preset, read and checked.
struct Preset {
    kind: String,
    language: String,
    title: String,
    draft_mark: String,
    blanks: Vec<(String, String)>,
    body: String,
    file: PathBuf,
    /// True when the file is one of the presets that ship with the engine.
    shipped: bool,
}

/// The folders to read, each with whether it holds the presets that ship with the engine. The
/// shipped folders come first and win: a later file for the same kind and language is refused, so
/// a file elsewhere cannot replace a shipped preset.
fn search_dirs() -> Vec<(PathBuf, bool)> {
    let mut v: Vec<(PathBuf, bool)> = vec![];
    // Shipped: `presets/` beside the running program, one and two folders above it (a source
    // checkout has them above `target/`; an installation can put them beside `bin/`). Never
    // further up, and never above a repository root.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for a in dir.ancestors().take(3) {
                v.push((a.join("presets"), true));
                if a.join(".git").exists() {
                    break;
                }
            }
        }
    }
    if let Ok(d) = std::env::var("BF_PRESETS_DIR") {
        if !d.trim().is_empty() {
            v.push((PathBuf::from(d), false));
        }
    }
    // The project's own folder: the current folder and the folders above it, up to and including
    // the repository root (the first folder that holds `.git`), and never above it. With no
    // repository root, only the current folder.
    if let Ok(c) = std::env::current_dir() {
        let mut up: Vec<PathBuf> = vec![];
        let mut rooted = false;
        for a in c.ancestors() {
            up.push(a.join("presets"));
            if a.join(".git").exists() {
                rooted = true;
                break;
            }
        }
        if !rooted {
            up.truncate(1);
        }
        v.extend(up.into_iter().map(|p| (p, false)));
    }
    let mut seen = BTreeSet::new();
    v.retain(|(p, _)| seen.insert(p.clone()));
    v
}

fn is_blank_name(n: &str) -> bool {
    !n.is_empty()
        && n.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
}

/// The names written as `{{NAME}}` in a text, in order of first use.
fn placeholders(body: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let mut rest = body;
    while let Some(i) = rest.find("{{") {
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(j) => {
                let name = after[..j].trim().to_string();
                if !out.contains(&name) {
                    out.push(name);
                }
                rest = &after[j + 2..];
            }
            None => break,
        }
    }
    out
}

fn load(path: &Path) -> Result<Preset, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| strings::t("sweep_core.preset.load.1", &[("e", &e.to_string())]))?;
    let v: toml::Table = text
        .parse::<toml::Table>()
        .map_err(|e| strings::t("sweep_core.preset.load.2", &[("e", &e.to_string())]))?;
    let get = |k: &str| -> Result<String, String> {
        match v.get(k).and_then(|x| x.as_str()).map(|x| x.trim()) {
            Some(x) if !x.is_empty() => Ok(x.to_string()),
            _ => Err(strings::t(
                "sweep_core.preset.load.3",
                &[("k", &k.to_string())],
            )),
        }
    };
    let kind = get("kind")?;
    let language = get("language")?;
    let expected = format!("{kind}.{language}");
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if stem != expected {
        return Err(strings::t(
            "sweep_core.preset.load.4",
            &[
                ("stem", &stem.to_string()),
                ("kind", &kind.to_string()),
                ("language", &language.to_string()),
                ("expected", &expected.to_string()),
            ],
        ));
    }
    let title = get("title")?;
    let draft_mark = get("draft_mark")?;
    let upper = draft_mark.to_uppercase();
    if !(upper.contains("DRAFT") || upper.contains("ENTWURF")) {
        return Err(strings::t("sweep_core.preset.load.5", &[]).into());
    }
    let body = get("body")?;
    let mut blanks = vec![];
    if let Some(arr) = v.get("blanks").and_then(|x| x.as_array()) {
        for b in arr {
            let name = b.get("name").and_then(|x| x.as_str()).unwrap_or("").trim();
            if !is_blank_name(name) {
                return Err(strings::t(
                    "sweep_core.preset.load.6",
                    &[("name", &name.to_string())],
                ));
            }
            let hint = b.get("hint").and_then(|x| x.as_str()).unwrap_or("").trim();
            blanks.push((name.to_string(), hint.to_string()));
        }
    }
    let declared: BTreeSet<&str> = blanks.iter().map(|b| b.0.as_str()).collect();
    if declared.len() != blanks.len() {
        return Err(strings::t("sweep_core.preset.load.7", &[]).into());
    }
    for p in placeholders(&format!("{title}\n{body}")) {
        if !declared.contains(p.as_str()) {
            return Err(strings::t(
                "sweep_core.preset.load.8",
                &[("p", &p.to_string())],
            ));
        }
    }
    Ok(Preset {
        kind,
        language,
        title,
        draft_mark,
        blanks,
        body,
        file: path.to_path_buf(),
        shipped: false,
    })
}

/// Every preset found, and every file that is not a valid preset.
fn scan() -> (Vec<Preset>, Vec<Value>) {
    let mut found: BTreeMap<(String, String), Preset> = BTreeMap::new();
    let mut bad = vec![];
    for (d, shipped) in search_dirs() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        let mut files: Vec<PathBuf> = rd
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
            .collect();
        files.sort();
        for f in files {
            match load(&f) {
                Ok(mut p) => {
                    p.shipped = shipped;
                    match found.entry((p.kind.clone(), p.language.clone())) {
                        Entry::Vacant(e) => {
                            e.insert(p);
                        }
                        Entry::Occupied(e) if e.get().file == p.file => {}
                        Entry::Occupied(e) => bad.push(json!({
                            "file": f.display().to_string(),
                            "problem": strings::t("sweep_core.preset.scan.1", &[("kind", &p.kind.to_string()), ("language", &p.language.to_string()), ("v3", &e.get().file.display().to_string())])
                        })),
                    }
                }
                Err(why) => bad.push(json!({"file": f.display().to_string(), "problem": why})),
            }
        }
    }
    (found.into_values().collect(), bad)
}

fn list() -> R<Value> {
    let (ps, bad) = scan();
    let items: Vec<Value> = ps
        .iter()
        .map(|p| {
            json!({
                "kind": p.kind, "language": p.language, "title": p.title,
                "blanks": p.blanks.iter().map(|b| json!({"name": b.0, "hint": b.1})).collect::<Vec<_>>(),
                "file": p.file.display().to_string(),
            })
        })
        .collect();
    Ok(json!({"presets": items, "invalid": bad}))
}

fn read_values(path: &str) -> R<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).map_err(|e| {
        err(strings::t(
            "sweep_core.preset.read_values.1",
            &[("path", &path.to_string()), ("e", &e.to_string())],
        ))
    })?;
    let v: Value = if path.ends_with(".toml") {
        let t: toml::Table = text.parse::<toml::Table>().map_err(|e| {
            err(strings::t(
                "sweep_core.preset.read_values.2",
                &[("path", &path.to_string()), ("e", &e.to_string())],
            ))
        })?;
        serde_json::to_value(t)?
    } else {
        serde_json::from_str(&text).map_err(|e| {
            err(strings::t(
                "sweep_core.preset.read_values.3",
                &[("path", &path.to_string()), ("e", &e.to_string())],
            ))
        })?
    };
    let Some(o) = v.as_object() else {
        return Err(err(strings::t(
            "sweep_core.preset.read_values.4",
            &[("path", &path.to_string())],
        )));
    };
    let mut m = BTreeMap::new();
    for (k, x) in o {
        let s = match x {
            Value::String(s) => s.clone(),
            Value::Number(_) | Value::Bool(_) => x.to_string(),
            _ => {
                return Err(err(strings::t(
                    "sweep_core.preset.read_values.5",
                    &[("k", &k.to_string()), ("path", &path.to_string())],
                )))
            }
        };
        m.insert(k.clone(), s);
    }
    Ok(m)
}

/// Fill the body in one pass: a value that itself holds `{{` is not filled again.
fn fill_body(body: &str, vals: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 2..];
        match after.find("}}") {
            Some(j) => {
                let name = after[..j].trim();
                out.push_str(vals.get(name).map(|x| x.as_str()).unwrap_or(""));
                rest = &after[j + 2..];
            }
            None => {
                out.push_str(&rest[i..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn fill(project: &crate::store::Project, rest: &[String]) -> R<Value> {
    let need = |i: usize, what: &str| -> R<&str> {
        rest.get(i).map(|x| x.as_str()).ok_or_else(|| {
            refuse(
                &strings::t("sweep_core.preset.fill.1", &[]),
                strings::t("sweep_core.preset.fill.2", &[("what", &what.to_string())]),
                &[&strings::t("sweep_core.preset.fill.3", &[])],
                &strings::t("sweep_core.preset.fill.4", &[]),
            )
        })
    };
    let kind = need(0, &strings::t("sweep_core.preset.fill.11", &[]))?;
    let lang = need(1, &strings::t("sweep_core.preset.fill.12", &[]))?;
    let values = need(2, &strings::t("sweep_core.preset.fill.13", &[]))?;
    let (ps, bad) = scan();
    let Some(p) = ps.iter().find(|p| p.kind == kind && p.language == lang) else {
        let mut why = strings::t(
            "sweep_core.preset.fill.14",
            &[("kind", &kind.to_string()), ("lang", &lang.to_string())],
        );
        if !bad.is_empty() {
            why.push_str(&strings::t(
                "sweep_core.preset.fill.15",
                &[("len", &bad.len().to_string())],
            ));
        }
        return Err(refuse(
            strings::t(
                "sweep_core.preset.fill.5",
                &[("kind", &kind.to_string()), ("lang", &lang.to_string())],
            ),
            why,
            &[&strings::t("sweep_core.preset.fill.6", &[])],
            &strings::t("sweep_core.preset.fill.7", &[]),
        ));
    };
    let vals = read_values(values)?;
    let missing: Vec<&str> = p
        .blanks
        .iter()
        .map(|b| b.0.as_str())
        .filter(|n| vals.get(*n).is_none_or(|v| v.trim().is_empty()))
        .collect();
    if !missing.is_empty() {
        return Err(refuse(
            strings::t(
                "sweep_core.preset.fill.5",
                &[("kind", &kind.to_string()), ("lang", &lang.to_string())],
            ),
            strings::t(
                "sweep_core.preset.fill.8",
                &[("v1", &missing.join(", ").to_string())],
            ),
            &[&strings::t("sweep_core.preset.fill.9", &[])],
            &strings::t("sweep_core.preset.fill.10", &[]),
        ));
    }
    let text = format!(
        "{mark}\n\n# {title}\n\n{body}\n\n{mark}\n",
        mark = p.draft_mark,
        title = fill_body(&p.title, &vals),
        body = fill_body(&p.body, &vals).trim_end()
    );
    let mut out = json!({
        "kind": p.kind, "language": p.language, "draft": true, "draft_mark": p.draft_mark,
        "source": p.file.display().to_string(), "shipped": p.shipped,
    });
    if let Some(o) = rest.get(3) {
        let target = draft_path(&project.drafts_dir(), o)?;
        util::atomic_write(&target, text.as_bytes())?;
        out["written"] = json!(o);
        out["path"] = json!(target.display().to_string());
    } else {
        out["text"] = json!(text);
    }
    Ok(out)
}

/// Where the out file of `bf preset fill` goes: inside `.bf/drafts/` of the project, never anywhere
/// else. A bare file name is placed there; a path must resolve (links followed) to a place inside
/// it.
fn draft_path(dir: &Path, out: &str) -> R<PathBuf> {
    let refused = |why: String| {
        refuse(
            strings::t(
                "sweep_core.preset.draft_path.1",
                &[("out", &out.to_string())],
            ),
            why,
            &[&strings::t("sweep_core.preset.draft_path.2", &[])],
            &strings::t("sweep_core.preset.draft_path.3", &[]),
        )
    };
    let given = Path::new(out);
    let cand = if given.components().count() == 1 {
        dir.join(given)
    } else if given.is_absolute() {
        given.to_path_buf()
    } else {
        std::env::current_dir()?.join(given)
    };
    if cand
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(refused(
            strings::t("sweep_core.preset.draft_path.4", &[]).into(),
        ));
    }
    fs::create_dir_all(dir)?;
    let real_dir = fs::canonicalize(dir)?;
    // Resolve the deepest part of the path that exists, then put the rest back.
    let mut existing = cand.clone();
    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    while !existing.exists() && fs::symlink_metadata(&existing).is_err() {
        match (
            existing.file_name().map(|n| n.to_os_string()),
            existing.parent(),
        ) {
            (Some(n), Some(par)) => {
                tail.push(n);
                existing = par.to_path_buf();
            }
            _ => break,
        }
    }
    let mut real = fs::canonicalize(&existing)?;
    for n in tail.iter().rev() {
        real.push(n);
    }
    if real == real_dir || !real.starts_with(&real_dir) {
        return Err(refused(
            strings::t("sweep_core.preset.draft_path.5", &[]).into(),
        ));
    }
    Ok(real)
}

/// Entry point of `bf preset <sub> ...` from the folder alone.
pub fn run(sub: &str, rest: &[String]) -> R<Value> {
    let raw: Vec<String> = std::env::args().collect();
    let start = match raw.iter().position(|a| a == "-C") {
        Some(i) if i + 1 < raw.len() => PathBuf::from(&raw[i + 1]),
        _ => std::env::current_dir()?,
    };
    run_in(&crate::store::Project::discover(&start)?, sub, rest)
}

/// The same on the project the command opened, so the flags that name the
/// intent are honoured and a draft lands in that intent's `.bf/drafts/`.
pub fn run_in(p: &crate::store::Project, sub: &str, rest: &[String]) -> R<Value> {
    match sub {
        "list" | "" => list(),
        "fill" => fill(p, rest),
        _ => Err(refuse(
            strings::t("sweep_core.preset.run_in.1", &[("sub", &sub.to_string())]),
            &strings::t("sweep_core.preset.run_in.2", &[]),
            &[&strings::t("sweep_core.preset.run_in.3", &[])],
            &strings::t("sweep_core.preset.run_in.4", &[]),
        )),
    }
}
