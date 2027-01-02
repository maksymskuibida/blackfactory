//! `bf verify run|start|record|abandon|show`: the verification of the one flow.

use super::{no_such_word, out, Args};
use crate::evidence::free::{self, FreeRun};
use crate::flow::decide::RepoContent;
use crate::refusal::{from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::{s, Project};
use crate::strings::t;
use crate::verify::content::{self, Place};
use crate::verify::{abandon, checkout, checks, record, start, summary, tokens};

pub(crate) fn cmd_verify(args: &Args, cx: &mut Cx) -> R<()> {
    match args.pos.get(1).map(|x| x.as_str()) {
        Some("run") => cmd_run(args, cx),
        Some("start") => cmd_start(args, cx),
        Some("record") => cmd_record(args, cx),
        Some("abandon") => cmd_abandon(args, cx),
        Some("show") => cmd_show(args, cx),
        Some(other) => Err(no_such_word(&["verify", other].join(" "))),
        None => Err(no_such_word("verify")),
    }
}

/// Every `--dir` of the call: `NAME=PATH`, or a bare path in a project with one repository.
pub(super) fn dirs(args: &Args) -> Vec<String> {
    args.multi.get("dir").cloned().unwrap_or_default()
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

/// The "no" to a check by its name on a machine without the key, with the line that runs it there.
fn no_key(args: &Args, cx: &mut Cx, name: &str) -> R<Fail> {
    let p = cx.project().clone();
    let at = super::job_cmd::naming_here(args);
    let book = checks::book(cx)?;
    let check = checks::standing(&book, name).ok();
    let command = check.map_or_else(|| t("checks.form.any", &[]), |c| c.command());
    let repo = check.map(|c| c.repo.as_str()).or(args.flag("repo"));
    let repo = repo.filter(|_| p.repos.len() > 1);
    let repo = repo.map(|r| t("checks.form.repo", &[("repo", r)]));
    let of = [
        ("name", name),
        ("at", &at),
        ("repo", repo.as_deref().unwrap_or("")),
        ("command", &command),
    ];
    let form = t("checks.form.verify", &of);
    let list = t("checks.form.list", &[("at", &at)]);
    let values = [("name", name), ("form", &form), ("list", &list)];
    Ok(from_key("checks.no.no_key", &values))
}

/// `bf verify run --token T NAME`: the engine runs the check of that name in the checkout it makes for the verification the
/// token belongs to, and writes a sealed receipt under the name. The command stands in the log, where the main session
/// registered it. A machine without the key cannot check who did, so there the command is written out on the line, and the
/// receipt counts for no verification.
fn cmd_run(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    met(&p, args);
    let name = args.pos.get(2).map(|x| x.as_str()).unwrap_or("");
    if args.flag("dir").is_some() {
        return Err(from_key("verify.run.dir", &[]));
    }
    let reader = crate::reader::is_reader(&p);
    if reader && args.rest.is_empty() {
        return Err(no_key(args, cx, name)?);
    }
    let n = if reader {
        None
    } else {
        let Some(token) = args.flag("token") else {
            return Err(from_key("verify.run.no_token", &[]));
        };
        let Some(n) = tokens::n_of(&p, token) else {
            // A damaged log is named as what it is.
            crate::state::fold::require_sound(cx.state()?)?;
            return Err(from_key("verify.run.bad_token", &[]));
        };
        if !args.rest.is_empty() || args.flag("repo").is_some() {
            return Err(from_key("checks.no.own_command", &[("name", name)]));
        }
        Some(n)
    };
    let book = checks::book(cx)?;
    let check = match n {
        Some(_) => Some(checks::standing(&book, checks::name_of(name)?)?),
        None => None,
    };
    let argv = check.map_or(&args.rest, |c| &c.argv);
    let repo = check.map_or(args.flag("repo"), |c| Some(c.repo.as_str()));
    free::fits(name, argv)?;
    let intent = p.layout.intent.clone().unwrap_or_default();
    let place = place_of(&p, repo)?;
    let verification = n.map_or_else(String::new, |n| ["V", &n.to_string()].join("-"));
    let made = match n {
        Some(n) => {
            let started = start::started_as(cx, n)?;
            let of_repo = |r: &RepoContent| r.repo == place.repo;
            let want = started.and_then(|c| c.repos.into_iter().find(of_repo));
            let want = want.ok_or_else(|| {
                let values = [
                    ("repo", place.repo.as_str()),
                    ("verification", &verification),
                ];
                from_key("verify.run.other_repo", &values)
            })?;
            checkout::open(&p, n, &want)?
        }
        None => checkout::once(&p, &place.repo, &content::head_commit(&place.dir)?)?,
    };
    checks::may_run(&p, name, argv, &made.dir, &crate::guard::no_to)?;
    let ask = FreeRun {
        name,
        intent: &intent,
        verification: &verification,
        repo: &place.repo,
        argv,
        dir: &made.dir,
        made: Some(free::Made {
            commit: &made.commit,
            files: &made.files,
            gaps: &made.gaps,
        }),
        by: "",
    };
    let v = match check {
        Some(check) => free::run_check(cx, &ask, check)?,
        None => free::run(cx, &ask)?,
    };
    out(args, &v, || {
        let line = crate::strings::t(
            "verify.run.line",
            &[
                ("id", s(&v, "id")),
                ("name", name),
                ("exit", &v["exit"].to_string()),
            ],
        );
        let line = match made.gaps.is_empty() {
            true => line,
            false => {
                let gaps = made.gaps.join("; ");
                [
                    line,
                    crate::strings::t("verify.run.gaps", &[("gaps", &gaps)]),
                ]
                .join("\n")
            }
        };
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
    let caller = crate::context::caller::take(&p, args)?;
    let mut started = start::start(cx, &caller, &dirs(args))?;
    // A gate would be refused there, so it is said before anybody checks anything.
    let places = content::places_of(&p, &dirs(args))?;
    let on = content::started_content(&places)?;
    started.old = crate::flowcmd::on_commit::start_lines(&p, &on, &places);
    let v = serde_json::json!({
        "verification": (["V", &started.n.to_string()].join("-")),
        "token": started.token,
        "promises": started.promises,
        "brief": started.brief,
        "gaps": started.gaps,
        "old": started.old,
        "records": p.records_dir().display().to_string(),
    });
    out(args, &v, || {
        let mut text = String::new();
        if !started.gaps.is_empty() {
            let gaps = started.gaps.join("; ");
            text.push_str(&crate::strings::t("verify.start.gaps", &[("gaps", &gaps)]));
            text.push_str("\n\n");
        }
        for line in &started.old {
            text.push_str(line);
            text.push_str("\n\n");
        }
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

/// A verifier names its intent with a flag, and a command with flags writes no file for its session. Its verify
/// commands write it, so that the record can say when the session first met the engine here.
fn met(p: &crate::store::Project, args: &Args) {
    let id = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    if let Some(id) = id {
        if matches!(crate::session::files::read(p, id), Ok(None)) {
            let _ = crate::session::marks::settle_new(p, id);
        }
    }
}

/// `bf verify record --token T --file RESULTS [--dir PATH | --dir NAME=PATH ...]`.
fn cmd_record(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    met(&p, args);
    // A file that is a link into the state folder is not read for the caller. One that is not there is
    // the record's own to say.
    if let Some(file) = args.flag("file").map(std::path::Path::new) {
        if file.exists() {
            p.safe_input(file)?;
        }
    }
    let caller = crate::context::caller::take(&p, args)?;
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
        "kept": done.kept,
        "passing": done.passing,
        "of_nothing": done.of_nothing,
        "current": done.current,
        "commits": done.commits.iter().map(|(repo, commit)| serde_json::json!({"repo": repo, "commit": commit})).collect::<Vec<_>>(),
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
        for (repo, commit) in &done.commits {
            let of = [
                ("repo", repo.as_str()),
                ("commit", crate::facts::trunk::short(commit)),
            ];
            text.push('\n');
            text.push_str(&t("verify.record.ran_on", &of));
        }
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
            let key = match done.of_nothing {
                true => "verify.record.nothing",
                false => "verify.record.passing",
            };
            t(key, &[("current", &current)])
        } else {
            t("verify.record.not_passing", &[])
        });
        for said in &done.kept {
            text.push('\n');
            text.push_str(said);
        }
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
        &crate::standing::own::identity(args.flag("session")),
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
