//! `bf sync` and `bf sync --check`: the factory's own files to the remote and back.

use super::{out, sync_answer, Args};
use crate::around::setters::{Act, Asker, Off, Word};
use crate::context::record::append_many_at;
use crate::events::Place;
use crate::log::kinds::lead::LET_GO;
use crate::log::once as written;
use crate::refusal::{from_key, Fail, R};
use crate::remote::compare::{self, Behind};
use crate::remote::own::Kind;
use crate::remote::sync::{self, Ask, Kept, Report};
use crate::remote::told::{news_of, rules_of};
use crate::remote::{notice, once};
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
    if let Some(name) = args.flag("let-go") {
        let (said, is_unfinished) = let_go(args, cx, name)?;
        // It stood in the way of no sync, and a project without a remote can hold one too.
        if is_unfinished {
            out(args, &json!({"let_go": name}), || said);
            return Ok(());
        }
        match json_out {
            true => eprintln!("{said}"),
            false => println!("{said}"),
        }
    }
    let ask = ask_of(args)?;
    if let Some(answer) = args.flag("send") {
        if !sync_answer::send(args, cx, &ask, answer)? {
            return Ok(());
        }
    }
    let mut others = Vec::new();
    let _settled = crate::gitx::settled();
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

fn ask_of(args: &Args) -> R<Ask> {
    for name in ["state-branch", "on-remote", "send"] {
        if args.has(name) || args.flag(name).is_some_and(|given| given.trim().is_empty()) {
            return Err(from_key("sync.refuse.no_word", &[("flag", name)]));
        }
    }
    let flag = |name: &str| args.flag(name).map(str::to_string);
    Ok(Ask {
        waiting: args.has("waiting"),
        solved: flag("solved"),
        state_branch: flag("state-branch"),
        on_remote: flag("on-remote"),
    })
}

/// `bf sync --let-go NAME --quote W`: the human lets a receipt or a piece of evidence go as it is now, though it is not
/// what it was. The line that says so goes to the log of the intent it belongs to. Gives what to say, and whether it is a
/// receipt that was never finished.
fn let_go(args: &Args, cx: &mut Cx, name: &str) -> R<(String, bool)> {
    let p = cx.project().clone();
    if crate::reader::is_reader(&p) {
        return Err(crate::reader::no_write(&p));
    }
    let asker = Asker::of(&p, args);
    let values = [("name", name)];
    let all = once::changed(&p)?;
    let found = all.iter().find(|c| c.name.eq_ignore_ascii_case(name));
    let Some(one) = found else {
        return Err(from_key("sync.let_go.unknown", &values));
    };
    let act = Act::LetGo(Off {
        rule: name,
        since: "",
        is_duty: false,
    });
    let quote = Some(args.flag("quote").unwrap_or(""));
    let word = asker.may_set(cx, quote, &act);
    let word = word.map_err(|no| words_no(no, name))?;
    let is_later = |w: &Word| one.was_told_before(&p, &w.log, w.turn);
    if !word.word.as_ref().is_some_and(is_later) {
        return Err(from_key("sync.let_go.early", &values));
    }
    let mut line = written::line(&one.name, &one.rel, &one.state, &one.lost, &one.was);
    if let Some(last) = written::last_in_git(&one.of, &one.rel) {
        line["last"] = last.into();
    }
    for (field, value) in word.fields() {
        line[field] = value;
    }
    append_many_at(&one.of, Place::Intent, vec![(LET_GO.to_string(), line)])?;
    let said = t(
        "sync.let_go.done",
        &[("name", &one.name), ("was", &one.was)],
    );
    Ok((said, one.is_unfinished()))
}

