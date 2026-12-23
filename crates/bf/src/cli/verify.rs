//! `bf verify run|start|record|abandon|show`: the verification of the one flow.

use super::{not_built, out, Args};
use crate::evidence::free::{self, FreeRun};
use crate::refusal::{from_key, R};
use crate::statecache::Cx;
use crate::store::{s, Project};
use crate::verify::content::{self, Place};
use crate::verify::{abandon, record, start, summary, tokens};

pub(crate) fn cmd_verify(args: &Args, cx: &mut Cx) -> R<()> {
    match args.pos.get(1).map(|x| x.as_str()) {
        Some("run") => cmd_run(args, cx),
        Some("start") => cmd_start(args, cx),
        Some("record") => cmd_record(args, cx),
        Some("abandon") => cmd_abandon(args, cx),
        Some("show") => cmd_show(args, cx),
        Some(other) => Err(not_built(&["verify", other].join(" "))),
        None => Err(not_built("verify")),
    }
}

/// Every `--dir` of the call: `NAME=PATH`, or a bare path in a project with one repository.
pub(super) fn dirs(args: &Args) -> Vec<String> {
    args.multi.get("dir").cloned().unwrap_or_default()
}

/// The repository and the folder of a run: `--repo` or the name in `--dir NAME=PATH` says which repository,
/// `--dir` says which checkout of it.
fn run_place(p: &Project, args: &Args) -> R<Place> {
    let dir = args.flag("dir");
    let in_dir = dir
        .and_then(|d| d.split_once('='))
        .map(|(name, _)| name)
        .filter(|name| p.repos.iter().any(|r| r.name == *name));
    let repo = match (args.flag("repo").or(in_dir), p.repos.as_slice()) {
        (Some(name), _) => p.repo(name)?,
        (None, [only]) => only,
        _ => return Err(from_key("verify.run.which_repo", &[])),
    };
    if let Some(d) = dir {
        let path = d
            .strip_prefix(repo.name.as_str())
            .and_then(|rest| rest.strip_prefix('='))
            .unwrap_or(d);
        let place = Place {
            repo: repo.name.clone(),
            dir: content::absolute(path),
            whole: p.workspace,
        };
        content::same_history(p, &place)?;
        return Ok(place);
    }
    place_of(p, Some(&repo.name))
}

/// The repository and the checkout of a duty's run: the one the command stands in, or the main one.
pub(super) fn place_of(p: &Project, repo: Option<&str>) -> R<Place> {
    let repo = match (repo, p.repos.as_slice()) {
        (Some(name), _) => p.repo(name)?,
        (None, [only]) => only,
        _ => return Err(from_key("verify.run.which_repo", &[])),
    };
    let places = content::places_of(p, &[])?;
    let found = places.into_iter().find(|place| place.repo == repo.name);
    found.ok_or_else(|| from_key("verify.run.which_repo", &[]))
}

/// `bf verify run --token T NAME [--dir PATH] [--repo NAME] -- COMMAND...`: the engine runs the command in the
/// folder and writes a sealed receipt under the name, for the verification the token belongs to.
fn cmd_run(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let name = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    // A reader has no verification to run for: its receipt carries no seal and counts for none.
    let reader = crate::reader::is_reader(&p);
    let n = if reader {
        None
    } else {
        let Some(token) = args.flag("token") else {
            return Err(from_key("verify.run.no_token", &[]));
        };
        let Some(n) = tokens::n_of(&p, token) else {
            // A damaged log is named as what it is.
            crate::events::require_sound(cx.state()?)?;
            return Err(from_key("verify.run.bad_token", &[]));
        };
        Some(n)
    };
    let intent = p.layout.intent.clone().unwrap_or_default();
    let place = run_place(&p, args)?;
    let verification = n.map_or_else(String::new, |n| ["V", &n.to_string()].join("-"));
    let started = match n {
        Some(n) => start::started_as(cx, n)?,
        None => None,
    };
    // The guard files a pass for each line that holds a run. Without one nobody can say who runs it, and the
    // receipt says that.
    let asker = started.as_ref().map_or("", |(asker, _)| asker.as_str());
    let by = crate::guard::caller::runner(&p, args, asker)
        .map(|c| c.who())
        .unwrap_or_default();
    if started.as_ref().is_some_and(|(asker, _)| *asker == by) {
        return Err(from_key("verify.run.by_asker", &[]));
    }
    let wanted = started
        .iter()
        .flat_map(|(_, c)| &c.repos)
        .find(|r| r.repo == place.repo)
        .map(|r| r.files_hash.as_str());
    let ask = FreeRun {
        name,
        intent: &intent,
        verification: &verification,
        repo: &place.repo,
        argv: &args.rest,
        dir: &place.dir,
        wanted,
        by: &by,
    };
    let v = free::run(cx, &ask)?;
    out(args, &v, || {
        let line = crate::strings::t(
            "verify.run.line",
            &[
                ("id", s(&v, "id")),
                ("name", name),
                ("exit", &v["exit"].to_string()),
            ],
        );
        if reader {
            crate::strings::t("reader.receipt", &[("line", &line)])
        } else {
            line
        }
    });
    Ok(())
}

