//! Argument parsing, dispatch and output for every `bf` command.
//!
//! Each command lives in a module of its own under `cli/`; this file keeps the argument type, the entry
//! point, `dispatch` and the helpers several commands share.

mod absent;
mod amend;
mod ask;
mod brief;
mod checkpoint;
mod clean;
mod cost;
mod doctor;
mod evidence;
mod gate;
mod group;
mod guard;
mod handin;
mod head;
mod help;
mod hook;
mod human_turn;
mod id;
mod init;
mod ledger;
mod log;
mod map;
mod mockup;
mod next;
mod page;
mod plan;
mod policy;
mod record;
mod repair;
mod repo;
mod report;
mod review;
mod run;
mod status;
mod stuck;
pub(crate) mod table;
mod test_mode;
mod unit;
mod view;

mod audit;
mod intent;
mod knowledge;
mod rules;
mod space;
mod waiting;

use crate::events;
use crate::refusal::{refuse, Fail, R};
use crate::schema;
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const VALUE_FLAGS: &[&str] = &[
    "file",
    "dir",
    "changes",
    "kind",
    "unit",
    "result",
    "role",
    "check",
    "note",
    "findings",
    "cost",
    "ref",
    "template",
    "covers",
    "canvas",
    "out",
    "checkpoint",
    "tail",
    "name",
    "outcome",
    "says",
    "branch",
    "stage",
    "subject",
    "title",
    "context",
    "options",
    "reason",
    "judgment",
    "why",
    "word",
    "scope",
    "quote",
    "for",
    "token",
    "model",
    "attempt",
    "judge",
    "accept",
    "rerun",
    "skip",
    "flaky",
    "decline",
    "fix-findings",
    "answers",
    "severity",
    "text",
    "edit",
    "resolve",
    "fix-quote",
    "need-files",
    "verdict",
    "revert",
    "wave",
    "root",
    "space",
    "intent",
    "C",
    "put-back",
    "count",
    "read",
    "follow-up",
];

#[derive(Clone, Debug)]
pub struct Args {
    pub pos: Vec<String>,
    pub flags: HashMap<String, String>,
    pub bools: HashSet<String>,
    /// Every value of each value flag, in order, for a flag that may be given more than once.
    pub multi: HashMap<String, Vec<String>>,
    pub rest: Vec<String>,
    /// The context of the command: the space and the intent it acts on, set once before it runs.
    pub ctx: Option<crate::session::Ctx>,
}

impl Args {
    pub fn parse(raw: &[String]) -> Args {
        let mut a = Args {
            pos: vec![],
            flags: HashMap::new(),
            bools: HashSet::new(),
            multi: HashMap::new(),
            rest: vec![],
            ctx: None,
        };
        let mut i = 0;
        while i < raw.len() {
            let x = &raw[i];
            if x == "--" {
                a.rest = raw[i + 1..].to_vec();
                break;
            }
            if let Some(f) = x.strip_prefix("--") {
                if let Some((k, v)) = f.split_once('=') {
                    a.flags.insert(k.to_string(), v.to_string());
                    a.multi
                        .entry(k.to_string())
                        .or_default()
                        .push(v.to_string());
                } else if VALUE_FLAGS.contains(&f)
                    && i + 1 < raw.len()
                    // `--judge` is a switch of the judge's findings turn when a flag follows it.
                    && !(f == "judge" && raw[i + 1].starts_with("--"))
                {
                    a.flags.insert(f.to_string(), raw[i + 1].clone());
                    a.multi
                        .entry(f.to_string())
                        .or_default()
                        .push(raw[i + 1].clone());
                    i += 1;
                } else {
                    a.bools.insert(f.to_string());
                }
            } else if x == "-C" && i + 1 < raw.len() {
                a.flags.insert("C".into(), raw[i + 1].clone());
                i += 1;
            } else {
                a.pos.push(x.clone());
            }
            i += 1;
        }
        a
    }
    pub(crate) fn flag(&self, k: &str) -> Option<&str> {
        self.flags.get(k).map(|x| x.as_str())
    }
    /// The context of this command. `main_with` sets it before any command runs; an `Args` made
    /// by hand has the one the flags give, over no workspace.
    pub fn context(&self) -> R<crate::session::Ctx> {
        match &self.ctx {
            Some(c) => Ok(c.clone()),
            None => resolve_ctx(self),
        }
    }
    pub(crate) fn has(&self, k: &str) -> bool {
        self.bools.contains(k)
    }
    pub(crate) fn need(&self, k: &str, what: &str) -> R<&str> {
        self.flag(k).ok_or_else(|| {
            crate::refusal::from_key("cli.need_flag", &[("flag", k), ("what", what)])
        })
    }
    pub(crate) fn pos_at(&self, i: usize, what: &str) -> R<&str> {
        self.pos
            .get(i)
            .map(|x| x.as_str())
            .ok_or_else(|| crate::refusal::from_key("cli.need_arg", &[("what", what)]))
    }
}

/// What a missing flag or argument is, named by its key `cli.what.<name>`.
pub(crate) fn what(name: &str) -> String {
    crate::strings::t(&format!("cli.what.{name}"), &[])
}

/// The judge's turn on findings (R-75): `--judge --list --token T` prints the token's findings, and
/// `--judge --file - --token T --model M` takes the verdict.
pub(crate) fn judge_findings(
    p: &Project,
    args: &Args,
    command_kind: &str,
    subject: &str,
) -> R<Value> {
    let token = args.flag("token");
    if args.has("list") {
        return crate::judge::findings::list(p, subject, token);
    }
    let source = args.need(
        "file",
        &crate::strings::t("judge_findings.cli.need_file", &[]),
    )?;
    let model = args.need(
        "model",
        &crate::strings::t("judge_findings.cli.need_model", &[]),
    )?;
    crate::artifacts::require(
        p,
        crate::artifacts::VERDICT_FINDINGS,
        &json!({"file": source, "model": model}),
    )?;
    crate::judge::findings::verdict(p, command_kind, subject, source, token, model)
}

/// The judge's forms of `bf unit release <U-n>` and `bf checkpoint release <K-n>` (R-75): `--judge --list
/// --token T`, or the verdict with `--judge --file - --token T --model M`.
pub(crate) fn judge_release(
    p: &Project,
    args: &Args,
    command_kind: &str,
    subject: &str,
) -> R<Value> {
    if !args.has("judge") {
        return Err(refuse(
            crate::strings::t("sweep_cli.join.judge_release.1", &[("command_kind", command_kind), ("subject", subject)]),
            crate::strings::t("sweep_cli.join.judge_release.2", &[]),
            &["Release a parked review or fix in the human's words with `bf checkpoint review <K> --release --quote \"<their words>\"` or `bf checkpoint fix <K> --release --quote \"<their words>\"`."],
            crate::strings::t("sweep_cli.join.result_printed", &[]),
        ));
    }
    let token = args.flag("token");
    if args.has("list") {
        return crate::judge::release::list(p, subject, token);
    }
    let source = args.need(
        "file",
        &crate::strings::t("judge_findings.cli.need_file", &[]),
    )?;
    let model = args.need(
        "model",
        &crate::strings::t("judge_findings.cli.need_model", &[]),
    )?;
    crate::artifacts::require(
        p,
        crate::artifacts::VERDICT_RELEASE,
        &json!({"file": source, "model": model}),
    )?;
    crate::judge::release::verdict(p, command_kind, subject, source, token, model)
}

