//! `bf duty add|drop|list|run|prove`: what a worker shows before it hands work back. The commands map their flags
//! onto `around::duties`, write the lines of the log and print. Who may set and drop one is `around::setters`.

use super::{out, Args};
use crate::around::duties::{self, Book, Duty, Now, Proof};
use crate::around::hooktable::{self, Scope};
use crate::around::setters::{self, Act, Asker, Off};
use crate::context::caller::who::Who;
use crate::events::{Item, DUTY_ADDED, DUTY_DROPPED, DUTY_PROVED};
use crate::evidence::free::{self, FreeRun};
use crate::lock::guards;
use crate::refusal::{from_key, Fail, R};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use crate::verify::checks;
use serde_json::{json, Value};
use std::path::Path;

/// The longest name of a duty: it stands in the names of files.
const MAX_NAME: usize = 64;

fn no(args: &Args, kind: &str, values: &[(&str, &str)]) -> Fail {
    let at = super::job_cmd::naming_here(args);
    let values = [values, &[("at", at.as_str())]].concat();
    from_key(&["duties.no", kind].join("."), &values)
}

pub(crate) fn cmd_duty(args: &Args, cx: &mut Cx) -> R<()> {
    // Who asks is taken first: a pass that a refused command leaves behind would name its caller to the next one.
    let p = cx.project().clone();
    match args.pos.get(1).map(String::as_str).unwrap_or("") {
        "add" => add(args, cx, &Asker::of(&p, args)),
        "drop" => drop_one(args, cx, &Asker::of(&p, args)),
        "list" => list(args, cx),
        "run" => run(args, cx, told(args, &p)),
        "prove" => prove(args, cx, told(args, &p)),
        other => Err(no(args, "sub", &[("given", other)])),
    }
}

/// Who runs a command: as the guard named the call, or nobody. A name in the environment is the session's and says
/// nothing of its agents, so it is not taken for one.
pub(super) fn told(args: &Args, p: &Project) -> Option<Who> {
    let named = crate::context::caller::take(p, args).ok()?;
    Some(crate::context::caller::who::of_caller(&named))
}

fn name_of(args: &Args) -> R<&str> {
    let name = args.pos.get(2).map(String::as_str).unwrap_or("");
    if crate::jobs::is_name(name) && name.len() <= MAX_NAME {
        Ok(name)
    } else {
        Err(no(args, "name", &[("given", name)]))
    }
}

fn found<'a>(args: &Args, book: &'a Book, name: &str) -> R<&'a Duty> {
    let known = book.duties.iter().find(|d| d.name == name);
    known.ok_or_else(|| no(args, "unknown", &[("name", name)]))
}

fn scope_of(args: &Args) -> R<Scope> {
    let given = args.flag("for").unwrap_or("");
    let (kind, name) = given.split_once(':').unwrap_or((given, ""));
    match (kind, name) {
        ("everyone", "") => Ok(Scope::Everyone),
        ("session", n) if hooktable::safe_name(n).is_some() => Ok(Scope::Session { id: n.into() }),
        ("role", n) if hooktable::is_role(n) => Ok(Scope::Role { role: n.into() }),
        _ => Err(no(args, "scope", &[("given", given)])),
    }
}

fn why_of(args: &Args) -> R<String> {
    let why = crate::strings::clean(args.flag("why").unwrap_or(""));
    match why.trim() {
        "" => Err(no(args, "why", &[])),
        why => Ok(why.to_string()),
    }
}

/// Appends one line on a duty. Whether the duty is there is looked at under the lock of the log.
fn append(
    args: &Args,
    cx: &mut Cx,
    kind: &str,
    name: &str,
    set: bool,
    make: &dyn Fn(&Book) -> R<Value>,
) -> R<()> {
    {
        let mut log = guards::intent_log(cx, &t("lock.step.write_run_log", &[]))?;
        let book = duties::fold(&log.log_lines()?);
        let there = book.duties.iter().any(|d| d.name == name);
        match (there, set) {
            (true, true) => return Err(no(args, "taken", &[("name", name)])),
            (false, false) => return Err(no(args, "unknown", &[("name", name)])),
            _ => {}
        }
        log.append(vec![Item::new(kind, make(&book)?)])?;
    }
    duties::renew_quick(cx);
    Ok(())
}

