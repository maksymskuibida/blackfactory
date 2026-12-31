//! What a sync did, in words: for the command and for the end of a turn.

use super::shown_dir;
use super::sync::{Kept, Report, Short};
use crate::strings::t;

/// What a join changed, and what became of the waiting branches: the lines a sync at the end of a turn says too.
pub(crate) fn news_of(r: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(name) = &r.kept_on {
        let of = [("name", name.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.kept_on", &of));
    }
    if let Some(was) = &r.moved_from {
        let of = [("was", was.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.moved_from", &of));
    }
    if let Some(was) = &r.left_behind {
        let of = [("was", was.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.left_behind", &of));
    }
    if let Some(name) = &r.on_the_code {
        let of = [("name", name.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.on_the_code", &of));
    }
    if let Some((now, files)) = &r.in_between {
        let files = files.join(", ");
        let of = [
            ("now", now.as_str()),
            ("branch", &r.branch),
            ("files", &files),
            ("command", &r.beside_command),
        ];
        lines.push(t("sync.left_as_it_is", &of));
    }
    for was in &r.told {
        let of = [("was", was.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.moved_off", &of));
    }
    for (was, why) in &r.untold {
        let shown = super::shown_name(&r.branch);
        let of = [("was", was.as_str()), ("shown", &shown), ("why", why)];
        lines.push(t("sync.moved_off.untold", &of));
    }
    if let Some(commit) = &r.used {
        let of = [("branch", r.branch.as_str()), ("commit", commit)];
        lines.push(t("sync.used", &of));
    }
    if let Some(now) = &r.beside {
        let of = [("now", now.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.beside", &of));
        if !r.blocked.is_empty() {
            let files = r.blocked.join(", ");
            let of = [("branch", r.branch.as_str()), ("files", &files)];
            lines.push(t("sync.blocked", &of));
        }
        if !r.stays.is_empty() {
            let files = r.stays.join(", ");
            let of = [of[0], of[1], ("files", &files)];
            lines.push(t("sync.stays", &of));
        }
    }
    if !r.unfinished.is_empty() {
        lines.push(t("join.unfinished", &[("logs", &r.unfinished.join(", "))]));
    }
    lines.extend(r.kept.iter().cloned());
    lines.extend(r.short.iter().map(Short::says));
    for j in &r.joined {
        let log = j.log.as_str();
        let key = match j.lines {
            1 => "join.lines.one",
            _ => "join.lines",
        };
        lines.push(t(key, &[("log", log), ("n", &j.lines.to_string())]));
        for (old, new) in &j.ids {
            lines.push(t("join.id", &[("log", log), ("old", old), ("new", new)]));
        }
        for n in &j.verifications {
            lines.push(t(
                "join.verification",
                &[("log", log), ("n", &n.to_string())],
            ));
        }
        if let Some(gate) = &j.gate {
            lines.push(t("join.gate", &[("log", log), ("gate", gate)]));
        }
        if !j.sessions.is_empty() {
            lines.push(t(
                "join.sessions",
                &[("log", log), ("sessions", &j.sessions.join(", "))],
            ));
        }
    }
    for (branch, kept) in &r.taken {
        lines.push(match kept {
            None => t("join.taken", &[("branch", branch)]),
            Some(Kept::Refused) => t("join.taken.refused", &[("branch", branch)]),
            Some(Kept::Moved) => t("join.taken.moved", &[("branch", branch)]),
        });
    }
    for branch in &r.cleared {
        lines.push(t("join.cleared", &[("branch", branch)]));
    }
    for (branch, why) in &r.skipped {
        lines.push(t("join.skipped", &[("branch", branch), ("why", why)]));
    }
    for branch in &r.known {
        lines.push(t("join.known", &[("branch", branch)]));
    }
    if !r.solved.is_empty() {
        lines.push(t("join.solved", &[("files", &r.solved.join(", "))]));
    }
    if let Some(w) = &r.waits {
        if let Some(why) = &w.why {
            lines.push(t("join.waits.why", &[("remote", &r.remote), ("why", why)]));
        }
        lines.push(t("join.waits", &[("branch", &w.branch)]));
        if !w.replaced.is_empty() {
            let files = w.replaced.join(", ");
            let of = [
                ("files", files.as_str()),
                ("commit", &w.was),
                ("state", &r.branch),
            ];
            lines.push(t("join.waits.replaced", &of));
        }
    }
    lines
}

/// What became of the rule files.
pub(crate) fn rules_of(r: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    if !r.rules_came.is_empty() {
        lines.push(t("sync.rules_came", &[("files", &r.rules_came.join(", "))]));
    }
    for path in &r.rules_held {
        let shown = shown_dir(path.as_ref());
        let key = match r.rules_update.contains(path) {
            true => "rulefiles.sync.update",
            false => "rulefiles.sync.held",
        };
        lines.push(t(key, &[("path", path), ("shown", &shown)]));
    }
    if let Some(path) = &r.rules_part {
        lines.push(t("rulefiles.sync.part", &[("path", path)]));
    }
    if !r.rules_back.is_empty() {
        let files = r.rules_back.join(", ");
        lines.push(t("rulefiles.sync.back", &[("files", &files)]));
    }
    if !r.rules_closed.is_empty() {
        let files = r.rules_closed.join(", ");
        lines.push(t("rulefiles.sync.closed", &[("files", &files)]));
    }
    lines
}