pub(crate) fn read_stdin() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

pub(crate) fn read_data_in(p: &Project, path: &str) -> R<Value> {
    let safe = p.safe_input(Path::new(path))?;
    read_data(&safe.to_string_lossy())
}

pub(crate) fn read_data(path: &str) -> R<Value> {
    let text = fs::read_to_string(path).map_err(|e| {
        crate::refusal::from_key(
            "cli.read_data.unreadable",
            &[("path", path), ("error", &e.to_string())],
        )
    })?;
    if path.ends_with(".json") {
        serde_json::from_str(&text).map_err(|e| {
            crate::refusal::from_key(
                "cli.read_data.json",
                &[("path", path), ("error", &e.to_string())],
            )
        })
    } else {
        toml::from_str(&text).map_err(|e| {
            crate::refusal::from_key(
                "cli.read_data.toml",
                &[("path", path), ("error", &e.to_string())],
            )
        })
    }
}

pub(crate) fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

/// Entry point used by the binary and by in-process tests. Returns the exit code.
pub fn main_with(raw: Vec<String>) -> i32 {
    let mut args = Args::parse(&raw);
    let json_mode = args.has("json");
    // A word of the old flow gets the one answer of the table before anything else is read or resolved.
    if let Some(f) = table::old_answer(&args) {
        return fail_code(&args, json_mode, f);
    }
    // The harness ends a hook at its limit (5 s for the prompt hook): every lock the hook takes, from its
    // first step on, waits within one shared part of that limit.
    let cap = match args.pos.first().map(|x| x.as_str()) {
        Some("human-turn") => Some(crate::lock::HOOK_WAIT_MS),
        Some("hook") => crate::hooks::wait_ms(args.pos.get(1).map_or("", |x| x.as_str())),
        _ => None,
    };
    if cap.is_some() {
        crate::turn_spool::note_start();
    }
    let _cap = cap.map(crate::lock::cap_wait);
    // Every command asks the account database once, through the resolver, whatever its path (T-16).
    let _ = crate::session::home::account_home();
    let code = match resolve_ctx(&args) {
        Ok(c) => {
            args.ctx = Some(c);
            run_command(&args, json_mode)
        }
        Err(f) => {
            args.ctx = fallback_ctx(&args);
            fail_code(&args, json_mode, f)
        }
    };
    #[cfg(feature = "test_seam")]
    seam_stats();
    code
}

/// A test build writes the count of log loads and of real reads to the file `BF_TEST_LOAD_STATS` names.
/// It also writes the count of calls to the account database and the time of the call to the file
/// `BF_TEST_ACCOUNT_STATS` names, for the timing test of T-16.
#[cfg(feature = "test_seam")]
fn seam_stats() {
    use crate::session::home;
    if let Some(path) = std::env::var_os("BF_TEST_LOAD_STATS") {
        let (loads, reads) = crate::events::remembered::counts();
        let mut v = crate::loadstats::totals();
        v["loads"] = json!(loads);
        v["reads"] = json!(reads);
        let _ = fs::write(path, v.to_string());
    }
    let Some(path) = std::env::var_os("BF_TEST_ACCOUNT_STATS") else {
        return;
    };
    let home_given = home::account_home().map(|h| h.to_string_lossy().into_owned());
    let v = json!({
        "lookups": home::lookup_count(),
        "lookup_ns": home::lookup_nanos(),
        "home": home_given,
    });
    let _ = fs::write(path, v.to_string());
}

/// The briefs folder's files with their modified time and size, before a command runs.
type BriefSnap = HashMap<PathBuf, (Option<std::time::SystemTime>, u64)>;

fn brief_snapshot(dir: &Path) -> BriefSnap {
    let mut m = HashMap::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let path = e.path();
            if path.extension().and_then(|x| x.to_str()) != Some("md") {
                continue;
            }
            if let Ok(md) = e.metadata() {
                m.insert(path, (md.modified().ok(), md.len()));
            }
        }
    }
    m
}

/// Runs a command; while the run's human-absent flag is on after it, each brief the command wrote
/// carries the engine's instruction (R-74). The hook commands are left alone.
fn dispatch_stamped(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if matches!(
        cmd,
        "" | "guard" | "human-turn" | "init" | "help" | "version" | "map"
    ) {
        return dispatch(args);
    }
    // The briefs of the intent the command acts on, not of the one the folder alone would give.
    let opened = match args.ctx.as_ref() {
        // A token command acts on the intent the token was issued for (D-54, R-4).
        _ if token_place(args).is_some() => {
            let (space, intent) = token_place(args).unwrap_or_default();
            Project::discover_in(&start_dir(args), &space, &intent)
        }
        Some(c) if c.intent.is_some() => Project::discover_in(
            &start_dir(args),
            &c.space,
            c.intent.as_deref().unwrap_or_default(),
        ),
        _ => Project::discover(&start_dir(args)),
    };
    let Ok(p) = opened else {
        return dispatch(args);
    };
    let dir = p.briefs_dir();
    let before = brief_snapshot(&dir);
    let r = dispatch(args);
    // A command that changed what the map shows says so when the map is behind. `bf next` carries
    // the same note in its own answer.
    if events::take_map_touched() && cmd != "next" {
        if let Ok(st) = events::replay(&p) {
            if st.map_behind().is_some() {
                eprintln!("{}", crate::strings::t("pages.map_behind.note", &[]));
            }
        }
    }
    let after = brief_snapshot(&dir);
    let wrote: Vec<PathBuf> = after
        .iter()
        .filter(|(k, v)| before.get(*k) != Some(v))
        .map(|(k, _)| k.clone())
        .collect();
    if !wrote.is_empty() {
        if let Ok(st) = events::replay(&p) {
            if crate::absent::is_on(&st) {
                let _ = crate::absent::stamp_briefs(&wrote);
            }
        }
    }
    r
}

/// The workspace folder above the start directory, found by the file that makes a workspace, with
/// no read of its records.
fn workspace_root(start: &Path) -> Option<PathBuf> {
    let start = fs::canonicalize(start).ok()?;
    crate::store::layout::project_root(&start)
}

/// The context of the command in the order of D-51: the working copy the process runs in names the
/// intent that owns it (D-54); else the flags `--space` and `--intent` name what the call acts on; with
/// none, the session's own file names it; and only a command with no session id falls to the
/// workspace's current intent. A session with an id and no file is tied to nothing. A worker's token
/// names its own intent when the project is opened (`project_unchecked`).
fn resolve_ctx(args: &Args) -> R<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // These take their session from a payload or from nothing, or must never be blocked by the
    // session's id: the hooks, the guard, help and the version.
    if args.has("version")
        || matches!(
            cmd,
            "" | "help" | "version" | "guard" | "human-turn" | "hook" | "init"
        )
    {
        let plain = args.has("version") || matches!(cmd, "" | "help" | "version" | "guard");
        return if plain {
            crate::session::Ctx::resolve_plain(
                root.as_deref(),
                args.flag("space"),
                args.flag("intent"),
            )
        } else {
            crate::session::Ctx::resolve(root.as_deref(), args.flag("space"), args.flag("intent"))
        };
    }
    let mut resolved = crate::session::current().clone();
    if let Some(r) = &resolved.refusal {
        // `bf doctor` and `bf status` run with the id unknown, whatever the refusal but that of the
        // name rule, and read no session's state (D-51, TH-5, TH-10).
        if matches!(cmd, "doctor" | "status" | "progress") && r.spared() {
            resolved.id = None;
            resolved.source = crate::session::SessionSource::None;
        } else {
            return Err(crate::session::refusal_for(r));
        }
    }
    let c = crate::session::Ctx::resolve_for(
        root.as_deref(),
        args.flag("space"),
        args.flag("intent"),
        &resolved,
    )?;
    owned_by_copy(args, root.as_deref(), c)
}