fn add(args: &Args, cx: &mut Cx, asker: &Asker) -> R<()> {
    let name = name_of(args)?.to_string();
    let scope = scope_of(args)?;
    let given = args.flag("proof").unwrap_or("");
    let proof = Proof::named(given).ok_or_else(|| no(args, "proof", &[("given", given)]))?;
    let why = why_of(args)?;
    if args.flag("command").is_some() {
        return Err(no(args, "command", &[("name", &name)]));
    }
    let check = args.flag("check").unwrap_or("").trim().to_string();
    let firm = args.has("firm");
    if proof != Proof::Check && !check.is_empty() {
        return Err(no(args, "check_of_file", &[("proof", proof.word())]));
    }
    if proof == Proof::Check && firm && check.is_empty() {
        return Err(no(args, "firm_check", &[("name", &name)]));
    }
    let setter = asker.may_set(cx, args.flag("quote"), &Act::Set(&[&name]))?;
    let mut line = json!({
        "name": name, "scope": scope, "proof": proof, "firm": firm, "why": why, "check": check,
        "what": duties::what(&name, firm, proof, &scope),
    });
    setter.put(&mut line);
    append(args, cx, DUTY_ADDED, &name, true, &|book| {
        if !check.is_empty() {
            checks::standing(&book.checks, &check)?;
        }
        Ok(line.clone())
    })?;
    out(args, &json!({"name": name, "firm": firm}), || {
        let firm = t(
            if firm {
                "duties.firm"
            } else {
                "duties.reminder"
            },
            &[],
        );
        let scope = duties::scope_words(&scope);
        t(
            "duties.added",
            &[("name", &name), ("strength", &firm), ("scope", &scope)],
        )
    });
    Ok(())
}

fn drop_one(args: &Args, cx: &mut Cx, asker: &Asker) -> R<()> {
    let name = name_of(args)?.to_string();
    let why = why_of(args)?;
    let book = duties::fold(&cx.log_lines()?);
    let set = found(args, &book, &name)?.line["at"].as_str().unwrap_or("");
    let off = Act::TakeOff(Off {
        rule: &name,
        since: set,
        is_duty: true,
    });
    let setter = asker.may_set(cx, args.flag("quote"), &off)?;
    append(args, cx, DUTY_DROPPED, &name, false, &|book| {
        let was = book.duties.iter().find(|d| d.name == name);
        let what = was.map(|d| duties::what(&d.name, d.firm, d.proof, &d.scope));
        let duty = was.map(|d| d.line.clone());
        let mut line = json!({"name": name, "why": why, "what": what, "duty": duty});
        setter.put(&mut line);
        Ok(line)
    })?;
    out(args, &json!({"dropped": name}), || {
        t("duties.dropped", &[("name", &name)])
    });
    Ok(())
}

fn list(args: &Args, cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let book = duties::book(cx)?;
    let mut now = Now::of(&p);
    let rows: Vec<(Value, String)> = book
        .duties
        .iter()
        .map(|d| {
            let proofs = duties::all_proofs(&book, d, &mut now);
            let by = d.line["by"].as_str().unwrap_or("");
            let set_by = setters::said_by(by, !d.line["word"].is_null());
            let value = json!({
                "name": d.name, "scope": d.scope, "firm": d.firm, "proof": d.proof, "why": d.why,
                "command": d.command, "check": d.check, "set_by": set_by, "at": d.line["at"], "proofs": proofs,
            });
            (value, shown(&p, &book, d, &set_by, &proofs))
        })
        .collect();
    let value = json!({
        "duties": rows.iter().map(|(v, _)| v).collect::<Vec<_>>(),
        "checked": crate::reader::holds_key(&p),
        "torn_notes": book.torn,
    });
    out(args, &value, || {
        let mut texts: Vec<String> = rows.iter().map(|(_, text)| text.clone()).collect();
        if texts.is_empty() {
            texts.push(t("duties.none", &[]));
        }
        if book.torn > 0 {
            texts.push(t("duties.list.torn", &[("n", &book.torn.to_string())]));
        }
        texts.join("\n")
    });
    Ok(())
}

