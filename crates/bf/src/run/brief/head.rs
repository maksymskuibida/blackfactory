//! The head of a brief (C-30, R-83): the role, the kind of work, the skills of its batch for the task,
//! the review guide of a reviewer or auditor kind and the note section the kind allows.
//!
//! The head comes from the kind table and the key of the work alone. `stamp` writes it into the brief of
//! a key, `text` gives it for the claim to print, and `missing` tells the claim what to do when the brief
//! is not written yet. The head is written only in a project whose installed harness is the new one: its
//! skill paths exist only there, and with the old harness every brief stays as at the base (D-201).

use crate::refusal::{refuse_owned, R};
use crate::roles::kinds::{self, KeyKind};
use crate::roles::{self, DESIGN};
use crate::store::{s, str_list, Project};
use crate::strings::t;
use crate::{gates, knowledge, plan, util};
use std::path::PathBuf;

/// The kind of a key and its brief file, in a project of the new harness; nothing for the old harness
/// and for a key of no kind.
fn kind_of(p: &Project, key: &str) -> Option<KeyKind> {
    if !kinds::new_harness(p) {
        return None;
    }
    kinds::of_key(p, key)
}

/// The task a key names, which picks the skills of a batch that serve one task only: the stage of a
/// stage designer, the kind of a design review, `amendment` for an amendment's designer and the first
/// design gate not passed for the designer of the design stage. Empty when the key names none.
fn task_of(p: &Project, parts: &[&str]) -> String {
    match parts {
        [_, "design-reviewer", review] => review.to_string(),
        [_, "audit", _] => String::new(),
        [_, _, stage] => stage.to_string(),
        [subject, "designer"] if roles::is_amendment(subject) => "amendment".to_string(),
        [subject, "designer"] if *subject == DESIGN => crate::events::replay(p)
            .map(|st| gates::first_unpassed_design_gate(&st).to_string())
            .unwrap_or_default(),
        _ => String::new(),
    }
}

/// The installed path of a skill, relative to the project.
fn skill_path(skill: &str) -> String {
    t("brief_head.skill_path", &[("skill", skill)])
}

/// The files of the work a key names, for the entries of the note on them: the files of a unit, or of
/// the units of a checkpoint. Empty for any other subject.
fn files_of(p: &Project, subject: &str) -> Vec<String> {
    let Ok(pl) = plan::load(p) else {
        return Vec::new();
    };
    if let Some(u) = pl.unit(subject) {
        return str_list(u, "files");
    }
    if pl.checkpoint(subject).is_none() {
        return Vec::new();
    }
    let mut files: Vec<String> = Vec::new();
    for u in pl.units.iter().filter(|u| s(u, "checkpoint") == subject) {
        for f in str_list(u, "files") {
            if !files.contains(&f) {
                files.push(f);
            }
        }
    }
    files
}

/// The head of the work `key` names, with the note section when `with_note` and the kind allows it.
fn build(p: &Project, key: &str, kk: &KeyKind, with_note: bool) -> String {
    let parts: Vec<&str> = key.split(':').collect();
    let kind = kk.kind;
    let task = task_of(p, &parts);
    let mut body = format!(
        "## {}\n\n{}\n\n{}\n\n",
        t("brief_head.title", &[]),
        t(
            "brief_head.role",
            &[("role", kind.role), ("kind", kind.name)]
        ),
        t("brief_head.skills", &[])
    );
    for name in kind.skills_for(&task) {
        body.push_str(&t("brief_head.skill", &[("path", &skill_path(name))]));
        body.push('\n');
    }
    body.push('\n');
    if let Some(guide) = kind.guide {
        let path = skill_path(guide);
        let review = parts.get(2).filter(|_| parts[1] == "design-reviewer");
        let line = match review {
            Some(r) => t("brief_head.guide_part", &[("path", &path), ("review", r)]),
            None => t("brief_head.guide", &[("path", &path)]),
        };
        body.push_str(&line);
        body.push_str("\n\n");
    }
    if with_note && kind.note && !p.layout.is_flat() {
        body.push_str(&knowledge::note_section(p, &files_of(p, parts[0])));
    }
    format!(
        "{}\n{body}{}\n\n",
        t("brief_head.begin", &[]),
        t("brief_head.end", &[])
    )
}

/// The head of the work a token key names, the note section included when the kind's row allows it.
/// None in a project of the old harness and for a key of no kind.
pub fn text(p: &Project, key: &str) -> Option<String> {
    let kk = kind_of(p, key)?;
    Some(build(p, key, &kk, true))
}

/// Where a head goes: the top of the brief, or right below the human-absent block when the brief opens
/// with one, so that the block's own check of the first line still finds it.
fn head_place(text: &str) -> usize {
    let (begin, end) = (t("absent_briefs.begin", &[]), t("absent_briefs.end", &[]));
    if !text.starts_with(&begin) {
        return 0;
    }
    match text.find(&end) {
        Some(at) => {
            let stop = at + end.len();
            stop + (text.len() - stop - text[stop..].trim_start_matches('\n').len())
        }
        None => 0,
    }
}