/// `bf verify start`: the brief and the verifier's token. The asker is whoever the guard saw run the call.
fn cmd_start(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let caller = crate::guard::caller::take(&p, args)?;
    let started = start::start(cx, &caller, &dirs(args))?;
    let v = serde_json::json!({
        "verification": (["V", &started.n.to_string()].join("-")),
        "token": started.token,
        "promises": started.promises,
        "brief": started.brief,
        "records": p.records_dir().display().to_string(),
    });
    out(args, &v, || {
        let mut text = String::new();
        if started.dirty {
            text.push_str(&crate::strings::t("verify.start.dirty", &[]));
            text.push_str("\n\n");
        }
        text.push_str(&started.brief);
        text.push('\n');
        text.push_str(&crate::strings::t(
            "verify.start.token_line",
            &[("n", &started.n.to_string()), ("token", &started.token)],
        ));
        text.push('\n');
        text.push_str(&crate::flowcmd::gather::records_line(&p.records_dir()));
        text
    });
    Ok(())
}

/// `bf verify record --token T --file RESULTS [--dir PATH | --dir NAME=PATH ...]`.
fn cmd_record(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    // A file that is a link into the state folder is not read for the caller. One that is not there is
    // the record's own to say.
    if let Some(file) = args.flag("file").map(std::path::Path::new) {
        if file.exists() {
            p.safe_input(file)?;
        }
    }
    let caller = crate::guard::caller::take(&p, args)?;
    let token = args.flag("token").unwrap_or("");
    let Some(file) = args.flag("file") else {
        return Err(from_key("verify.record.no_file_flag", &[]));
    };
    let dirs = dirs(args);
    let done = record::record(
        cx,
        &caller,
        &record::Handed {
            token,
            file: std::path::Path::new(file),
            dirs: &dirs,
        },
    )?;
    let v = serde_json::json!({
        "verification": (["V", &done.n.to_string()].join("-")),
        "items": done.items,
        "failed": done.failed,
        "why": done.why,
        "passing": done.passing,
        "current": done.current,
    });
    out(args, &v, || {
        let t = crate::strings::t;
        let failed = if done.failed.is_empty() {
            String::new()
        } else {
            format!(": {}", done.failed.join(", "))
        };
        let mut text = t(
            "verify.record.line",
            &[
                ("n", &done.n.to_string()),
                ("items", &done.items.to_string()),
                ("failed_count", &done.failed.len().to_string()),
                ("failed", &failed),
            ],
        );
        for why in &done.why {
            text.push_str("\n  ");
            text.push_str(why);
        }
        text.push('\n');
        text.push_str(&if done.passing {
            let current = t(
                if done.current {
                    "verify.record.current_yes"
                } else {
                    "verify.record.current_no"
                },
                &[],
            );
            t("verify.record.passing", &[("current", &current)])
        } else {
            t("verify.record.not_passing", &[])
        });
        text
    });
    Ok(())
}

/// `bf verify abandon V-n --why T`: give up a verification that was started and not recorded.
fn cmd_abandon(args: &Args, cx: &mut Cx) -> R<()> {
    let n = abandon::abandon(
        cx,
        args.pos.get(2).map(|x| x.as_str()).unwrap_or(""),
        args.flag("why").unwrap_or(""),
        &crate::reader::own::identity(args.flag("session")),
    )?;
    let v = serde_json::json!({"verification": (["V", &n.to_string()].join("-"))});
    out(args, &v, || {
        crate::strings::t("verify.abandon.line", &[("n", &n.to_string())])
    });
    Ok(())
}

/// `bf verify show [V-n] [--json]`: the newest verification that counts, or the one of that number.
fn cmd_show(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let found = match args.pos.get(2) {
        None => summary::current(cx)?,
        Some(asked) => Some(summary::numbered(cx, asked)?),
    };
    let mut value = summary::json(found.as_ref());
    value["checked"] = serde_json::json!(crate::reader::holds_key(&p));
    out(args, &value, || {
        crate::reader::mark_all(&p, &summary::text(found.as_ref()))
    });
    Ok(())
}