/// The space, the intent and the id of the working copy the process runs in, from its own current
/// directory alone (D-54): a flag, a session's file or the workspace's current intent never moves it.
fn copy_owner(root: Option<&Path>) -> Option<(String, String, String)> {
    use crate::store::layout;
    let cwd = fs::canonicalize(std::env::current_dir().ok()?).ok()?;
    let (owner, id) = layout::copy_of(&fs::canonicalize(root?).ok()?, &cwd)?;
    let (space, intent) = owner.unwrap_or_else(|| {
        (
            layout::DEFAULT_SPACE.to_string(),
            layout::FIRST_INTENT.to_string(),
        )
    });
    Some((space, intent, id))
}

/// A command run inside the working copy of a unit or a checkpoint acts on the intent that owns the
/// copy, whatever the session is tied to, and is refused when its flags name another intent (R-4, D-54).
fn owned_by_copy(
    args: &Args,
    root: Option<&Path>,
    mut c: crate::session::Ctx,
) -> R<crate::session::Ctx> {
    let Some((space, intent, id)) = copy_owner(root) else {
        return Ok(c);
    };
    let other = args.flag("space").is_some_and(|s| s != space)
        || args.flag("intent").is_some_and(|i| i != intent);
    if other {
        let named = match (args.flag("space"), args.flag("intent")) {
            (Some(s), Some(i)) => format!("{s}/{i}"),
            (Some(s), None) => s.to_string(),
            (None, i) => i.unwrap_or_default().to_string(),
        };
        return Err(crate::refusal::from_key(
            "layout.copy.other_intent",
            &[
                ("named", &named),
                ("copy", &id),
                ("space", &space),
                ("intent", &intent),
            ],
        ));
    }
    c.space = space;
    c.intent = Some(intent);
    c.named = crate::session::Named::Flags;
    c.no_space = false;
    Ok(c)
}

/// What a refusal raised while the context resolves still names: the working copy's own intent, else
/// what the flags name, else the workspace's current intent (R-4).
fn fallback_ctx(args: &Args) -> Option<crate::session::Ctx> {
    let root = workspace_root(&start_dir(args));
    if let Some((space, intent, _)) = copy_owner(root.as_deref()) {
        let mut c = crate::session::Ctx::resolve_plain(root.as_deref(), Some(&space), None).ok()?;
        c.intent = Some(intent);
        c.named = crate::session::Named::Flags;
        return Some(c);
    }
    crate::session::Ctx::resolve_plain(root.as_deref(), args.flag("space"), args.flag("intent"))
        .ok()
}

/// A state folder that cannot serve the command is refused before the command reads or writes
/// anything (C-3, D-48): no state folder at all (only `bf doctor` is spared), and a key missing for a
/// project whose log or head exists (`bf doctor` and `bf status` are spared). The hooks and the
/// guard, help and the version never wait on it.
fn state_gate(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if args.has("version")
        || args.has("help")
        || matches!(
            cmd,
            "" | "help" | "version" | "guard" | "human-turn" | "hook" | "doctor"
        )
    {
        return Ok(());
    }
    if let Some(f) = crate::session::state::folder_none() {
        // Only a command that acts on a project or makes one needs the folder.
        if cmd == "init" || Project::discover(&start_dir(args)).is_ok() {
            return Err(f);
        }
        return Ok(());
    }
    if matches!(cmd, "init" | "status" | "progress") {
        return Ok(());
    }
    if let Ok(p) = Project::discover(&start_dir(args)) {
        if let Some(f) = crate::session::state::key_missing(&p) {
            return Err(f);
        }
    }
    Ok(())
}

/// The two switching commands are refused by the engine from a working copy (C-3, D-51).
fn switch_zone_gate(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    if matches!(cmd, "intent" | "space") && sub == "use" {
        if let Ok(p) = Project::discover(&start_dir(args)) {
            crate::session::refuse_switch_in_working_copy(&p)?;
        }
    }
    Ok(())
}

fn run_command(args: &Args, json_mode: bool) -> i32 {
    match state_gate(args)
        .and_then(|_| spool_ready(args))
        .and_then(|_| whole_check_gate(args))
        .and_then(|_| dispatch_stamped(args).and(events::after_command()))
    {
        Ok(()) => 0,
        Err(f) => fail_code(args, json_mode, f),
    }
}

/// Whether the command is a signed step that takes the whole check of the logs (D-229) and is gated here:
/// every step of `events::WHOLE_CHECK_STEPS` but the log check and the rotation, which read the log whole
/// themselves.
pub fn whole_check_gate_applies(args: &Args) -> bool {
    let words: Vec<&str> = args.pos.iter().map(|w| w.as_str()).collect();
    words.first() != Some(&"log") && events::is_whole_check_step(&words)
}

/// Until the signed steps take the context's cold form (U-240), each takes the whole check of the
/// workspace log here, so a workspace event changed in place is found as it was before the memo.
fn whole_check_gate(args: &Args) -> R<()> {
    if !whole_check_gate_applies(args) {
        return Ok(());
    }
    match project_unchecked(args) {
        Ok(p) => events::require_whole_workspace(&p),
        // No intent chosen: the command opens the workspace it discovers (as `cmd_doctor` does), so the
        // whole check is taken on that one. A place that opens nowhere is refused by the command itself.
        Err(_) => match crate::store::Project::discover_workspace(&start_dir(args)) {
            Ok(p) => events::require_whole_workspace(&p),
            Err(_) => Ok(()),
        },
    }
}

/// The human's messages the prompt hook left in the spool are written to their logs before a command
/// reads them (`turn_spool`): best effort for any command, and required for a command that takes the
/// human's words (`--quote`, `--fix-quote`, `--human --findings`),
/// which is also refused while the human's last message in its session has no record at all (its hook
/// was stopped before it wrote it). Words are never taken from an older message then.
fn spool_ready(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if matches!(
        cmd,
        "" | "help" | "version" | "guard" | "human-turn" | "hook" | "init"
    ) {
        return Ok(());
    }
    // Every way a command takes the human's words: `--quote`, and the human's findings of a checkpoint
    // with their quotes on standard input or a fix quote.
    let quote = args.flag("quote").is_some()
        || args.flag("fix-quote").is_some()
        || (args.has("human") && args.flag("findings").is_some());
    // The spool is found from the workspace folder alone: a command with nothing waiting opens no
    // project here and reads no session, so the check costs one folder read.
    let Some(d) = workspace_root(&start_dir(args)).and_then(|r| crate::turn_spool::dir_of_root(&r))
    else {
        return Ok(());
    };
    if quote {
        crate::turn_spool::refuse_if_lost_in(&d, crate::session::current().id.as_deref())?;
    }
    if crate::turn_spool::waiting_in(&d) {
        let Ok(p) = project_unchecked(args) else {
            return Ok(());
        };
        let drained = crate::turn_spool::drain_all(&p);
        if quote {
            drained?;
        }
    }
    Ok(())
}