/// The text without the head at the head's place: a head begins right there, and a pair of marks
/// quoted anywhere else in the body is left whole.
fn without_head(text: &str) -> String {
    let (begin, end) = (t("brief_head.begin", &[]), t("brief_head.end", &[]));
    let at = head_place(text);
    if !text[at..].starts_with(&begin) {
        return text.to_string();
    }
    let Some(close) = text[at..].find(&end) else {
        return text.to_string();
    };
    let stop = at + close + end.len();
    let rest = text[stop..].trim_start_matches('\n');
    format!("{}{rest}", &text[..at])
}

/// A brief's text without its head, for a brief that quotes another brief: the quoted head would tell the
/// reader of the quoting brief to load the quoted work's skills, and would carry that kind's note.
pub fn strip(text: &str) -> String {
    without_head(text)
}

/// The text of a brief outside the `<details>` blocks, where it quotes other briefs: the headings of
/// a quoted brief are not the brief's own.
fn own_text(text: &str) -> String {
    let mut depth = 0usize;
    let mut out = String::new();
    for line in text.lines() {
        let l = line.trim_start();
        if l.starts_with("<details") {
            depth += 1;
        }
        if depth == 0 {
            out.push_str(line);
            out.push('\n');
        }
        if l.contains("</details>") {
            depth = depth.saturating_sub(1);
        }
    }
    out
}

/// Writes the head into the brief file of the key: at the top, or below the human-absent block. A head
/// already there is replaced, so a second stamp leaves one head. Nothing is written for a project of the
/// old harness, for a key of no kind or no brief file, or when the brief is not written yet.
pub fn stamp(p: &Project, key: &str) -> R<()> {
    let Some(kk) = kind_of(p, key) else {
        return Ok(());
    };
    let Some(file) = &kk.brief else {
        return Ok(());
    };
    let path = p.briefs_dir().join(file);
    let Ok(old) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let rest = without_head(&old);
    // Some writers push the note section themselves, and the head then leaves it out.
    let heading = format!("## {}", t("knowledge.brief.heading", &[]));
    let has_note = own_text(&rest).lines().any(|l| l.trim_end() == heading);
    let head = build(p, key, &kk, !has_note);
    let at = head_place(&rest);
    let out = format!("{}{head}{}", &rest[..at], &rest[at..]);
    if out != old {
        util::atomic_write(&path, out.as_bytes())?;
    }
    Ok(())
}

/// What the claim does for a key whose brief file is not written yet:
///
/// - a key whose brief `bf brief` writes: the head, the brief's path and that command;
/// - a key whose brief only the conductor writes (a design review key, a stage designer's key): the
///   four-part refusal, which says the conductor writes that brief before it starts the agent;
/// - a key that names no brief file (a judge's): the head alone.
///
/// None in a project of the old harness and for a key of no kind.
pub fn missing(p: &Project, key: &str) -> R<Option<String>> {
    let Some(kk) = kind_of(p, key) else {
        return Ok(None);
    };
    let head = build(p, key, &kk, true);
    let Some(file) = &kk.brief else {
        return Ok(Some(head));
    };
    let path: PathBuf = p.briefs_dir().join(file);
    let shown = path.display().to_string();
    let parts: Vec<&str> = key.split(':').collect();
    let command = match parts.as_slice() {
        [subject, "audit", check] => t(
            "brief_head.command.audit",
            &[
                ("subject", subject),
                ("role", kk.kind.name),
                ("check", check),
            ],
        ),
        [_, "design-reviewer", _] => return Err(conductor(key, &shown, "design_reviewer")),
        [_, _, _] => return Err(conductor(key, &shown, "stage")),
        [subject, role] => {
            // The knowledge writer's brief is a brief of the design stage.
            let subject = if *role == knowledge::ROLE {
                DESIGN
            } else {
                subject
            };
            t(
                "brief_head.command.brief",
                &[("subject", subject), ("role", role)],
            )
        }
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "{head}{}\n{}\n",
        t("brief_head.missing.path", &[("path", &shown)]),
        t("brief_head.missing.command", &[("command", &command)])
    )))
}

/// The refusal for a brief the conductor writes.
fn conductor(key: &str, path: &str, which: &str) -> crate::refusal::Fail {
    let what = t(&format!("brief_head.conductor.what.{which}"), &[]);
    let parts: Vec<&str> = key.split(':').collect();
    let command = t(
        &format!("brief_head.conductor.command.{which}"),
        &[
            ("subject", parts[0]),
            ("role", parts[1]),
            ("stage", parts[2]),
        ],
    );
    refuse_owned(
        t("brief_head.conductor.refused", &[("key", key)]),
        t(
            "brief_head.conductor.because",
            &[("what", &what), ("command", &command)],
        ),
        vec![
            t("brief_head.conductor.do_this.1", &[("path", path)]),
            t("brief_head.conductor.do_this.2", &[]),
        ],
        t("brief_head.conductor.worked_when", &[("path", path)]),
    )
}