fn shown(p: &Project, book: &Book, d: &Duty, set_by: &str, proofs: &[String]) -> String {
    let head = t(
        "duties.list.line",
        &[
            ("name", &d.name),
            (
                "strength",
                &t(
                    if d.firm {
                        "duties.firm"
                    } else {
                        "duties.reminder"
                    },
                    &[],
                ),
            ),
            ("proof", d.proof.word()),
            ("scope", &duties::scope_words(&d.scope)),
            ("why", &d.why),
            ("by", set_by),
            ("at", d.line["at"].as_str().unwrap_or("")),
        ],
    );
    let mut lines = vec![crate::reader::mark(p, &head)];
    if !d.check.is_empty() {
        lines.push(match checks::standing(&book.checks, &d.check) {
            Ok(check) => t("duties.list.check", &[("said", &checks::said(p, check))]),
            Err(_) => t("duties.list.check_open", &[("check", &d.check)]),
        });
    }
    if !d.command.is_empty() {
        lines.push(t("duties.list.command", &[("command", &d.command)]));
    }
    lines.extend(
        proofs
            .iter()
            .map(|x| t("duties.list.proof", &[("proof", x)])),
    );
    if proofs.is_empty() {
        lines.push(t("duties.list.no_proof", &[]));
    }
    lines.join("\n")
}

fn run(args: &Args, cx: &mut Cx, told: Option<Who>) -> R<()> {
    let p = cx.project().clone();
    let name = name_of(args)?;
    let book = duties::book(cx)?;
    let duty = found(args, &book, name)?.clone();
    if duty.proof != Proof::Check {
        return Err(no(
            args,
            "run_of_file",
            &[("name", name), ("proof", duty.proof.word())],
        ));
    }
    let reader = crate::reader::is_reader(&p);
    // A machine without the key cannot tell who registered a command, so there it is written out on the line.
    let is_kept = !(duty.check.is_empty() && duty.command.is_empty());
    if reader && is_kept && args.rest.is_empty() {
        let at = super::job_cmd::naming_here(args);
        let form = duties::typed(&p, &book, &duty, &at, args.flag("repo"));
        let list = t("duties.how.list", &[("at", &at)]);
        let of = match duty.check.as_str() {
            "" => name,
            check => check,
        };
        return Err(from_key(
            "checks.no.no_key",
            &[("name", of), ("form", &form), ("list", &list)],
        ));
    }
    let check = match duty.check.as_str() {
        "" => None,
        _ if reader => None,
        check => Some(checks::standing(&book.checks, check)?),
    };
    let own = |named: &str| no(args, "own_command", &[("name", name), ("command", named)]);
    let argv = match (check, duty.command.as_str(), args.rest.as_slice()) {
        (Some(c), _, []) if args.flag("repo").is_none() => c.argv.clone(),
        (Some(c), _, _) => return Err(own(&c.command())),
        (None, "", []) => return Err(no(args, "no_command", &[("name", name)])),
        (None, "", given) => given.to_vec(),
        (None, _, given) if reader => given.to_vec(),
        (None, named, []) => duties::argv_of(named),
        (None, named, _) => return Err(own(named)),
    };
    let repo = check.map_or(args.flag("repo"), |c| Some(c.repo.as_str()));
    let place =
        super::verify::place_of(&p, repo).map_err(|_| no(args, "which_repo", &[("name", name)]))?;
    checks::may_run(&p, name, &argv, &place.dir, &crate::guard::no_to)?;
    let by = told.as_ref().map(setters::name).unwrap_or_default();
    let ask = FreeRun {
        name,
        intent: p.intent(),
        verification: "",
        repo: &place.repo,
        argv: &argv,
        dir: &place.dir,
        made: None,
        by: &by,
    };
    // Without the guard's word the environment still names the session, and nobody says which agent of it runs this.
    let found_in = args.ctx.as_ref().and_then(|c| c.session_id.clone());
    let ran_in = found_in.filter(|_| told.is_none()).unwrap_or_default();
    let v = free::run_for_duty(cx, &ask, &duty, check, &ran_in)?;
    duties::renew_quick(cx);
    out(args, &v, || {
        let exit = v["exit"].to_string();
        let id = v["id"].as_str().unwrap_or("");
        let key = if exit == "0" {
            "duties.ran"
        } else {
            "duties.ran.failed"
        };
        let mut said = t(key, &[("id", id), ("name", name), ("exit", &exit)]);
        said.push_str(&duties::ran_where(&v, &place.dir));
        if reader {
            said.push_str(&t("duties.ran.unsealed", &[]));
        }
        said
    });
    Ok(())
}

