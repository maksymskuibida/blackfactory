//! `bf harness check`: the project's `.claude` folder against the set this engine ships. It reads and says;
//! it changes nothing. In a linked git worktree it reads the worktree's own folder, which is the one a session there runs.

use super::{out, project_unchecked, start_dir, Args};
use crate::around::harness::{check, denies, runs_a_bf_hook, wants_from_fragment, Report, Shipped};
use crate::refusal::{refuse, R};
use crate::strings::t;
use serde_json::json;

mod data {
    include!(concat!(env!("OUT_DIR"), "/harness_data.rs"));
}

/// The set this binary ships, as the build listed it.
fn shipped() -> Shipped {
    let fragment: serde_json::Value = serde_json::from_str(data::FRAGMENT).unwrap_or_default();
    let (hooks, allow, status_line) = wants_from_fragment(&fragment);
    Shipped {
        files: data::FILES
            .iter()
            .map(|(p, h)| (p.to_string(), h.to_string()))
            .collect(),
        agents: data::AGENTS
            .iter()
            .map(|(p, text)| (p.to_string(), text.to_string()))
            .collect(),
        hooks,
        allow,
        deny: denies(&fragment),
        status_line,
        retired: data::RETIRED
            .iter()
            .map(|(p, hs)| (p.to_string(), hs.iter().map(|h| h.to_string()).collect()))
            .collect(),
    }
}

/// The hash of the file this engine ships for a path below `.claude`.
pub(crate) fn shipped_hash(path: &str) -> Option<&'static str> {
    data::FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, h)| *h)
}

/// Whether the harness under `root` is behind what this engine ships. A harness is installed there when the
/// installer left its list, when the settings run a hook of `bf`, or when a file of an older harness is there.
/// Any other folder has no harness to be behind.
pub(crate) fn out_of_date(root: &std::path::Path) -> bool {
    let dir = root.join(".claude");
    let report = check(&shipped(), &dir);
    let installed = dir.join(".bf-harness").is_file()
        || runs_a_bf_hook(&dir)
        || !report.retired_present.is_empty();
    installed && !report.current()
}

pub(crate) fn cmd_harness(args: &Args) -> R<()> {
    if args.pos.get(1).map(|x| x.as_str()) != Some("check") {
        return Err(refuse(
            t("harness.refuse.what", &[]),
            t("harness.refuse.why", &[]),
            &[&t("harness.refuse.step", &[])],
            t("harness.refuse.worked", &[]),
        ));
    }
    let p = project_unchecked(args)?;
    let want = shipped();
    let folder = crate::store::layout::own_checkout(&start_dir(args), &p.root);
    let r = check(&want, &folder.join(".claude"));
    let hooks: Vec<_> = r
        .hooks_missing
        .iter()
        .map(|h| json!({"event": h.event, "matcher": h.matcher, "command": h.command}))
        .collect();
    let v = json!({
        "folder": folder.to_string_lossy(),
        "current": r.current(),
        "files_checked": want.files.len(),
        "missing": r.missing,
        "differs": r.differs,
        "retired_present": r.retired_present,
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
    out(args, &v, || text(&want, &r, &folder));
    Ok(())
}

fn text(want: &Shipped, r: &Report, root: &std::path::Path) -> String {
    let kept = r
        .status_line_kept
        .then(|| t("harness.status_line_kept", &[]));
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
        if let Some(note) = kept {
            said.push('\n');
            said.push_str(&note);
        }
        return said;
    }
    let mut lines = vec![t("harness.not_current", &[("dir", &dir)])];
    if !r.settings_readable {
        lines.push(t("harness.settings_unreadable", &[]));
    }
    for f in &r.missing {
        lines.push(t("harness.missing", &[("path", f)]));
    }
    for f in &r.differs {
        lines.push(t("harness.differs", &[("path", f)]));
    }
    for f in &r.retired_present {
        lines.push(t("harness.retired", &[("path", f)]));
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
    lines.extend(kept);
    lines.push(t("harness.nothing_changed", &[("dir", &dir)]));
    lines.push(t("harness.reload", &[]));
    lines.join("\n")
}
