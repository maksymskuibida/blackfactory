//! `bf harness check`: the project's `.claude` folder against the set this engine ships. It reads and says;
//! it changes nothing. In a linked git worktree it reads the worktree's own folder, which is the one a session there runs.

use super::{out, project_unchecked, start_dir, Args};
use crate::around::harness::{check, shipped, Report, Shipped};
use crate::base::shipped::data;
use crate::refusal::{refuse, R};
use crate::strings::t;
use serde_json::json;

pub(crate) fn cmd_harness(args: &Args) -> R<()> {
    if args.pos.get(1).map(|x| x.as_str()) != Some("check") {
        return Err(refuse(
            t("harness.refuse.what", &[]),
            t("harness.refuse.why", &[]),
            &[&t("harness.refuse.step", &[])],
            t("harness.refuse.worked", &[]),
        ));
    }
    let p = match project_unchecked(args) {
        Ok(p) => p,
        // The installer asks in a folder that is no factory yet too.
        Err(_) if args.has("files") && args.has("json") => {
            let mut v = json!({});
            built_in(&shipped(), &mut v);
            out(args, &v, String::new);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let want = shipped();
    let folder = crate::store::layout::own_checkout(&start_dir(args), &p.root);
    let r = check(&want, &folder.join(".claude"));
    let no_guard = super::views_cmd::without_guard(args, &p);
    let settings = folder.join(".claude/settings.json");
    let hooks: Vec<_> = r
        .hooks_missing
        .iter()
        .map(|h| json!({"event": h.event, "matcher": h.matcher, "command": h.command}))
        .collect();
    let mut v = json!({
        "folder": folder.to_string_lossy(),
        "current": r.current(),
        "settings_file": settings.to_string_lossy(),
        "guard": no_guard,
        "files_checked": want.files.len(),
        "missing": r.missing,
        "differs": r.differs,
        "changed_by_hand": r.by_hand,
        "kept": r.kept,
        "retired_present": r.retired_present,
        "old_panel": r.old_panel,
        "hooks_missing": hooks,
        "hooks_short_limit": r.hooks_short
            .iter()
            .map(|(h, have)| json!({"event": h.event, "command": h.command, "limit": have, "wanted": h.timeout}))
            .collect::<Vec<_>>(),
        "allow_missing": r.allow_missing,
        "deny_missing": r.deny_missing,
        "status_line_missing": r.status_line_missing,
        "settings_readable": r.settings_readable,
    });
    if args.has("files") {
        built_in(&want, &mut v);
    }
    out(args, &v, || {
        let read = t(
            "harness.settings_file",
            &[("path", &settings.to_string_lossy())],
        );
        let lines = [text(&want, &r, &folder), read].into_iter().chain(no_guard);
        lines.collect::<Vec<_>>().join("\n")
    });
    Ok(())
}

/// What the installer goes by and not by its own folder: the files of this engine, by which it knows its folder for the one
/// the engine was built from, and every text that a release shipped, by which it knows whose an installed file is.
fn built_in(want: &Shipped, v: &mut serde_json::Value) {
    let files = want.files.iter();
    v["files"] = files.map(|(p, h)| (p.clone(), json!(h))).collect();
    let lists = data::LISTS.iter();
    v["lists"] = lists.map(|(p, h)| (p.to_string(), json!(h))).collect();
    let released = data::RELEASED.iter();
    v["released"] = released.map(|(p, h)| (p.to_string(), json!(h))).collect();
    let retired = data::RETIRED.iter();
    v["retired"] = retired.map(|(p, h)| (p.to_string(), json!(h))).collect();
}

fn text(want: &Shipped, r: &Report, root: &std::path::Path) -> String {
    let mut kept: Vec<String> = Vec::new();
    if !r.kept.is_empty() {
        kept.push(t("harness.kept", &[("files", &r.kept.join(", "))]));
    }
    if r.status_line_kept {
        kept.push(t("harness.status_line_kept", &[]));
    }
    let dir = crate::remote::shown_dir(root);
    if r.current() {
        let mut said = t(
            "harness.current",
            &[
                ("dir", &dir),
                ("files", &want.files.len().to_string()),
                ("hooks", &want.hooks.len().to_string()),
            ],
        );
        for note in kept {
            said.push('\n');
            said.push_str(&note);
        }
        return said;
    }
    let mut lines = vec![t("harness.not_current", &[("dir", &dir)])];
    if !r.settings_readable {
        lines.push(t("harness.settings_unreadable", &[]));
    }
    for (key, files) in [
        ("harness.missing", &r.missing),
        ("harness.differs", &r.differs),
        ("harness.retired", &r.retired_present),
    ] {
        for f in files {
            let line = t(key, &[("path", f)]);
            lines.push(match r.by_hand.contains(f) {
                true => [line, t("harness.by_hand", &[])].join(" "),
                false => line,
            });
        }
    }
    for h in &r.hooks_missing {
        let matcher = if h.matcher.is_empty() {
            t("harness.matcher.any", &[])
        } else {
            h.matcher.clone()
        };
        lines.push(t(
            "harness.hook_missing",
            &[
                ("event", &h.event),
                ("command", &h.command),
                ("matcher", &matcher),
            ],
        ));
    }
    for (h, have) in &r.hooks_short {
        lines.push(t(
            "harness.hook_short",
            &[
                ("event", &h.event),
                ("command", &h.command),
                ("have", &have.to_string()),
                ("want", &h.timeout.unwrap_or(0).to_string()),
            ],
        ));
    }
    for a in &r.allow_missing {
        lines.push(t("harness.allow_missing", &[("rule", a)]));
    }
    for rule in &r.deny_missing {
        lines.push(t("harness.deny_missing", &[("rule", rule)]));
    }
    if r.status_line_missing {
        lines.push(t(
            "harness.status_line_missing",
            &[("command", want.status_line.as_deref().unwrap_or(""))],
        ));
    }
    if !r.old_panel.is_empty() {
        let files = r.old_panel.join(", ");
        lines.push(t("harness.old_panel", &[("files", &files)]));
    }
    lines.extend(kept);
    if r.needs_no_update() {
        lines.push(t("harness.nothing_changed", &[]));
        return lines.join("\n");
    }
    lines.push(t("harness.nothing_changed", &[]));
    lines.push(t("harness.update", &[("dir", &dir)]));
    lines.push(t("harness.reload", &[]));
    lines.join("\n")
}