/// The code as it stands where the command runs, so that a later look can say whether it changed. What cannot be
/// read is left out, and the line on the proof then says that it is not known.
fn places_now(p: &Project) -> Vec<Value> {
    let places = crate::verify::content::places_of(p, &[]).unwrap_or_default();
    let one = |place: &crate::verify::content::Place| {
        let files = crate::verify::content::disk_hash(&place.dir, place.whole).ok()?;
        let checkout = duties::checkout_id(&place.dir);
        Some(json!({"repo": place.repo, "checkout": checkout, "files": files}))
    };
    places.iter().filter_map(one).collect()
}

/// A file name that travels: plain characters, and no form the sync takes for litter.
fn plain(name: &str) -> String {
    let fit = |c: char| c.is_ascii_alphanumeric() || ".-_".contains(c);
    let name: String = name.chars().map(|c| if fit(c) { c } else { '-' }).collect();
    // The end is kept for its extension.
    let from = name.len().saturating_sub(80);
    let name = name[from..].trim_start_matches(['.', '-']).to_string();
    match name.rsplit_once('.') {
        Some((stem, "tmp" | "swp" | "lock")) => stem.to_string(),
        _ if name.is_empty() => "file".to_string(),
        _ => name,
    }
}

fn prove(args: &Args, cx: &mut Cx, told: Option<Who>) -> R<()> {
    let p = cx.project().clone();
    let name = name_of(args)?;
    let file = args
        .flag("file")
        .ok_or_else(|| no(args, "no_file", &[("name", name)]))?;
    let book = duties::book(cx)?;
    let duty = found(args, &book, name)?.clone();
    if duty.proof == Proof::Check {
        return Err(no(args, "file_of_check", &[("name", name)]));
    }
    let job = match args.flag("job") {
        Some(job) => {
            crate::jobs::read(&p, job)?;
            job
        }
        None if args.has("job") => return Err(no(args, "no_job", &[("name", name)])),
        None => "",
    };
    // Without the guard's word the session of the environment still says where it was attached.
    let found_in = args.ctx.as_ref().and_then(|c| c.session_id.clone());
    let session = told.as_ref().map(|w| w.session.clone()).or(found_in);
    let from = p.safe_input(Path::new(file))?;
    let size = std::fs::metadata(&from)?;
    if !size.is_file() {
        return Err(no(args, "not_a_file", &[("file", file)]));
    }
    if size.len() > duties::MAX_FILE {
        return Err(no(args, "too_large", &[("file", file)]));
    }
    let bytes = std::fs::read(&from)?;
    let sha256 = util::sha256_hex(&bytes);
    let given = from.file_name().map(|n| n.to_string_lossy().into_owned());
    let kept = [name, &sha256[..8], &plain(&given.unwrap_or_default())].join("-");
    let dir = p.layout.intent_git().join("evidence");
    std::fs::create_dir_all(&dir)?;
    let copy = dir.join(kept);
    util::atomic_write(&copy, &bytes)?;
    let line = json!({
        "name": name, "set": duty.set, "proof": duty.proof,
        "file": p.layout.root_relative(&copy), "sha256": sha256,
        "by": duties::who_json(told.as_ref()), "places": places_now(&p),
        "in": session.unwrap_or_default(), "job": job,
    });
    if crate::reader::is_reader(&p) {
        duties::note(&p, &line)?;
    } else {
        append(args, cx, DUTY_PROVED, name, false, &|_| Ok(line.clone()))?;
    }
    out(
        args,
        &json!({"name": name, "file": line["file"], "sha256": sha256}),
        || {
            let file = line["file"].as_str().unwrap_or("");
            let counts = match job {
                "" => t("duties.proved.session", &[]),
                job => t("duties.proved.job", &[("job", job)]),
            };
            let mut said = vec![
                t("duties.proved", &[("name", name), ("file", file)]),
                counts,
            ];
            if duty.firm {
                said.push(t("duties.proved.firm", &[]));
            }
            said.join(" ")
        },
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_file_has_a_plain_name_that_travels() {
        assert_eq!(plain("my report.md"), "my-report.md");
        assert_eq!(plain(".hidden"), "hidden");
        assert_eq!(plain("a.lock"), "a");
        assert_eq!(plain("x~"), "x-");
        assert_eq!(plain("..."), "file");
        assert!(plain(&"é".repeat(200)).len() <= 80);
    }
}
