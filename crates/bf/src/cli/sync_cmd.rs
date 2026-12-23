//! `bf sync` and `bf sync --check`: the factory's own files to the remote and back.

use super::{out, Args};
use crate::refusal::R;
use crate::remote::compare::{self, Behind};
use crate::remote::notice;
use crate::remote::own::Kind;
use crate::remote::shown_dir;
use crate::remote::sync::{self, Ask, Report};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub(crate) fn cmd_sync(args: &Args, cx: &mut Cx) -> R<()> {
    if notice::asks_to_look(args) {
        return check(args, cx.project());
    }
    let json_out = args.has("json");
    let ask = Ask {
        waiting: args.has("waiting"),
        solved: args.flag("solved").map(str::to_string),
    };
    let mut others = Vec::new();
    let report = sync::run_to(cx, ask, &mut |subjects| {
        // Said before the push, so the person sees it even when the push then fails.
        if !json_out {
            println!("{}", t("sync.push.also", &[]));
            for s in subjects {
                println!("  {s}");
            }
        }
        others = subjects.to_vec();
    })?;
    out(args, &value_of(&report, &others), || text_of(&report));
    Ok(())
}

fn counts(of: &BTreeMap<Kind, usize>) -> String {
    if of.is_empty() {
        return t("sync.nothing", &[]);
    }
    of.iter()
        .map(|(kind, n)| {
            let label = t(&format!("sync.kind.{}", kind.key()), &[]);
            t("sync.count", &[("kind", &label), ("n", &n.to_string())])
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn counts_value(of: &BTreeMap<Kind, usize>) -> Value {
    Value::Object(
        of.iter()
            .map(|(kind, n)| (kind.key().to_string(), json!(n)))
            .collect::<Map<_, _>>(),
    )
}

fn value_of(r: &Report, also_pushed: &[String]) -> Value {
    json!({
        "remote": r.remote,
        "branch": r.branch,
        "commit": r.commit,
        "named_state_branch": r.named,
        "went": counts_value(&r.went),
        "came": counts_value(&r.came),
        "rules_came": r.rules_came,
        "rules_held": r.rules_held,
        "rules_part": r.rules_part,
        "rules_back": r.rules_back,
        "rules_closed": r.rules_closed,
        "left_out": r.left_out
            .iter()
            .map(|l| json!({"path": l.path, "restore": l.restore, "only_here": l.own}))
            .collect::<Vec<_>>(),
        "ignored": r.ignored,
        "also_pushed": also_pushed,
        "first_push": r.first_push,
        "joined": r.joined
            .iter()
            .map(|j| json!({
                "log": j.log,
                "lines": j.lines,
                "ids": j.ids.iter().map(|(a, b)| json!({"was": a, "is": b})).collect::<Vec<_>>(),
                "verifications": j.verifications,
                "final_gate": j.gate,
                "sessions": j.sessions,
            }))
            .collect::<Vec<_>>(),
        "taken": r.taken.iter().map(|(b, why)| json!({"branch": b, "kept": why})).collect::<Vec<_>>(),
        "skipped": r.skipped.iter().map(|(b, why)| json!({"branch": b, "why": why})).collect::<Vec<_>>(),
        "waiting_known": r.known,
        "solved": r.solved,
        "unfinished": r.unfinished,
        "beside": r.beside,
        "stays": r.stays,
        "waits": r.waits.as_ref().map(|w| json!({"branch": w.branch, "why": w.why,
            "replaced": w.replaced, "was": w.was})),
    })
}

/// What a join changed, and what became of the waiting branches: the lines a sync at the end of a turn says too.
pub(crate) fn news_of(r: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(now) = &r.beside {
        let of = [("now", now.as_str()), ("branch", &r.branch)];
        lines.push(t("sync.beside", &of));
        if !r.stays.is_empty() {
            let files = r.stays.join(", ");
            let of = [of[0], of[1], ("files", &files)];
            lines.push(t("sync.stays", &of));
        }
    }
    if !r.unfinished.is_empty() {
        lines.push(t("join.unfinished", &[("logs", &r.unfinished.join(", "))]));
    }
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
            Some(why) => t("join.taken_kept", &[("branch", branch), ("why", why)]),
        });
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

fn text_of(r: &Report) -> String {
    let to = r.waits.as_ref().map_or(&r.branch, |w| &w.branch);
    let went_to = format!("{}/{to}", r.remote);
    let remote = format!("{}/{}", r.remote, r.branch);
    let mut lines = Vec::new();
    if r.named {
        lines.push(t("sync.named", &[("branch", &r.branch)]));
    }
    lines.push(t(
        "sync.went",
        &[("remote", &went_to), ("counts", &counts(&r.went))],
    ));
    lines.push(t(
        "sync.came",
        &[("remote", &remote), ("counts", &counts(&r.came))],
    ));
    lines.extend(news_of(r));
    lines.extend(rules_of(r));
    for l in &r.left_out {
        let n = l.own.to_string();
        let of = [
            ("path", l.path.as_str()),
            ("command", &l.restore),
            ("n", &n),
        ];
        let key = match l.own {
            0 => "sync.left_out",
            _ => "sync.left_out.only_here",
        };
        lines.push(t(key, &of));
    }
    if !r.ignored.is_empty() {
        lines.push(t("sync.ignored", &[("files", &r.ignored.join(", "))]));
    }
    if r.first_push {
        lines.push(t("sync.notice.leak", &[("remote", &r.remote)]));
    }
    lines.push(t(
        "sync.at",
        &[("commit", &r.commit), ("branch", &r.branch)],
    ));
    lines.join("\n")
}

/// What became of the rule files.
pub(crate) fn rules_of(r: &Report) -> Vec<String> {
    let mut lines = Vec::new();
    if !r.rules_came.is_empty() {
        lines.push(t("sync.rules_came", &[("files", &r.rules_came.join(", "))]));
    }
    for path in &r.rules_held {
        let shown = shown_dir(path.as_ref());
        lines.push(t(
            "rulefiles.sync.held",
            &[("path", path), ("shown", &shown)],
        ));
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

fn check(args: &Args, p: &Project) -> R<()> {
    let Some(b) = compare::compare(p)? else {
        let detached = compare::on_no_branch(p)?;
        out(args, &json!({"remote": null, "detached": detached}), || {
            t(
                match detached {
                    true => "sync.check.detached",
                    false => "sync.check.no_remote",
                },
                &[],
            )
        });
        return Ok(());
    };
    let fetched = b.fetched.map(util::rfc3339);
    let value = json!({
        "remote": b.remote,
        "branch": b.branch,
        "uncommitted": b.uncommitted.keys().collect::<Vec<_>>(),
        "not_pushed": b.unpushed,
        "not_pushed_files": b.unpushed_files,
        "only_remote": b.remote_only,
        "only_remote_files": b.remote_only_files,
        "fetched": fetched,
    });
    out(args, &value, || check_text(&b, fetched.as_deref()));
    Ok(())
}

fn check_text(b: &Behind, fetched: Option<&str>) -> String {
    let remote = match &b.upstream {
        Some(u) => u.short().to_string(),
        None => b.remote.clone(),
    };
    let mut lines = Vec::new();
    if b.lacks() {
        lines.push(t("sync.check.lacks", &[("remote", &remote)]));
        for path in b.uncommitted.keys() {
            lines.push(t("sync.check.uncommitted", &[("path", path)]));
        }
        for commit in &b.unpushed {
            lines.push(t("sync.check.unpushed", &[("commit", commit)]));
        }
        for path in &b.unpushed_files {
            if !b.uncommitted.contains_key(path) {
                lines.push(t("sync.check.unpushed_file", &[("path", path)]));
            }
        }
    } else {
        lines.push(t("sync.check.nothing", &[("remote", &remote)]));
    }
    let as_of = match fetched {
        Some(at) => t("sync.check.fetched", &[("at", at)]),
        None => t("sync.check.never_fetched", &[]),
    };
    if b.remote_only.is_empty() {
        lines.push(t("sync.check.remote_nothing", &[("as_of", &as_of)]));
    } else {
        lines.push(t("sync.check.remote", &[("as_of", &as_of)]));
        for commit in &b.remote_only {
            lines.push(t("sync.check.unpushed", &[("commit", commit)]));
        }
        for path in &b.remote_only_files {
            lines.push(t("sync.check.unpushed_file", &[("path", path)]));
        }
    }
    lines.join("\n")
}