/// The words are read as those that take a rule off are. A "no" about that says here what is to be let go.
fn words_no(no: Fail, name: &str) -> Fail {
    let of_a_rule = t("around.setters.refuse.newer.refused", &[]);
    match no {
        Fail::Refused(no) if no.refused.contains(name) || no.refused == of_a_rule => {
            from_key("sync.let_go.words", &[("name", name), ("why", &no.because)])
        }
        other => other,
    }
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
    let mut v = json!({
        "remote": r.remote,
        "branch": r.branch,
        "commit": r.commit,
        "named_state_branch": r.named,
        "why_state_branch": r.why,
        "kept_on": r.kept_on,
        "moved_from": r.moved_from,
        "left_behind": r.left_behind,
        "told_branches": r.told,
        "untold_branches": r.untold.iter().map(|(b, why)| json!({"branch": b, "why": why})).collect::<Vec<_>>(),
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
        "taken": r.taken.iter().map(|(b, why)| json!({"branch": b, "kept": why.map(Kept::key)})).collect::<Vec<_>>(),
        "cleared": r.cleared,
        "skipped": r.skipped.iter().map(|(b, why)| json!({"branch": b, "why": why})).collect::<Vec<_>>(),
        "waiting_known": r.known,
        "solved": r.solved,
        "unfinished": r.unfinished,
        "kept": r.kept,
        "short": r.short.iter().map(|s| json!({"log": s.log, "why": s.why, "verifies_again": s.is_over})).collect::<Vec<_>>(),
        "used": r.used,
        "blocked": r.blocked,
        "beside": r.beside,
        "stays": r.stays,
        "waits": r.waits.as_ref().map(|w| json!({"branch": w.branch, "why": w.why,
            "replaced": w.replaced, "was": w.was})),
    });
    v["in_between"] = json!(r.in_between.as_ref().map(|(_, files)| files));
    v["on_the_code"] = json!(r.on_the_code);
    v
}

fn text_of(r: &Report) -> String {
    let to = r.waits.as_ref().map_or(&r.branch, |w| &w.branch);
    let went_to = format!("{}/{to}", r.remote);
    let remote = format!("{}/{}", r.remote, r.branch);
    let mut lines = Vec::new();
    if r.named {
        lines.push(sync::said_name(r, &r.branch));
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
            ("staged", &l.staged),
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

fn check(args: &Args, p: &Project) -> R<()> {
    let ask = ask_of(args)?;
    // What a sync says "no" to before it reaches the remote is a "no" here too.
    let would = sync::would(p, &ask)?;
    let q = would.names.as_ref().map(|(name, _)| sync::named(p, name));
    let p = q.as_ref().unwrap_or(p);
    let Some(b) = compare::compare_at(p, would.remote.as_deref())?.filter(|_| would.asks.is_none())
    else {
        if let Some(remote) = &would.asks {
            out(args, &json!({"remote": remote, "asks": true}), || {
                t("sync.check.asks", &[("remote", remote)])
            });
            return Ok(());
        }
        out(args, &json!({"remote": null}), || {
            t("sync.check.no_remote", &[])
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
        "would_name": would.names.as_ref().map(|(name, _)| name),
        "would_name_why": would.names.as_ref().map(|(_, why)| why),
        "asks_first": (!would.is_unknown).then_some(would.is_first),
        "would_use": would.uses,
        "blocked": would.blocked,
        "product": would.product,
        "product_unasked": would.is_unasked,
        "waiting": b.waiting,
    });
    out(args, &value, || {
        let mut text = check_text(&b, fetched.as_deref(), crate::reader::holds_key(p));
        if !would.product.is_empty() {
            let commits = would.product.join("; ");
            let key = match would.is_unasked {
                true => "sync.check.product.unasked",
                false => "sync.check.product",
            };
            let of = [("commits", commits.as_str()), ("branch", &b.branch)];
            text = [text, t(key, &of)].join("\n");
        }
        if let Some((branch, why)) = &would.names {
            let as_of = match &fetched {
                Some(at) => as_of_text(Some(at)),
                None => t("sync.check.as_cloned", &[]),
            };
            let of = [
                ("branch", branch.as_str()),
                ("why", why),
                ("as_of", &as_of),
                ("remote", &b.remote),
            ];
            let key = match (would.is_unknown, would.is_first) {
                (true, _) => "sync.check.would_look",
                (_, true) => "sync.check.would_begin",
                _ => "sync.check.would_name",
            };
            text = [t(key, &of), text].join("\n");
        }
        let first = match &would.uses {
            Some(branch) => t("sync.check.would_use", &[("branch", branch)]),
            None if !would.blocked.is_empty() => {
                let files = would.blocked.join(", ");
                t("sync.check.blocked", &[("files", &files)])
            }
            None => return text,
        };
        [first, text].join("\n")
    });
    Ok(())
}

fn as_of_text(fetched: Option<&str>) -> String {
    match fetched {
        Some(at) => t("sync.check.fetched", &[("at", at)]),
        None => t("sync.check.never_fetched", &[]),
    }
}

fn check_text(b: &Behind, fetched: Option<&str>, key: bool) -> String {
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
    let as_of = as_of_text(fetched);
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
    for branch in &b.waiting {
        let of = [("branch", branch.as_str()), ("as_of", &as_of)];
        let which = match key {
            true => "sync.check.waiting",
            false => "sync.check.waiting.no_key",
        };
        lines.push(t(which, &of));
    }
    lines.join("\n")
}