fn fail_code(args: &Args, json_mode: bool, f: Fail) -> i32 {
    match f {
        Fail::Refused(mut r) => {
            // The hook commands must never block the human's prompt with exit 2.
            let hook = args.pos.first().map(|x| x == "human-turn").unwrap_or(false);
            if json_mode {
                println!("{}", pretty(&with_context(args, &r.to_json())));
            } else {
                // The first part names the space and the intent the command acted on (S-20, D-38).
                let ctx = context_raw(args);
                if !ctx.is_empty() {
                    r.refused = crate::strings::t(
                        "cli.refusal.with_context",
                        &[("refused", &r.refused), ("context", &ctx)],
                    );
                }
                eprint!("{}", r.text());
            }
            if hook {
                1
            } else {
                2
            }
        }
        Fail::Error(e) => {
            if json_mode {
                println!(
                    "{}",
                    pretty(&with_context(args, &json!({"ok": false, "error": e})))
                );
            } else {
                eprintln!("{} {e}", crate::strings::t("cli.error.prefix", &[]));
            }
            1
        }
    }
}

pub(crate) fn out(args: &Args, v: &Value, human: impl FnOnce() -> String) {
    #[cfg(feature = "test_seam")]
    if let Some((v, line)) = seam_doctor(args, v) {
        if args.has("json") {
            println!("{}", pretty(&with_context(args, &v)));
        } else {
            let t = human();
            let ctx = context_text(args);
            let text = [ctx.as_str(), t.trim_end_matches('\n'), line.as_str()]
                .iter()
                .filter(|x| !x.is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
            println!("{text}");
        }
        return;
    }
    if args.has("json") {
        println!("{}", pretty(&with_context(args, v)));
    } else {
        let t = human();
        let ctx = context_text(args);
        if !ctx.is_empty() {
            println!("{ctx}");
        }
        if t.ends_with('\n') {
            print!("{t}");
        } else {
            println!("{t}");
        }
    }
}

/// The context line of D-38 for the command's output: the space and the intent it acted on, or the
/// word for a session tied to no space. It is the first line of every output that prints data.
fn context_text(args: &Args) -> String {
    if one_value_output(args) {
        return String::new();
    }
    context_raw(args)
}

/// The first line of a human output that prints data by its own print, not through `out` (D-38).
pub(crate) fn print_context_line(args: &Args) {
    let ctx = context_text(args);
    if !ctx.is_empty() {
        println!("{ctx}");
    }
}

/// The data form of an output printed by its own print: the object with its two context fields. An
/// array is wrapped as an object with the list under `items` (D-38, R-4).
pub(crate) fn data_pretty(args: &Args, v: &Value) -> String {
    pretty(&with_context(args, v))
}

/// The outputs whose whole answer is one value a caller reads from the output as it stands: the path
/// `bf brief` prints, the id `bf id` and `bf gate open` print. Their human form carries no context
/// line, since a first line would break the caller; their data form carries the two fields. This list
/// departs from D-38 and waits for the human's decision (raised through `bf ask`).
fn one_value_output(args: &Args) -> bool {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    matches!((cmd, sub), ("brief", _) | ("id", _) | ("gate", "open"))
}

/// The context of the command in words, whatever the command.
fn context_raw(args: &Args) -> String {
    let Some(c) = &args.ctx else {
        return String::new();
    };
    if let Some((space, intent)) = worker_place(args) {
        return crate::strings::context_line(Some(&space), Some(&intent));
    }
    if c.no_space {
        return crate::strings::t("cli.context.no_space", &[]);
    }
    crate::strings::context_line(Some(&c.space), c.intent.as_deref())
}

/// The data form of an output with the two fields `space` and `intent` of the context (D-38, R-4).
fn with_context(args: &Args, v: &Value) -> Value {
    // A list is an object with the two fields and the list under the key `items` (D-38, R-4).
    if let (Some(_), Value::Array(_)) = (&args.ctx, v) {
        return with_context(args, &json!({ "items": v }));
    }
    let (Some(c), Value::Object(m)) = (&args.ctx, v) else {
        return v.clone();
    };
    let mut m = m.clone();
    let place = worker_place(args);
    if !m.contains_key("space") {
        m.insert(
            "space".into(),
            if let Some((s, _)) = &place {
                json!(s)
            } else if c.no_space {
                Value::Null
            } else {
                json!(c.space)
            },
        );
    }
    if !m.contains_key("intent") {
        m.insert(
            "intent".into(),
            match &place {
                Some((_, i)) => json!(i),
                None => json!(c.intent),
            },
        );
    }
    Value::Object(m)
}

pub(crate) fn start_dir(args: &Args) -> PathBuf {
    args.flag("C")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

/// Where the process really runs: inside a unit's or a checkpoint's working copy, by its own current
/// directory (not by `-C`). ("unit" | "checkpoint", id)
pub(crate) fn real_zone(p: &Project) -> Option<(&'static str, String)> {
    // The copy comes from the path alone, never from the intent in hand: a project opened for the
    // workspace, or for another intent than the copy's, finds the same zone (D-54, R-4).
    let cwd = fs::canonicalize(std::env::current_dir().ok()?).ok()?;
    let (_, id) = crate::store::layout::copy_of(&fs::canonicalize(&p.root).ok()?, &cwd)?;
    Some((
        if id.starts_with("K-") {
            "checkpoint"
        } else {
            "unit"
        },
        id,
    ))
}

/// A command run from inside a working copy is a worker's or a verifier's: it may report, run
/// evidence and read state, nothing else. This is the engine's own check; it does not rely on the hook.
pub(crate) fn enforce_zone(p: &Project, args: &Args) -> R<()> {
    let Some((zone, id)) = real_zone(p) else {
        return Ok(());
    };
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let evidence_ok = ["run", "verify", "fail", "unreachable", "attach"];
    let ok = match (zone, cmd) {
        (_, "status") => true,
        (_, "evidence") => evidence_ok.contains(&sub),
        (_, "ask") => true,
        // A checkpoint's working copy reports on an open sync, or as a role with its token, and puts
        // records only with a role's token (the engine checks both).
        ("checkpoint", "report") => true,
        ("unit", "report") => true,
        // The writer of a note of code knowledge hands it in from its detached copy (C-14). A working copy
        // does not read a note: nothing in the build reads it (R-24, D-22).
        ("unit", "knowledge") => sub == "put",
        // A builder puts a file it changed by mistake back to its base (U-103).
        ("unit", "unit") => matches!(sub, "restore" | "owns"),
        // A checkpoint fix's builder asks whether a path is inside its recommended list (R-48).
        ("checkpoint", "unit") => sub == "owns",
        (_, "record") => matches!(sub, "get" | "list" | "put"),
        // A checkpoint's copy reaches `bf legal finding` only to be refused with the audit round named (D-164).
        ("checkpoint", "legal") => sub == "finding",
        // A scan runs where its check runs: its receipt is for the content of this working copy.
        (_, "scan") => matches!(sub, "secrets" | "licences" | "licenses"),
        _ => false,
    };
    if ok {
        return Ok(());
    }
    let t = crate::strings::t;
    Err(refuse(
        t("cli.zone.refused", &[("cmd", cmd), ("id", &id)]),
        t("cli.zone.because", &[]),
        &[
            t("cli.zone.do_this.1", &[]).as_str(),
            t("briefs_roles.zone.step_from_copy", &[]).as_str(),
        ],
        t("cli.zone.worked_when", &[]),
    ))
}

/// Whether the context is a session's space with no intent.
pub(crate) fn session_without_intent(args: &Args) -> bool {
    use crate::session::Named;
    args.ctx
        .as_ref()
        .is_some_and(|c| c.named == Named::Session && c.intent.is_none() && !c.no_space)
}

pub(crate) fn project_unchecked(args: &Args) -> R<Project> {
    // The context says where the call acts (D-51): the intent a worker's token names comes first (D-54);
    // then an intent the context names, by a flag or by the session's file or, for a command with no
    // session id, the workspace's current intent, is opened; a session with no intent opens the
    // workspace; the arm at the end opens the project as found from the start directory, which for an
    // old project is its flat first intent, and which no session or command reaches by itself.
    let token_at = token_place(args);
    if let (Some((space, intent)), Some(key)) = (&token_at, token_key(args)) {
        let other = args.flag("space").is_some_and(|s| s != space)
            || args.flag("intent").is_some_and(|i| i != intent);
        if other {
            let named = match (args.flag("space"), args.flag("intent")) {
                (Some(s), Some(i)) => format!("{s}/{i}"),
                (Some(s), None) => s.to_string(),
                (None, i) => i.unwrap_or_default().to_string(),
            };
            return Err(crate::refusal::from_key(
                "layout.token.other_intent",
                &[
                    ("named", &named),
                    ("key", &key),
                    ("space", space),
                    ("intent", intent),
                ],
            ));
        }
    }
    let p = match args.ctx.as_ref() {
        _ if token_at.is_some() => {
            let (space, intent) = token_at.unwrap_or_default();
            Project::discover_in(&start_dir(args), &space, &intent)?
        }
        Some(c) if c.intent.is_some() => Project::discover_in(
            &start_dir(args),
            &c.space,
            c.intent.as_deref().unwrap_or_default(),
        )?,
        Some(c) if c.from_flags() => {
            let p = Project::discover(&start_dir(args))?;
            if c.space != p.space() {
                return Err(crate::refusal::from_key(
                    "layout.space.needs_intent",
                    &[("space", &c.space), ("opened", p.space())],
                ));
            }
            p
        }
        // A session in a space with no intent opens the workspace of that space with no intent and
        // the space's own policy, never the first intent of the default space (D-51, R-15).
        // The default space is treated the same: its session with no intent reads the workspace, not
        // default/first. A worker's command from inside its working copy acts on the intent that owns
        // the copy (`owned_by_copy` sets it, so it takes the second arm); a worker's token command that fits the command opens the
        // intent the token was issued for in the first arm, whatever the session is tied to.
        Some(c) if session_without_intent(args) && !worker_form(args) => {
            let mut p = Project::discover_workspace(&start_dir(args))?;
            enforce_zone(&p, args)?;
            // The policy of the default space was read when the workspace opened, against the head of the
            // flat first intent of an old project, or by its file alone when there is none: it stays.
            p.layout.space = c.space.clone();
            p.layout.intent = None;
            if c.space != crate::store::layout::DEFAULT_SPACE {
                let (pol, state) = crate::policy::space::load_space(&p)?;
                p.policy = pol;
                p.policy_state = state;
            }
            return Ok(p);
        }
        _ => Project::discover(&start_dir(args))?,
    };
    enforce_zone(&p, args)?;
    Ok(p)
}

/// The commands that answer for a session tied to nothing with no intent in hand: they read, and name
/// that no intent is chosen (S-11, D-51). `status`, `next` and `log` answer from the workspace alone
/// (`no_intent_answer`); `progress` and `doctor` only read.
const READS_WITH_NO_INTENT: &[&str] = &[
    "status", "progress", "next", "doctor", "log", "policy", "waiting",
];

/// The key of the token in the tokens file (`<subject>:<role>[:...]`), when the file holds it.
fn token_owner(p: &Project, token: &str) -> Option<String> {
    crate::run::read_tokens(p)
        .as_object()?
        .iter()
        .find(|(_, v)| v.as_str() == Some(token))
        .map(|(k, _)| k.clone())
}

/// Whether the check the attach names is the review check the token's subject and kind own: a gate's
/// own `<gate>-review` for the design token of that gate (naming no amendment); for an amendment's
/// design token the `amendment-review` or, for a stage kind, that stage's review, naming no other
/// amendment; for the UI/UX verifier's token the design UI/UX verification, naming no other amendment (the
/// token itself names its amendment: `--amendment` is no value flag, only its `=` form is read).
fn owns_review_check(p: &Project, args: &Args, subject: &str, role: &str, kind: &str) -> bool {
    let Some(id) = args.pos.get(2) else {
        return false;
    };
    let Some(rec) = p.get_record(id).ok().flatten() else {
        return false;
    };
    if rec.get("kind").and_then(|v| v.as_str()) != Some("check") {
        return false;
    }
    let named = rec.get("named").and_then(|v| v.as_str()).unwrap_or("");
    let amendment = args.flag("amendment");
    let stage_review = format!("{kind}-review");
    if role == "uiux-verifier" {
        return named == "design-uiux-verification" && amendment.is_none_or(|a| a == subject);
    }
    if subject == crate::roles::DESIGN {
        return amendment.is_none() && named == stage_review;
    }
    amendment.is_none_or(|a| a == subject)
        && (named == crate::checks::AMENDMENT_REVIEW
            || (kind != "amendment" && named == stage_review))
}

/// Whether the command is one of the few forms that consume a role token, for the subject and the
/// role the token was issued for (D-51, R-4). Each form names the subject it acts on and the roles
/// that run it. A form whose subject or role is not matched here is no exempt form: every `record
/// put`, `checkpoint` and `amend` form, `review` and `unit accept` are refused with the steps.
/// `record put` stays refused for every token, the design reviewer's finding included (F-932): the
/// token proves a subject and a role, not the kind of the record the file holds, so no form of it is
/// matched here; a worker whose conductor is tied to nothing reports blocked first, and stops and
/// says so in its final answer only when that report is refused, or when it is the design reviewer
/// or an amendment's stage agent, who have no blocked report.
fn token_fits_command(p: &Project, args: &Args, key: &str) -> bool {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let mut parts = key.split(':');
    let subject = parts.next().unwrap_or("");
    let role = parts.next().unwrap_or("");
    if subject.is_empty() || role.is_empty() {
        return false;
    }
    // The subject flags the command names must all be the token's subject.
    let flags_fit = |names: &[&str]| {
        names
            .iter()
            .filter_map(|f| args.flag(f))
            .all(|n| n == subject)
    };
    // A role the command names must be the token's own.
    if args.flag("role").is_some_and(|r| r != role) {
        return false;
    }
    match cmd {
        // The report of the token's own unit or checkpoint, in the token's own role.
        "report" => {
            args.pos.get(1).map(|x| x.as_str()) == Some(subject)
                && flags_fit(&["unit", "subject", "checkpoint", "amendment"])
        }
        // The engine's evidence commands, only when a flag names the token's own subject: a form
        // that names none (`--probe`) is matched to nothing and is refused.
        "evidence" => {
            // The design reviewer and the UI/UX verifier work in the main checkout and attach their
            // own review with `bf evidence attach <check> <file> --token <t>`, which names no unit
            // (token key `<subject>:<role>:<kind>`). Only that one subcommand, only for those two
            // roles, only on the review check the token's own subject and kind own (the record
            // named on the command is read, never trusted by its ID), and a kind or an amendment
            // the command names must be the token's own.
            if sub == "attach" && matches!(role, "design-reviewer" | "uiux-verifier") {
                let kind = parts.next().unwrap_or("");
                return args.flag("unit").is_none()
                    && args.flag("checkpoint").is_none()
                    && args.flag("kind").is_none_or(|k| k == kind)
                    && owns_review_check(p, args, subject, role, kind);
            }
            matches!(sub, "run" | "verify" | "fail" | "unreachable" | "attach")
                && matches!(role, "builder" | "verifier")
                && ["unit", "checkpoint"]
                    .iter()
                    .any(|f| args.flag(f).is_some())
                && flags_fit(&["unit", "checkpoint"])
        }
        // The writer of a note hands in the note of its own repository with its token (C-14).
        "knowledge" => {
            sub == "put"
                && role == crate::knowledge::ROLE
                && subject.strip_prefix("KN-") == args.pos.get(2).map(|x| x.as_str())
        }
        // An agent claims the kind of work its token names, whichever key the token holds (C-28).
        "roles" => sub == "claim",
        // The proposer of rules hands in its proposals with its own token and no other command.
        "rules" => {
            sub == "propose" && role == crate::rules::ROLE && subject == crate::rules::SUBJECT
        }
        // A builder starts or restores a file of its own unit.
        "unit" => {
            matches!(sub, "start" | "restore")
                && role == "builder"
                && args.pos.get(2).map(|x| x.as_str()) == Some(subject)
                && flags_fit(&["unit", "subject"])
        }
        _ => false,
    }
}

/// The intent a worker's command belongs to, found from the path of its working copy or from the token it
/// carries, and never from the flat first intent in hand: the project opened on that intent, and the key of
/// the token when the command carries one the intent holds (D-51, D-54, R-4). A working copy is the one
/// the process runs in, not one that `-C` names from elsewhere.
fn worker_intent(args: &Args) -> Option<(Project, Option<String>)> {
    let p = Project::discover_workspace(&start_dir(args)).ok()?;
    if args.flag("C").is_none() {
        let cwd = fs::canonicalize(std::env::current_dir().ok()?).ok()?;
        if let Some((owner, _)) =
            crate::store::layout::copy_of(&fs::canonicalize(&p.root).ok()?, &cwd)
        {
            let q = match owner {
                Some((space, intent)) => p.clone().with_intent(&space, &intent).ok()?,
                None if p.layout.has_intent() => p,
                None => return None,
            };
            return Some((q, None));
        }
    }
    let token = args
        .flag("token")
        .map(str::trim)
        .filter(|t| !t.is_empty())?;
    crate::store::layout::intents_of(&p.root)
        .into_iter()
        .find_map(|(space, intent)| {
            let q = p.clone().with_intent(&space, &intent).ok()?;
            let key = token_owner(&q, token)?;
            Some((q, Some(key)))
        })
}

/// Whether the command is a worker's, whose intent is not the session's: it runs from inside a
/// working copy, which belongs to the intent that owns it, or it consumes a role token the intent
/// issued, for that token's own unit or checkpoint and role (D-51, R-4). Nothing else counts.
fn worker_form(args: &Args) -> bool {
    match worker_intent(args) {
        Some((_, None)) => true,
        Some((q, Some(key))) => token_fits_command(&q, args, &key),
        None => false,
    }
}

/// The space and the intent a role token that fits the command was issued for: the one place a token
/// command opens, prints and logs in, whatever the session is tied to (D-54, R-4).
fn token_place(args: &Args) -> Option<(String, String)> {
    args.flag("token")?;
    match worker_intent(args) {
        Some((q, Some(key))) if token_fits_command(&q, args, &key) => {
            Some((q.space().to_string(), q.intent().to_string()))
        }
        _ => None,
    }
}

/// The key of the token in hand, when it fits the command.
fn token_key(args: &Args) -> Option<String> {
    match worker_intent(args) {
        Some((q, Some(key))) if token_fits_command(&q, args, &key) => Some(key),
        _ => None,
    }
}

/// The space and the intent a worker's command acts on, when the session is tied to nothing: the
/// intent whose working copy or token it is (D-51, D-38).
fn worker_place(args: &Args) -> Option<(String, String)> {
    // A token command acts on the token's intent, whatever the session is tied to.
    if let Some(place) = token_place(args) {
        return Some(place);
    }
    no_intent_ctx(args)?;
    let (q, key) = worker_intent(args)?;
    if key.is_some_and(|k| !token_fits_command(&q, args, &k)) {
        return None;
    }
    Some((q.space().to_string(), q.intent().to_string()))
}

/// `bf view` and `bf render` of a page that belongs to no intent: the workspace, space and rules pages
/// read the whole workspace, so they answer with no intent in hand and while a policy waits (S-1, S-3, S-4).
fn reads_workspace_page(args: &Args) -> bool {
    matches!(
        args.pos.first().map(|x| x.as_str()),
        Some("view" | "render")
    ) && args
        .pos
        .get(1)
        .is_some_and(|k| crate::view::workspace::handles(k))
}

/// `bf roles list` and `bf roles show` print the catalogue of roles, which belongs to no intent, so
/// they answer with no intent in hand.
fn reads_roles_catalogue(args: &Args) -> bool {
    args.pos.first().map(|x| x.as_str()) == Some("roles")
        && matches!(args.pos.get(1).map(|x| x.as_str()), Some("list" | "show"))
}

/// The context of a call that works on no intent: a session with an id and no intent in its file acts
/// in none, whatever the workspace's current intent and however many intents are open; a command with no
/// session id acts in none when no intent is current (D-51).
fn no_intent_ctx(args: &Args) -> Option<&crate::session::Ctx> {
    let c = args.ctx.as_ref()?;
    // A command with no session id and no current intent acts in none either (D-51).
    if c.from_flags() || c.intent.is_some() {
        return None;
    }
    Some(c)
}

/// A call that works on no intent (`no_intent_ctx`) acts in none: a command that needs an intent is
/// refused with the steps before the project opens on any intent (D-51). A worker's command
/// (`worker_form`) acts on its working copy's or its token's intent, and the reads that answer for no
/// intent are spared.
pub(crate) fn refuse_no_intent(args: &Args) -> R<()> {
    if no_intent_ctx(args).is_none() {
        return Ok(());
    }
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // `bf log` of no intent is the workspace's log; the forms that read an intent's own log need one.
    let reads_intent_log =
        cmd == "log" && (args.has("whole") || (args.has("verify") && !args.has("all")));
    let policy_accept = cmd == "policy" && args.pos.get(1).map(|x| x.as_str()) == Some("accept");
    if (READS_WITH_NO_INTENT.contains(&cmd)
        || reads_workspace_page(args)
        || reads_roles_catalogue(args))
        && !reads_intent_log
        && !policy_accept
    {
        return Ok(());
    }
    if worker_form(args) {
        return Ok(());
    }
    // A command with no session id and no current intent, as in the human's own terminal: the steps
    // name `--intent` and never `bf intent use` (D-51, S-20).
    if no_intent_ctx(args).is_some_and(|c| c.session_id.is_none()) {
        // Where no workspace lies the command's own refusal says so.
        if Project::discover_workspace(&start_dir(args)).is_err() {
            return Ok(());
        }
        return Err(no_id_refusal(args, cmd));
    }
    // A policy is accepted for a space the session works in (D-52): a session in a space with no intent
    // takes the policy of that space, and the policy of the default space is held by an intent's log.
    if cmd == "policy" {
        if session_without_intent(args) {
            let space = args
                .ctx
                .as_ref()
                .map(|c| c.space.as_str())
                .unwrap_or_default();
            if space != crate::store::layout::DEFAULT_SPACE {
                return Ok(());
            }
            return Err(crate::refusal::from_key(
                "layout.space.session_needs_intent",
                &[("space", space)],
            ));
        }
        return Err(crate::refusal::from_key(
            "decisions.turn.tied_to_nothing",
            &[("space", crate::store::layout::DEFAULT_SPACE)],
        ));
    }
    Err(crate::refusal::from_key(
        "cli.refusal.session_no_intent",
        &[("command", cmd)],
    ))
}

/// The open intents of the workspace of the command, by space and name, with their states, or none
/// when the workspace cannot be read.
fn open_with_states(args: &Args) -> Vec<(String, String, String)> {
    let Ok(p) = Project::discover_workspace(&start_dir(args)) else {
        return Vec::new();
    };
    let open = crate::session::notice::open_intents(&p).unwrap_or_default();
    states_of(&p, open)
}

/// The open intents with the state of each, from the list already read.
fn states_of(p: &Project, open: Vec<(String, String)>) -> Vec<(String, String, String)> {
    open.into_iter()
        .map(|(s, i)| {
            let st = crate::intents::derive(p, &s, &i)
                .map(|d| intent::state_text(d.state))
                .unwrap_or_default();
            (s, i, st)
        })
        .collect()
}

/// The refusal of a command that needs an intent when it carries no session id and no intent is
/// current: the reason says so, and the steps list the open intents and name `--intent` (S-20).
fn no_id_refusal(args: &Args, cmd: &str) -> crate::refusal::Fail {
    use crate::strings::t;
    let open = open_with_states(args);
    let list = open
        .iter()
        .map(|(s, i, _)| {
            t(
                "cli.refusal.no_intent_chosen.item",
                &[("name", i), ("space", s)],
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let stem = if open.is_empty() {
        "cli.refusal.no_intent_chosen.no_id_none_open"
    } else {
        "cli.refusal.no_intent_chosen.no_id"
    };
    crate::refusal::from_key(stem, &[("command", cmd), ("intents", &list)])
}

/// The answer of `bf status` and `bf next` for a session that works on no intent: the open intents of
/// the workspace, by name and space, and nothing of any intent's run. It opens no intent, writes to no
/// intent's log and issues no token (D-51, S-11).
fn no_intent_answer(args: &Args) -> R<()> {
    let p = Project::discover_workspace(&start_dir(args))?;
    enforce_zone(&p, args)?;
    let open = crate::session::notice::open_intents(&p)?;
    if let Some(c) = &args.ctx {
        let _ = crate::session::settle(&p, c);
    }
    let space = args
        .ctx
        .as_ref()
        .filter(|c| !c.no_space)
        .map(|c| c.space.clone());
    let no_id = args.ctx.as_ref().is_some_and(|c| c.session_id.is_none());
    let rows = states_of(&p, open.clone());
    let v = json!({
        "open_intents": open.iter().map(|(s, i)| json!({"space": s, "intent": i})).collect::<Vec<_>>(),
        "intents": rows.iter().map(|(s, i, st)| json!({"space": s, "intent": i, "state": st, "current": false})).collect::<Vec<_>>(),
        "state": if open.is_empty() { "empty" } else if no_id { "none-chosen-no-id" } else { "none-chosen" },
    });
    let cmd_status = args.pos.first().map(|x| x.as_str()) == Some("status");
    out(args, &v, || {
        let tt = crate::strings::t;
        let chosen = cmd_status && !open.is_empty() && (no_id || space.is_none());
        if !chosen {
            return crate::session::notice::lines(
                &crate::strings::t,
                Some(&open),
                space.as_deref(),
            )
            .join("\n");
        }
        // none-chosen and none-chosen-no-id: the open intents by name, space and state, none marked
        // as current or as a default (S-11).
        let mut lines: Vec<String> = Vec::new();
        if no_id {
            lines.push(tt("cli.status.no_intent_chosen.no_id", &[]));
        } else {
            lines.push(tt("cli.status.no_space", &[]));
            lines.push(tt("cli.status.no_intent_chosen", &[]));
        }
        for (s, i, st) in &rows {
            lines.push(tt(
                "cli.status.no_intent_chosen.item",
                &[("name", i), ("space", s), ("state", st)],
            ));
        }
        if no_id {
            lines.push(tt("cli.status.no_intent_chosen.no_id.way", &[]));
        }
        lines.retain(|l| !l.trim().is_empty());
        lines.join("\n")
    });
    Ok(())
}

/// The project, after checking that the log is intact and matches the state head: every command
/// that reads or changes state goes through this, so a rolled-back or damaged log is refused.
pub(crate) fn project(args: &Args) -> R<Project> {
    refuse_no_intent(args)?;
    let p = project_unchecked(args)?;
    // A project with no intent in hand can build no path of an intent: a command that is no read of
    // the workspace is refused with the steps, never run on it.
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    if !p.layout.has_intent()
        && !READS_WITH_NO_INTENT.contains(&cmd)
        && !reads_workspace_page(args)
        && !reads_roles_catalogue(args)
    {
        return Err(crate::refusal::from_key(
            "cli.refusal.session_no_intent",
            &[("command", cmd)],
        ));
    }
    // A session in a space with no intent opens no intent: it has no log to check.
    if p.layout.has_intent() {
        refuse_archived(args, &p)?;
        // `bf waiting` and `bf status` print the hold of a policy that waits, so they are not refused by it.
        if matches!(cmd, "waiting" | "status") || reads_workspace_page(args) {
            // The refusal of the policy was also what turned away an intent that does not exist.
            let known = crate::store::layout::intents_of(&p.root)
                .iter()
                .any(|(s, i)| s == p.space() && i == p.intent());
            if !known {
                return Err(crate::refusal::from_key(
                    "cli.intents.unknown",
                    &[("space", p.space()), ("name", p.intent())],
                ));
            }
        } else {
            require_policy(&p)?;
        }
        events::require_chain(&p)?;
    }
    if let Some(c) = &args.ctx {
        let _ = crate::session::settle(&p, c);
    }
    Ok(p)
}

/// An archived intent takes no engine work: the work commands are refused and name the way to
/// unarchive it. The commands that only read still answer (R-7).
fn refuse_archived(args: &Args, p: &Project) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    let sub = args.pos.get(1).map(|x| x.as_str()).unwrap_or("");
    let work = match cmd {
        "next" | "report" => true,
        "record" => matches!(sub, "put" | "apply"),
        "gate" => matches!(sub, "open" | "approve"),
        "run" | "unit" => sub == "start",
        "amend" => sub == "open",
        _ => false,
    };
    if !work {
        return Ok(());
    }
    let reg = crate::intents::Registry::load(p)?;
    if reg
        .intent(p.space(), p.intent())
        .is_some_and(|i| i.archived)
    {
        return Err(crate::refusal::from_key(
            "cli.intents.work_archived",
            &[("space", p.space()), ("name", p.intent())],
        ));
    }
    Ok(())
}

/// Every command runs on the policy the human accepted. A file on disk that differs is refused.
/// The refusal is the hold of the kind `policy`, built by the wait registry (D-61).
fn require_policy(p: &Project) -> R<()> {
    match crate::waits::policy_refusal(p) {
        Some(f) => Err(f),
        None => Ok(()),
    }
}

/// Whether this build is the test build of C-3 (the cargo feature `test_seam`).
pub const TEST_SEAM: bool = cfg!(feature = "test_seam");

/// `bf --version` and `bf version`: the version, and in `--json` the fixed field `test_seam`. A test
/// build says so to the human too (TH-5).
fn print_version(args: &Args) {
    if args.has("json") {
        println!(
            "{}",
            pretty(&json!({"version": env!("CARGO_PKG_VERSION"), "test_seam": TEST_SEAM}))
        );
        return;
    }
    println!(
        "{}",
        crate::strings::t(
            "cli.version.line",
            &[("version", env!("CARGO_PKG_VERSION"))]
        )
    );
    // The line and its key exist only in a build with the feature (C-3, TH-5).
    #[cfg(feature = "test_seam")]
    println!("{}", crate::strings::t("cli.version.test_seam_build", &[]));
}

/// The test build acts on no project that has a folder in the real state folder (C-3), and only
/// while `BF_TEST_ACCOUNT_HOME` is set. The real state folder is the one the resolver's single
/// lookup gave; nothing here asks the account database again.
#[cfg(feature = "test_seam")]
fn seam_refuse_real_project(args: &Args) -> R<()> {
    use crate::session::home;
    if !home::seam_set() {
        return Ok(());
    }
    let Some(state) = home::real_state_folder() else {
        return Ok(());
    };
    let Ok(p) = Project::discover(&start_dir(args)) else {
        return Ok(());
    };
    if home::state_folder_holds_project(&state, &p.config.project_id) {
        return Err(crate::refusal::from_key(
            "cli.refuse.test_seam_real_project",
            &[],
        ));
    }
    Ok(())
}

/// What `bf doctor` of a test build adds to its answer: the field `test_seam_checked_state_folder`
/// and, for the human, the line `cli.doctor.test_seam_build` (C-3, TH-5). The doctor's own output is
/// the engine's, not copied.
#[cfg(feature = "test_seam")]
fn seam_doctor(args: &Args, v: &Value) -> Option<(Value, String)> {
    if args.pos.first().map(|x| x.as_str()) != Some("doctor") || args.has("perf") {
        return None;
    }
    let mut v = v.clone();
    let checked = crate::session::home::real_state_folder()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    v["test_seam_checked_state_folder"] = json!(checked);
    Some((v, crate::strings::t("cli.doctor.test_seam_build", &[])))
}

fn dispatch(args: &Args) -> R<()> {
    let cmd = args.pos.first().map(|x| x.as_str()).unwrap_or("");
    // `bf --version` is the one command a test build answers anywhere.
    if args.has("version") && args.pos.is_empty() {
        print_version(args);
        return Ok(());
    }
    #[cfg(feature = "test_seam")]
    {
        seam_refuse_real_project(args)?;
    }
    switch_zone_gate(args)?;
    // `--help` and `-h` anywhere print the usage.
    if args.has("help") || args.pos.iter().any(|x| x == "-h") {
        println!("{}", help::help_text());
        return Ok(());
    }
    // A word of the new flow, or one that changed its meaning, goes to its handler in the table.
    if let Some(h) = table::handler(args) {
        return h(args);
    }
    // A session that works on no intent opens none for its reads (D-51).
    if matches!(cmd, "status" | "next") && no_intent_ctx(args).is_some() && !worker_form(args) {
        // `bf next` with no session id and no current intent is refused with the `--intent` step.
        if cmd == "next" && args.ctx.as_ref().is_some_and(|c| c.session_id.is_none()) {
            return Err(no_id_refusal(args, cmd));
        }
        return no_intent_answer(args);
    }
    match cmd {
        "" | "help" | "--help" | "-h" => {
            println!("{}", help::help_text());
            Ok(())
        }
        "version" => {
            print_version(args);
            Ok(())
        }
        "guard" => guard::cmd_guard(args),
        "init" => init::cmd_init(args),
        "human-turn" => human_turn::cmd_human_turn(args),
        "hook" => hook::cmd_hook(args),
        "id" => id::cmd_id(args),
        "record" => record::cmd_record(args),
        "checks" | "scan" | "legal" | "preset" | "uiux" | "roles" => group::cmd_group(args, cmd),
        "ledger" => ledger::cmd_ledger(args),
        "plan" => plan::cmd_plan(args),
        "run" => run::cmd_run(args),
        "status" => status::cmd_status(args),
        "progress" => status::cmd_progress(args),
        "log" => log::cmd_log(args),
        "next" => next::cmd_next(args),
        "report" => {
            report::cmd_report(args)?;
            // A report closes the work of a binding made with no token (D-198); the table is rewritten.
            if let Ok(p) = project(args) {
                let _ = crate::guard::bind::tokens_changed(&p);
            }
            Ok(())
        }
        "review" => review::cmd_review(args),
        "brief" => brief::cmd_brief(args),
        "unit" => unit::cmd_unit(args),
        "evidence" => evidence::cmd_evidence(args),
        "checkpoint" => checkpoint::cmd_checkpoint(args),
        "gate" => gate::cmd_gate(args),
        "test-mode" => test_mode::cmd_test_mode(args),
        "mockup" => mockup::cmd_mockup(args),
        "view" => view::cmd_view(args),
        "render" => view::cmd_render(args),
        "ask" => ask::cmd_ask(args),
        "answer" => ask::cmd_answer(args),
        "questions" => ask::cmd_questions(args),
        "amend" => amend::cmd_amend(args),
        "cost" => cost::cmd_cost(args),
        "repo" => repo::cmd_repo(args),
        "repair" => repair::cmd_repair(args),
        "page" => page::cmd_page(args),
        "hand-in" => handin::cmd_hand_in(args),
        "map" => map::cmd_map(args),
        "stuck" => stuck::cmd_stuck(args),
        "policy" => policy::cmd_policy(args),
        "head" => head::cmd_head(args),
        "absent" => absent::cmd_absent(args),
        "doctor" => doctor::cmd_doctor(args),
        "clean" => clean::cmd_clean(args),
        "intent" => intent::cmd_intent(args),
        "space" => space::cmd_space(args),
        "waiting" => waiting::cmd_waiting(args),
        "knowledge" => knowledge::cmd_knowledge(args),
        "rules" => rules::cmd_rules(args),
        "audit" => audit::cmd_audit(args),
        other => Err(crate::refusal::from_key(
            "cli.unknown_command",
            &[("command", other)],
        )),
    }
}

/// The answer of a command group this version names and does not build: one refusal, one key.
pub(crate) fn not_built(command: &str) -> Fail {
    crate::refusal::from_key("cli.not_built", &[("command", command)])
}

pub(crate) fn kind_arg(name: &str) -> R<&'static schema::Kind> {
    schema::kind_by_name(name)
        .ok_or_else(|| crate::refusal::from_key("cli.kind_arg", &[("name", name)]))
}
