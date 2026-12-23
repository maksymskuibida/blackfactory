//! Who is calling: the pass for the commands that need to know their caller.
//!
//! The engine process sees no session or agent id of its own; only the guard sees them, in the payload of the
//! hook. So the guard files a signed, one-use pass for a call of a command that must know who runs it
//! (`bf verify start`, `bf verify record`, `bf verdict ask`, `bf verdict give`, `bf oldrun ask`, `bf oldrun read`, `bf oldrun clear`), and the command takes that pass. `bf verify run`
//! looks for one too (`runner`), so that the receipt can say who ran it, and the guard files it for every
//! line that holds the run. The commands of the lead's tools (`TOOLS`) and those that print a list for the human
//! (`LISTS`) are filed the same way. The pass says
//! the session and the agent, and nothing else: the command decides what the identity means.
//!
//! A command with no pass is refused, never let through as nobody: a call outside the harness (a plain
//! terminal) cannot be told from a forgery. A pass is found by what the command is (its words and its token),
//! so two callers that run the same line side by side contest the pass and both are refused.
//!
//! A pass of the lead's tools that its line did not use would name its owner to somebody else's call with the same
//! words. So it ends with the tool call it was filed for: at the hook after the tool, at the caller's next tool call
//! and at the end of the caller's turn, whichever comes first (`call_ended`, `turn_ended`). The passes of the other
//! commands end the same way, for a call that stopped before it took its pass. A line that may make such a call beyond
//! its own pass spoils the passes of others for as long as it is under way (`lines`).

use super::{absent, caller_pass_dir, state_dir};
use crate::adapter::DATA;
use crate::cli::Args;
use crate::judge::PASS_SECS;
use crate::refusal::{from_key, R};
use crate::shellparse::{commands, engine_calls};
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

mod lines;

/// The start of the name of a caller's pass.
pub const PASS_PREFIX: &str = "caller-pass-";

/// The commands that need to know their caller: the word and the sub-word.
const CALLERS: &[(&str, &str)] = &[
    ("verify", "start"),
    ("verify", "record"),
    ("verdict", "ask"),
    ("verdict", "give"),
    ("oldrun", "ask"),
    ("oldrun", "read"),
    ("oldrun", "clear"),
];

/// A verifier's run and the commands of the lead's tools, which count without a pass too: the one that looks for
/// the pass then says that the engine could not tell the caller.
const TOOLS: &[(&str, &str)] = &[
    RUN,
    ("hooks", "add"),
    ("hooks", "remove"),
    ("hooks", "setter"),
    ("duty", "add"),
    ("duty", "drop"),
    ("duty", "run"),
    ("duty", "prove"),
    ("job", "handback"),
    ("watch", ""),
    ("pulse", ""),
    ("cleanup", "add"),
    ("cleanup", "done"),
    ("cleanup", "stays"),
    PROPOSE,
];

/// Any session may propose a rule, and only a lead sets one for its intent with the same command.
const PROPOSE: (&str, &str) = ("rule", "propose");

/// The commands that print a list. What they print counts as shown to the human only when the main session runs
/// them, so they are named like the lead's tools.
const LISTS: &[(&str, &str)] = &[
    ("next", ""),
    NEXT_DATA,
    ("status", ""),
    ("waiting", ""),
    ("ledger", ""),
    ("decision", "list"),
    ("hooks", "list"),
    ("cleanup", ""),
];

/// `bf next --json`. It shows the human nothing, and still tells a lead what it tells no agent. It has a name of its
/// own, so that it never contests a list that is printed for the human.
const NEXT_DATA: (&str, &str) = ("next", "--json");

/// A verifier's run. Each tool call that makes one has a pass of its own, which serves every run of its line.
const RUN: (&str, &str) = ("verify", "run");

/// The commands of the lead's tools that say no to a caller under another. An agent that the engine loses sight of
/// would count as its session there, so its pass serves every call of its line. For a line in the background it stays
/// after the agent's turn for as long as any pass that waits.
const RULES: &[(&str, &str)] = &[
    ("hooks", "add"),
    ("hooks", "remove"),
    ("hooks", "setter"),
    ("duty", "add"),
    ("duty", "drop"),
    ("cleanup", "add"),
    ("cleanup", "done"),
    ("cleanup", "stays"),
    PROPOSE,
];

/// The row of `TOOLS` or `LISTS` the call belongs to. One with no sub-word stands for every call of its word. The data
/// form of a list shows nobody anything and has none, but for [`NEXT_DATA`].
fn tool_of(args: &Args) -> Option<(&'static str, &'static str)> {
    let word = args.pos.first()?.as_str();
    if word == NEXT_DATA.0 && args.has("json") {
        return Some(NEXT_DATA);
    }
    let sub = args.pos.get(1).map_or("", |s| s.as_str());
    let of = |rows: &[(&'static str, &'static str)]| {
        let mut rows = rows.iter().copied();
        rows.find(|(w, s)| *w == word && (s.is_empty() || *s == sub))
    };
    of(TOOLS).or_else(|| of(LISTS).filter(|_| !args.has("json")))
}

/// What a call of the lead's tools is about, part by part, so that two callers at two things do not contest one
/// pass, and a pass that a line did not use serves no other act.
fn tool_parts(word: &str, sub: &str, args: &Args) -> Vec<String> {
    let at = |i: usize| args.pos.get(i).cloned().unwrap_or_default();
    match (word, sub) {
        ("hooks", "add") => {
            let mut parts = args.pos[2..].to_vec();
            let mut flags: Vec<String> = args.bools.iter().cloned().collect();
            flags.extend(args.multi.iter().map(|(k, v)| format!("{k}={v:?}")));
            flags.sort();
            parts.extend(flags);
            parts
        }
        ("hooks", "setter") | ("cleanup", "add") => vec![at(2), at(3)],
        ("duty", "prove") => vec![at(2), args.flag("file").unwrap_or("").to_string()],
        PROPOSE => vec![args.flag("level").unwrap_or("").to_string()],
        RUN => vec![args.flag("token").unwrap_or("").trim().to_string()],
        ("watch" | "pulse", _) => Vec::new(),
        _ if LISTS.contains(&(word, sub)) => Vec::new(),
        _ => vec![at(2)],
    }
}

/// Whether the shell may change a word that the guard takes as written, because nothing shows whether it was quoted.
/// In a verifier's run a variable may hold another token.
fn may_change(args: &Args) -> bool {
    let all_as_written = |text| {
        let mut words = args.pos.iter().chain(args.multi.values().flatten());
        words.all(|w| as_written(w, text))
    };
    match tool_of(args) {
        Some(("hooks", "add")) => !all_as_written(false),
        Some(RUN) => !all_as_written(true),
        _ => false,
    }
}

/// Whether the shell hands a word on as it is written, as far as the word shows it. A text may hold the signs of
/// a pattern: only a variable or a command in it changes.
fn as_written(part: &str, text: bool) -> bool {
    let changes = |c: char| matches!(c, '$' | '`') || (!text && matches!(c, '*' | '?' | '[' | '{'));
    !part.contains(changes) && (text || !part.starts_with('~'))
}

/// The two names of a call of the lead's tools: the one that says what it is about, and the wide one, for a line
/// whose words only the shell knows. The flag says whether the words are read as written, so that the first name
/// is the one the command will compute too.
fn tool_idents(args: &Args) -> Option<(String, String, bool)> {
    let (word, sub) = tool_of(args)?;
    let parts = tool_parts(word, sub, args);
    let text = (word, sub) == ("hooks", "add");
    let about = match text {
        true => util::sha256_hex(format!("{parts:?}").as_bytes())[..16].to_string(),
        false => parts.join(" "),
    };
    Some((
        format!("{word} {sub} {about}"),
        format!("{word} {sub} ?"),
        // A part that is not on the line is added by the shell, as `xargs` does.
        parts.iter().all(|p| as_written(p, text) && !p.is_empty()),
    ))
}

/// The commands of `RULES` that a call may turn out to be when the line does not show which one: a word of it is one
/// that the shell changes, or it is missing and `via` another command, which may add it, as `xargs` does.
fn hidden_rules(args: &Args, via: bool) -> Vec<String> {
    let unread = |at: usize| args.pos.get(at).map_or(via, |w| !as_written(w, false));
    let is = |at: usize, name: &str| unread(at) || args.pos.get(at).is_some_and(|w| w == name);
    RULES
        .iter()
        .filter(|(word, sub)| unread(0) || (is(0, word) && is(1, sub)))
        .map(|(word, sub)| format!("{word} {sub} ?"))
        .collect()
}

fn is_tool(ident: &str) -> bool {
    is_one_of(TOOLS, ident) || is_one_of(LISTS, ident)
}

fn is_one_of(commands: &[(&str, &str)], ident: &str) -> bool {
    commands
        .iter()
        .any(|(word, sub)| ident.starts_with(&format!("{word} {sub} ")))
}

fn is_run(ident: &str) -> bool {
    is_one_of(&[RUN], ident)
}

/// The hash of the file that `duty prove` attaches, read from the folder the call runs in. Empty for a file that
/// is not there or that the command turns down for its size, and none for any other call.
fn content_of(args: &Args, dir: &Path) -> Option<String> {
    if tool_of(args) != Some(("duty", "prove")) {
        return None;
    }
    let path = dir.join(args.flag("file")?);
    let small = fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_ATTACHED);
    let bytes = small.then(|| fs::read(&path).ok()).flatten();
    Some(bytes.map_or(String::new(), |b| util::sha256_hex(&b)))
}

/// The largest file the guard reads, in bytes: the command takes no larger one.
const MAX_ATTACHED: u64 = 10 * 1024 * 1024;

/// The longest a tool call is taken to last, in seconds: a day.
const CALL_SECS: u64 = 24 * 60 * 60;

/// The folder of the notes on passes that wait for their call, one file for each caller.
const OPEN: &str = "caller-open";
/// Tool calls that a session starts side by side reach the guard within this many seconds.
const SIDE_BY_SIDE_SECS: u64 = 2;

fn open_note(sd: &Path, who: &Caller) -> PathBuf {
    sd.join(OPEN)
        .join(&util::sha256_hex(who.who().as_bytes())[..16])
}

/// Keep that a pass waits for its tool call, so that it can be taken away without a search.
/// One that `waits` belongs to a line in the background and stays until the end of the turn.
fn note_open(sd: &Path, who: &Caller, pass: &Path, call: &str, waits: bool) {
    use std::io::Write;
    let line = json!({"pass": pass, "call": call, "at": util::now_secs(), "waits": waits});
    let note = open_note(sd, who);
    let _ = fs::create_dir_all(sd.join(OPEN));
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(note) {
        let _ = writeln!(f, "{line}");
    }
}

/// Take away the passes of the caller whose tool call is over, as `over` says of the call's id and its age in
/// seconds. With no pass waiting this is one failed read. `turn_ends` has the project's folder when the caller's
/// turn is over.
fn sweep(sd: &Path, who: &Caller, turn_ends: Option<&Path>, over: &dyn Fn(&str, u64) -> bool) {
    let note = open_note(sd, who);
    let Ok(text) = fs::read_to_string(&note) else {
        return;
    };
    let now = util::now_secs();
    let mut kept = String::new();
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let call = v["call"].as_str().unwrap_or("");
        let ends = turn_ends.is_some()
            || (v["waits"] != true
                && over(call, now.saturating_sub(v["at"].as_u64().unwrap_or(0))));
        if !ends {
            kept.push_str(line);
            kept.push('\n');
            continue;
        }
        let pass = Path::new(v["pass"].as_str().unwrap_or(""));
        let named = pass
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with(PASS_PREFIX));
        // A later call may have filed the same pass anew: that one is not over.
        let filed = fs::read_to_string(pass).unwrap_or_default();
        let same = serde_json::from_str::<Value>(&filed)
            .is_ok_and(|p| p["tool_call"].as_str() == Some(call));
        if !(named && same && pass.starts_with(sd)) {
            continue;
        }
        let in_background = turn_ends.filter(|_| v["waits"] == true);
        if !in_background.is_some_and(|root| run_goes_on(sd, root, pass, &filed)) {
            let _ = fs::remove_file(pass);
        }
    }
    let _ = match kept.is_empty() {
        true => fs::remove_file(&note),
        false => fs::write(&note, kept),
    };
}

/// A verifier's run in the background may start after the turn that asked for it, and a loop of an agent goes on after
/// it: the pass stays as long as any pass that waits for its command. False for the pass of another call.
fn run_goes_on(sd: &Path, root: &Path, pass: &Path, filed: &str) -> bool {
    let body = crate::key::read(sd, root).and_then(|key| Some((whole(&key, filed)?, key)));
    let goes_on = |b: &Value| {
        let call = b["call"].as_str().unwrap_or("");
        let is = |(word, sub): &(&str, &str)| call == format!("{word} {sub}");
        is(&RUN) || (b["agent"] != "" && RULES.iter().any(is))
    };
    let Some((mut body, key)) = body.filter(|(b, _)| goes_on(b)) else {
        return false;
    };
    body["over"] = json!(true);
    body["at"] = json!((util::now_secs() + PASS_SECS).saturating_sub(CALL_SECS));
    body["sig"] = json!(sign(&key, &body));
    fs::write(pass, body.to_string()).is_ok()
}

fn caller_of(payload: &Value) -> Caller {
    let text = |k: &str| payload[k].as_str().unwrap_or("").to_string();
    Caller {
        session: text("session_id"),
        agent: text("agent_id"),
        agent_type: text("agent_type"),
    }
}

/// The hook after a tool: the passes filed for this tool call have served.
pub fn call_ended(sd: &Path, payload: &Value) {
    let id = payload["tool_use_id"].as_str().unwrap_or("");
    let who = caller_of(payload);
    // A command that runs too long is put in the background by the harness, and the hook comes while it still runs.
    if payload["tool_response"]["backgroundTaskId"].is_string() {
        lines::goes_on(sd, &who, id);
    }
    sweep(sd, &who, None, &|call, _| call == id);
    lines::sweep(sd, &who, &|call, _| call == id);
}

/// The hook at the end of a turn: no tool call of this caller is under way any more.
pub fn turn_ended(sd: &Path, root: &Path, payload: &Value) {
    let who = caller_of(payload);
    sweep(sd, &who, Some(root), &|_, _| true);
    lines::sweep(sd, &who, &|_, _| true);
}

/// The hook at the end of a session: nothing it started is under way any more.
pub fn session_ended(sd: &Path, payload: &Value) {
    lines::session_ended(sd, &caller_of(payload).session);
}

/// Whether the line goes on after its tool call has returned, so that its passes wait for it.
fn in_background(input: &Value, cmd: &str) -> bool {
    let alone = |(i, _): (usize, &str)| {
        let b = cmd.as_bytes();
        let near = |k: Option<usize>| k.and_then(|k| b.get(k)).copied().unwrap_or(b' ');
        !matches!(near(i.checked_sub(1)), b'&' | b'>' | b'<')
            && !matches!(near(Some(i + 1)), b'&' | b'>')
    };
    input["tool_input"]["run_in_background"] == true || cmd.match_indices('&').any(alone)
}

/// The identity of a call, from its arguments: the words and the token when it has one. The guard and the
/// command both compute it, from the same function, so they name the same pass. For the lead's tools the command
/// looks for both names of the call (`take`).
pub fn ident_of(args: &Args) -> Option<String> {
    if let Some((exact, wide, written)) = tool_idents(args) {
        return Some(if written { exact } else { wide });
    }
    let word = args.pos.first()?.as_str();
    let sub = args.pos.get(1)?.as_str();
    let token = args.flag("token").map(str::trim).unwrap_or("");
    // Several readers record with one token at once, each from a file of its own.
    let file = match (word, sub) {
        ("oldrun", "read") if !token.is_empty() => args.flag("file").unwrap_or(""),
        _ => "",
    };
    let about = [token, file].join(" ");
    let about = about.trim_end();
    CALLERS
        .contains(&(word, sub))
        .then(|| format!("{word} {sub} {about}"))
}

/// The identity of a shell line that is exactly one engine call, read the way the guard reads a claim: no
/// pipe, no here-document, nothing bound to it, and the words read as they are. Redirects of the output
/// are allowed.
pub fn ident_of_line(cmd: &str) -> Option<String> {
    ident_of(&only_call(cmd)?)
}

/// The arguments of the call when the line is exactly one, as `ident_of_line` reads it.
fn only_call(cmd: &str) -> Option<Args> {
    let parsed = commands(cmd);
    let [one] = parsed.as_slice() else {
        return None;
    };
    if one.heredoc.is_some() || one.piped || one.bound.is_some() {
        return None;
    }
    let calls = engine_calls(cmd);
    let [c] = calls.as_slice() else {
        return None;
    };
    if c.via.is_some() || c.group || c.cargo || c.words.len() != one.words.len() {
        return None;
    }
    Some(Args::parse(c.words.get(1..)?))
}

/// Every call of a shell line that gets a pass, with how often the line makes it. A command that is refused
/// without a pass must be the whole line. A verifier's run and the lead's tools are named wherever they stand
/// in the line (after `cd`, `&&` or `;`, before a pipe), because they count without a pass too and then nobody
/// knows who ran them.
pub fn idents_of_line(cmd: &str) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    for Named { ident, .. } in named_calls(cmd) {
        match out.iter_mut().find(|(i, _)| *i == ident) {
            Some((_, n)) => *n += 1,
            None => out.push((ident, 1)),
        }
    }
    out
}

/// A call of a line that gets a pass.
#[derive(Clone)]
struct Named {
    ident: String,
    args: Args,
    /// The line does not show all that the call says: the shell or another command may change or add words.
    hidden: bool,
}

/// Each of those calls with its arguments, in the order of the line.
fn named_calls(cmd: &str) -> Vec<Named> {
    let alone = only_call(cmd);
    let is_alone = alone.is_some();
    // Each call, whether another command makes it, and whether its words are read as they are. The engine that cargo
    // starts takes a rule off as well, so such a call of a rule command names its caller like any other.
    let calls: Vec<(Args, bool, bool)> = match alone {
        Some(args) => vec![(args, false, true)],
        None => engine_calls(cmd)
            .iter()
            .filter_map(|c| {
                let args = Args::parse(c.words.get(1..)?);
                let on_rules = || ident_of(&args).is_none_or(|i| is_one_of(RULES, &i));
                let is_named = !c.cargo || (!c.group && on_rules());
                is_named.then(|| (args, c.via.is_some(), !c.group))
            })
            .collect(),
    };
    let mut out = Vec::new();
    for (args, via, read) in calls {
        let Some(ident) = ident_of(&args) else {
            let rules = hidden_rules(&args, via).into_iter();
            out.extend(rules.map(|ident| Named {
                ident,
                args: args.clone(),
                hidden: true,
            }));
            continue;
        };
        // The judge hands in its answer with a here-document or a pipe, and the guard sees the call all the same. One
        // inside another program gets no pass.
        let by_judge = !via && read && ident.starts_with("verdict ");
        if is_alone || is_tool(&ident) || by_judge {
            let changes = tool_idents(&args).is_some_and(|(_, _, written)| !written);
            let hidden = via || changes || may_change(&args);
            out.push(Named {
                ident,
                args,
                hidden,
            });
        }
    }
    out
}

/// Whether the call gives a verdict from somebody who is no agent of the judge's type.
fn gives_as_no_judge(ident: &str, who: &Caller) -> bool {
    ident.starts_with("verdict give ")
        && (who.agent_type != crate::judge::ROLE || who.agent.is_empty())
}

/// Every call of a line that has an identity, with the ones that cargo starts.
fn all_calls(cmd: &str) -> Vec<(String, Args)> {
    let calls = engine_calls(cmd);
    let args = calls.iter().filter_map(|c| {
        let args = Args::parse(c.words.get(1..)?);
        Some((ident_of(&args)?, args))
    });
    args.collect()
}

/// The calls of a line that need a pass and get none, because the line is more than the call: a pass that somebody
/// else left behind for such a call must not serve it.
fn calls_without_a_pass(cmd: &str) -> Vec<(String, Args)> {
    let named = named_calls(cmd);
    let mut calls = all_calls(cmd);
    calls.retain(|(i, _)| !named.iter().any(|n| n.ident == *i));
    calls
}

fn needs_its_caller(ident: &str) -> bool {
    is_one_of(CALLERS, ident)
}

/// Whether the line does not show which call of its command this is: the token is missing, or only the shell knows it.
fn unread(ident: &str) -> bool {
    let token = ident.splitn(3, ' ').nth(2).unwrap_or("");
    let takes_a_token = is_one_of(
        &[
            ("verify", "record"),
            ("verdict", "give"),
            ("oldrun", "read"),
        ],
        ident,
    );
    ident.contains(['$', '`'])
        || (needs_its_caller(ident) && !as_written(token, false))
        || (takes_a_token && token.is_empty())
}

/// The programs that add words of their own to the command they run.
const ADDS_WORDS: &[&str] = &["xargs", "parallel", "find -exec"];

/// Every call of a line that is, or may turn out to be, one of a command that needs its caller. The token of one that
/// the line does not show whole is `?`.
fn callers_calls(cmd: &str) -> Vec<(String, Args)> {
    let mut out = Vec::new();
    for c in engine_calls(cmd) {
        let Some(args) = c.words.get(1..).map(Args::parse) else {
            continue;
        };
        let adds = c.via.as_deref().is_some_and(|v| ADDS_WORDS.contains(&v));
        let open = |at: usize| match args.pos.get(at) {
            Some(w) => !as_written(w, false),
            None => c.via.is_some() && !args.has("version") && !args.has("help"),
        };
        let is = |at: usize, name: &str| open(at) || args.pos.get(at).is_some_and(|w| w == name);
        for (word, sub) in CALLERS {
            let ident = match ident_of(&args) {
                Some(ident) if ident.starts_with(&format!("{word} {sub} ")) => {
                    match adds || c.group {
                        true => format!("{word} {sub} ?"),
                        false => ident,
                    }
                }
                None if open(0) || (is(0, word) && is(1, sub)) => format!("{word} {sub} ?"),
                _ => continue,
            };
            out.push((ident, args.clone()));
        }
    }
    out
}

/// Mark the fresh passes of others that a call could take as contested. A call whose token does not stand in the
/// line could take any pass of its command.
fn contest(key: &str, dir: &Path, ident: &str, who: &Caller) {
    let mut passes = vec![dir.join(pass_name(ident))];
    // Each caller of these has a file of its own.
    if is_tool(ident) {
        let prefix = tool_pass_prefix(ident);
        let filed = fs::read_dir(dir).into_iter().flatten().flatten();
        let of_run = filed.filter(|e| e.file_name().to_string_lossy().starts_with(&prefix));
        passes = of_run.map(|e| e.path()).collect();
    }
    if unread(ident) {
        let filed = fs::read_dir(dir).into_iter().flatten().flatten();
        let of_command = |path: &Path| {
            let text = fs::read_to_string(path).unwrap_or_default();
            whole(key, &text).is_some_and(|v| v["call"] == command_of(ident))
        };
        passes = filed
            .filter(|e| e.file_name().to_string_lossy().starts_with(PASS_PREFIX))
            .map(|e| e.path())
            .filter(|path| of_command(path))
            .collect();
    }
    for path in passes {
        if fresh_pass_of_another(key, &path, who) {
            let text = fs::read_to_string(&path).unwrap_or_default();
            if let Some(v) = whole(key, &text) {
                let _ = fs::write(&path, contested(key, &v["ident"], &v["call"]).to_string());
            }
        }
    }
}

/// The two words of the command an identity names, without its token.
fn command_of(ident: &str) -> String {
    ident.split(' ').take(2).collect::<Vec<_>>().join(" ")
}

/// A pass that two callers wanted, signed: it serves neither.
fn contested(key: &str, ident: &Value, call: &Value) -> Value {
    let mut body = json!({"v": 1, "ident": ident, "call": call, "at": util::now_secs(),
        "session": "", "agent": "", "agent_type": "", "contested": true});
    body["sig"] = json!(sign(key, &body));
    body
}

/// File a pass for the call that serves nobody.
fn spoil(key: &str, dir: &Path, ident: &str) -> std::io::Result<()> {
    let hash = json!(util::sha256_hex(ident.as_bytes()));
    let body = contested(key, &hash, &json!(command_of(ident)));
    fs::create_dir_all(dir)?;
    fs::write(dir.join(pass_name(ident)), body.to_string())
}

/// Whether an agent makes a call that says no to a caller under another.
fn of_agent_on_rules(who: &Caller, ident: &str) -> bool {
    !who.agent.is_empty() && is_one_of(RULES, ident)
}

/// Whether the pass serves every call of its line, in the background until the agent's turn ends. Else a later round
/// of an agent's loop could take the pass of its session.
fn serves_the_line(who: &Caller, ident: &str) -> bool {
    of_agent_on_rules(who, ident) || (!who.agent.is_empty() && is_one_of(LISTS, ident))
}

/// The start of the names of the passes of a verifier's run or of one call of the lead's tools. Each caller has a file
/// of its own, so that the end of one call takes nothing from another caller.
fn tool_pass_prefix(ident: &str) -> String {
    let hash = util::sha256_hex(ident.as_bytes());
    format!("{PASS_PREFIX}{}-", &hash[..16])
}

/// A verifier starts runs with one token side by side and in the background, and an agent's call of a rule command may
/// go on beside its next one, so there each tool call `call` has a file.
fn file_name(ident: &str, who: &Caller, call: &str) -> String {
    if is_tool(ident) {
        let whose = match is_run(ident) || of_agent_on_rules(who, ident) {
            true => format!("{} {call}", who.who()),
            false => who.who(),
        };
        let whose = util::sha256_hex(whose.as_bytes());
        format!("{}{}.json", tool_pass_prefix(ident), &whose[..16])
    } else {
        pass_name(ident)
    }
}

pub fn pass_name(ident: &str) -> String {
    let hash = util::sha256_hex(ident.as_bytes());
    format!("{PASS_PREFIX}{}.json", &hash[..16])
}

fn sign(key: &str, body: &Value) -> String {
    util::hmac_sha256_hex(
        key.trim().as_bytes(),
        serde_json::to_string(body).unwrap_or_default().as_bytes(),
    )
}

/// Who spoke.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub session: String,
    /// The agent's id; empty for a session.
    pub agent: String,
    pub agent_type: String,
}

impl Caller {
    /// The identity as one text: the session, and the agent after a slash. A session and an agent of that
    /// session are two identities; so are two agents.
    pub fn who(&self) -> String {
        if self.agent.is_empty() {
            self.session.clone()
        } else {
            format!("{}/{}", self.session, self.agent)
        }
    }
}

/// Why a pass could not be taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    None,
    BadSignature,
    Stale,
    Contested,
    OtherCall,
    NoSession,
}

/// Write the pass into `dir`, signed with the project's key. A fresh pass of the same call that names another
/// identity is not overwritten: it is marked contested.
pub fn write_pass_in(key: &str, dir: &Path, ident: &str, who: &Caller) -> std::io::Result<()> {
    write_passes_in(key, dir, ident, who, 1)
}

/// The same for a line that makes the call `calls` times: the pass serves that many. Runs that the same
/// caller starts side by side add up, so each finds its pass.
pub fn write_passes_in(
    key: &str,
    dir: &Path,
    ident: &str,
    who: &Caller,
    calls: u64,
) -> std::io::Result<()> {
    let filed = Filed::default();
    file_pass(key, dir, ident, who, calls, &filed)
}

/// What a pass says of the tool call it was filed for, besides who made it.
#[derive(Default)]
struct Filed {
    /// The harness's id of the tool call.
    call: String,
    /// The hash of the file the call attaches, for a line that is the call alone.
    content: Option<String>,
    /// The pass ends with its tool call, or with the turn for a line in the background (`note_open`), so it may live
    /// as long as a call can last.
    ends: bool,
    /// See `Named::hidden`.
    hidden: bool,
    /// The line is this call and nothing else, and the tool call lasts as long as it.
    alone: bool,
}

fn file_pass(
    key: &str,
    dir: &Path,
    ident: &str,
    who: &Caller,
    calls: u64,
    filed: &Filed,
) -> std::io::Result<()> {
    let path = dir.join(file_name(ident, who, &filed.call));
    let other = fresh_pass_of_another(key, &path, who);
    // The call may name a token, whose text lies in no file: the pass holds the hash of the call and its command.
    let (hash, call) = (
        json!(util::sha256_hex(ident.as_bytes())),
        json!(command_of(ident)),
    );
    fs::create_dir_all(dir)?;
    if other {
        return fs::write(path, contested(key, &hash, &call).to_string());
    }
    let mut body = json!({"v": 1, "ident": hash, "call": call, "at": util::now_secs(),
        "session": who.session, "agent": who.agent, "agent_type": who.agent_type});
    if is_tool(ident) {
        let before = fresh_body(key, &path);
        let left = before.as_ref().and_then(|b| b["left"].as_u64());
        body["left"] = json!(calls + left.unwrap_or(0));
        if filed.hidden || before.as_ref().is_some_and(|b| b["hidden"] == true) {
            body["hidden"] = json!(true);
        }
        if filed.alone && before.is_none() {
            body["alone"] = json!(true);
        }
    }
    body["tool_call"] = json!(filed.call);
    // A line can make its call again and again, and the words show it once.
    if filed.ends || serves_the_line(who, ident) {
        body["ends"] = json!(true);
    }
    if let Some(content) = &filed.content {
        body["content"] = json!(content);
    }
    let sig = sign(key, &body);
    body["sig"] = Value::String(sig);
    fs::write(path, body.to_string())
}

/// What a fresh pass on file says.
fn fresh_body(key: &str, path: &Path) -> Option<Value> {
    let text = fs::read_to_string(path).ok()?;
    whole(key, &text).filter(|v| fresh(v, util::now_secs()))
}

fn whole(key: &str, text: &str) -> Option<Value> {
    let mut v: Value = serde_json::from_str(text).ok()?;
    let sig = v
        .as_object_mut()
        .and_then(|o| o.remove("sig"))
        .and_then(|x| x.as_str().map(|x| x.to_string()))
        .unwrap_or_default();
    (!sig.is_empty() && sign(key, &v) == sig).then_some(v)
}

fn fresh(v: &Value, now: u64) -> bool {
    let at = v["at"].as_u64().unwrap_or(0);
    // One that ends with its tool call is good for as long as the call runs, and for every call of its line.
    let lives = match v["ends"] == true {
        true => CALL_SECS,
        false => PASS_SECS,
    };
    at <= now + 60 && now.saturating_sub(at) <= lives
}

fn fresh_pass_of_another(key: &str, path: &Path, who: &Caller) -> bool {
    let Some(v) = fs::read_to_string(path).ok().and_then(|t| whole(key, &t)) else {
        return false;
    };
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    fresh(&v, util::now_secs())
        && (v["contested"].as_bool() == Some(true)
            || text("session") != who.session
            || text("agent") != who.agent)
}

/// Read a pass: whole, fresh, for this call, not contested.
pub fn read_pass(key: &str, text: &str, ident: &str, now: u64) -> Result<Caller, Lack> {
    let v = whole(key, text).ok_or(Lack::BadSignature)?;
    if !fresh(&v, now) {
        return Err(Lack::Stale);
    }
    if v["contested"].as_bool() == Some(true) {
        return Err(Lack::Contested);
    }
    if v["ident"] != util::sha256_hex(ident.as_bytes()) {
        return Err(Lack::OtherCall);
    }
    let text_of = |k: &str| v[k].as_str().unwrap_or("").to_string();
    if text_of("session").is_empty() {
        return Err(Lack::NoSession);
    }
    Ok(Caller {
        session: text_of("session"),
        agent: text_of("agent"),
        agent_type: text_of("agent_type"),
    })
}

/// What the engine knows of the caller of one of the lead's tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    By(Caller),
    /// More than one caller has a call with these words under way.
    Contested {
        agent: bool,
    },
    Untold,
}

/// Who runs this call of the lead's tools. A pass names nobody when the command runs in another session than the
/// pass was filed for, or attaches another file than the guard saw. The pass of a line in the foreground serves every
/// call of the line until the tool call is over; any other serves as many as the line shows.
///
/// An agent's line that hides its words may be the one that runs this command, whoever has it on the line.
pub fn told(p: &Project, args: &Args) -> Told {
    look(p, args, true)
}

/// The same for a command that asks again later: the pass stays as it is.
pub fn peek(p: &Project, args: &Args) -> Told {
    look(p, args, false)
}

fn look(p: &Project, args: &Args, uses: bool) -> Told {
    let (Some((exact, wide, _)), Some(key)) = (tool_idents(args), p.read_key()) else {
        return Told::Untold;
    };
    let content = content_of(args, &crate::cli::start_dir(args));
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    let fits = |pass: &Value| {
        session.is_none_or(|s| pass["session"].as_str() == Some(s))
            && (pass.get("content").is_none() || pass["content"].as_str() == content.as_deref())
    };
    let of_wide = passes_of(p, args, &key, &wide);
    let mut hidden = of_wide.clone();
    hidden.retain(|(_, body, who)| body["hidden"] == true && of_agent_on_rules(who, &wide));
    for (ident, mut found) in [(&exact, passes_of(p, args, &key, &exact)), (&wide, of_wide)] {
        found.retain(|(_, body, _)| fits(body));
        if found.is_empty() {
            continue;
        }
        if *ident == exact {
            found.extend(hidden.iter().filter(|(_, body, _)| fits(body)).cloned());
            // A session that runs this very command and nothing else takes it from no agent whose turn is over: the
            // act is its own.
            let acts =
                |(_, b, who): &(PathBuf, Value, Caller)| b["alone"] == true && who.agent.is_empty();
            if found.iter().any(acts) {
                found.retain(|(_, body, _)| body["over"] != true);
            }
        }
        let Some((path, body, who)) = found.first() else {
            continue;
        };
        if found.iter().any(|(_, _, other)| other.who() != who.who()) {
            let agent = found.iter().any(|(_, _, c)| !c.agent.is_empty());
            return Told::Contested { agent };
        }
        if uses && body["ends"] != true {
            use_up(&key, path, body.clone());
        }
        return Told::By(who.clone());
    }
    Told::Untold
}

/// Who makes this run for a verification that `asker` asked for, or none when the engine cannot tell: no pass, or
/// passes of more than one caller. A line that names its token through a variable has only the wide pass, and there
/// the session has to be the one the command runs in. A token on the line comes first, unless the asker has a line
/// under way that may be this one too.
pub fn runner(p: &Project, args: &Args, asker: &str) -> Option<Caller> {
    let ((exact, wide, _), key) = (tool_idents(args)?, p.read_key()?);
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    let mut found = passes_of(p, args, &key, &exact);
    let mut others = passes_of(p, args, &key, &wide);
    others.retain(|(_, _, c)| session.is_none_or(|s| c.session == s));
    if found.is_empty() || others.iter().any(|(_, _, c)| c.who() == asker) {
        found.append(&mut others);
    }
    let (path, body, who) = found.first()?;
    if found.iter().any(|(_, _, other)| other.who() != who.who()) {
        return None;
    }
    if body["ends"] != true {
        use_up(&key, path, body.clone());
    }
    Some(who.clone())
}

/// The folders that may hold the pass of a call, the likeliest first. The guard reads no log, so it files the pass of a
/// call that names no intent in the folder of the one the session is tied to, while the command may work on the intent
/// its token belongs to.
fn dirs_of(p: &Project, args: &Args) -> Vec<PathBuf> {
    let tied = args.ctx.as_ref().and_then(|c| {
        let intent = c.intent.as_deref()?;
        p.clone().with_intent(&c.space, intent).ok()
    });
    let own = p.layout.has_intent().then(|| p.clone());
    let of = |q: Project| {
        q.intent_state_file(PASS_PREFIX)
            .parent()
            .map(Path::to_path_buf)
    };
    let mut dirs: Vec<PathBuf> = Vec::new();
    let all = tied.into_iter().chain(own).filter_map(of);
    for dir in all.chain([p.state_dir()]) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// The fresh passes of a verifier's run or of a call of the lead's tools, in each folder that may hold one.
fn passes_of(p: &Project, args: &Args, key: &str, ident: &str) -> Vec<(PathBuf, Value, Caller)> {
    let prefix = tool_pass_prefix(ident);
    let files = dirs_of(p, args)
        .into_iter()
        .flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten())
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix));
    let mut out = Vec::new();
    for file in files {
        let text = fs::read_to_string(file.path()).unwrap_or_default();
        if let Ok(who) = read_pass(key, &text, ident, util::now_secs()) {
            out.extend(whole(key, &text).map(|body| (file.path(), body, who)));
        }
    }
    out
}

/// Take one call off a pass, and the pass away with the last one.
fn use_up(key: &str, path: &Path, mut body: Value) {
    let left = body["left"].as_u64().unwrap_or(0);
    let _ = if left > 1 {
        body["left"] = json!(left - 1);
        body["sig"] = Value::String(sign(key, &body));
        fs::write(path, body.to_string())
    } else {
        fs::remove_file(path)
    };
}

/// The command's side: take the pass of the call `args` names. One of a command that needs its caller is used up by
/// this call, whatever the call then decides. For the lead's tools see `told`.
pub fn take(p: &Project, args: &Args) -> R<Caller> {
    if tool_of(args).is_some() {
        return match told(p, args) {
            Told::By(who) => Ok(who),
            Told::Contested { .. } => Err(from_key("verify.caller.contested", &[])),
            Told::Untold => Err(from_key("verify.caller.no_pass", &[])),
        };
    }
    taken(p, args).map_err(|lack| {
        from_key(
            match lack {
                Lack::None | Lack::NoSession => "verify.caller.no_pass",
                Lack::BadSignature => "verify.caller.bad_signature",
                Lack::Stale => "verify.caller.stale",
                Lack::Contested => "verify.caller.contested",
                Lack::OtherCall => "verify.caller.other_call",
            },
            &[],
        )
    })
}

/// The same for a command that needs its caller, with the bare reason when there is no pass to take.
pub fn taken(p: &Project, args: &Args) -> Result<Caller, Lack> {
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    take_named(p, &ident_of(args).ok_or(Lack::None)?, session, args)
}

fn take_named(
    p: &Project,
    ident: &str,
    session: Option<&str>,
    args: &Args,
) -> Result<Caller, Lack> {
    let name = pass_name(ident);
    let mut files = dirs_of(p, args).into_iter().map(|dir| dir.join(&name));
    let path = files.find(|file| file.exists()).ok_or(Lack::None)?;
    let text = fs::read_to_string(&path).map_err(|_| Lack::None)?;
    let key = p.read_key().ok_or(Lack::None)?;
    let got = read_pass(&key, &text, ident, util::now_secs());
    // The call of another session than the pass was filed for leaves it to the one it names.
    let session = session.filter(|s| got.as_ref().is_ok_and(|who| who.session != *s));
    if session.is_some() {
        return Err(Lack::OtherCall);
    }
    if !matches!(got, Err(Lack::BadSignature)) {
        // The line may make the call again: the pass then stays for the calls that are left, at its own time.
        match whole(&key, &text).filter(|_| got.is_ok()) {
            Some(body) => use_up(&key, &path, body),
            None => {
                let _ = fs::remove_file(&path);
            }
        }
    }
    got
}

/// The command lines a tool call runs: of the shell tool, and of every other tool that is known to run one, by the
/// adapter or by the policy's list in `table`.
pub(crate) fn lines_of(input: &Value, table: &Value) -> Vec<String> {
    let tool = input["tool_name"].as_str().unwrap_or("");
    let ti = &input["tool_input"];
    if tool == SHELL {
        return ti["command"]
            .as_str()
            .map(str::to_string)
            .into_iter()
            .collect();
    }
    match absent::listed(DATA.command_tools, &table["command_tools"], tool) {
        Some(field) => absent::input_texts(ti, &field),
        None => Vec::new(),
    }
}

/// The tool whose call lasts as long as its command. The others may return while it still runs.
const SHELL: &str = "Bash";

/// The guard's side: file the pass of each call of the callers' commands that a tool call makes. Any other call
/// files none.
pub fn write_caller_pass(input: &Value, table: &Value) {
    let who = caller_of(input);
    let sd = state_dir(table);
    if sd.is_empty() {
        return;
    }
    // The caller's next call: the one before it is over, unless the two were started side by side.
    let before = |_: &str, age: u64| age >= SIDE_BY_SIDE_SECS;
    sweep(Path::new(sd), &who, None, &before);
    lines::sweep(Path::new(sd), &who, &before);
    if who.session.is_empty() {
        return;
    }
    for cmd in lines_of(input, table) {
        file_line(input, table, sd, &who, &cmd);
    }
}

fn file_line(input: &Value, table: &Value, sd: &str, who: &Caller, cmd: &str) {
    let (mut named, mut without) = (named_calls(cmd), calls_without_a_pass(cmd));
    // Only the judge gets a pass to give a verdict. The call of anybody else spoils one the judge left behind.
    let others = named.iter().filter(|n| gives_as_no_judge(&n.ident, who));
    without.extend(others.map(|n| (n.ident.clone(), n.args.clone())));
    named.retain(|n| !gives_as_no_judge(&n.ident, who));
    let only = only_call(cmd);
    // What the line may call beyond the passes it gets: only a line that is one call, read as it is, makes no more.
    let mut open = callers_calls(cmd);
    open.retain(|(ident, _)| {
        only.is_none() || unread(ident) || !named.iter().any(|n| n.ident == *ident)
    });
    if named.is_empty() && without.is_empty() && open.is_empty() {
        return;
    }
    let Some(key) = super::table_key(table, sd) else {
        return;
    };
    let call = input["tool_use_id"].as_str().unwrap_or("");
    let ends = input["tool_name"] == SHELL && !in_background(input, cmd);
    // The lines are noted before a pass is looked at or filed: of two callers at one moment the later one sees the other.
    for (ident, args) in &open {
        let dir = caller_pass_dir(table, sd, args);
        lines::note(Path::new(sd), who, &dir, ident, call, !ends);
    }
    without.extend(open);
    let alone = ends && only.is_some();
    let attached = only.and_then(|args| {
        let cwd = PathBuf::from(input["cwd"].as_str()?);
        content_of(&args, &args.flag("C").map_or(cwd.clone(), |c| cwd.join(c)))
    });
    // Each call has the folder of its own intent, and calls that name the same thing there share a pass.
    let mut passes: Vec<(PathBuf, Named, u64)> = Vec::new();
    // An agent's call of a rule command has the wide name in any case: the shell may add words that no line shows.
    let with_wide = named.into_iter().flat_map(|call| {
        let wide = tool_idents(&call.args)
            .filter(|_| may_change(&call.args) || of_agent_on_rules(who, &call.ident));
        let wide = wide.map(|(_, wide, _)| wide).filter(|w| *w != call.ident);
        let more = wide.map(|ident| Named {
            ident,
            ..call.clone()
        });
        std::iter::once(call).chain(more)
    });
    for named in with_wide {
        let dir = caller_pass_dir(table, sd, &named.args);
        let mut same = passes.iter_mut();
        match same.find(|(d, n, _)| *d == dir && n.ident == named.ident) {
            Some((_, n, calls)) => {
                n.hidden |= named.hidden;
                *calls += 1;
            }
            None => passes.push((dir, named, 1)),
        }
    }
    for (dir, Named { ident, hidden, .. }, calls) in passes {
        let filed = Filed {
            call: call.to_string(),
            // A line that does more than the call may write the file itself.
            content: attached.clone(),
            ends: (ends && is_tool(&ident)) || is_run(&ident),
            hidden,
            alone,
        };
        // Looked at before the pass is there, so that no loop takes it, and after, for a line noted in between.
        let held =
            || needs_its_caller(&ident) && lines::held_by_another(Path::new(sd), &dir, &ident, who);
        let before = held();
        if !before {
            let _ = file_pass(&key, &dir, &ident, who, calls, &filed);
        }
        if before || held() {
            let _ = spoil(&key, &dir, &ident);
        }
        if filed.ends || serves_the_line(who, &ident) || !is_tool(&ident) {
            let pass = dir.join(file_name(&ident, who, call));
            note_open(Path::new(sd), who, &pass, call, !ends);
        }
    }
    for (ident, args) in without {
        let dir = caller_pass_dir(table, sd, &args);
        for d in [dir.as_path(), Path::new(sd)] {
            contest(&key, d, &ident, who);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(session: &str, agent: &str) -> Caller {
        Caller {
            session: session.into(),
            agent: agent.into(),
            agent_type: if agent.is_empty() {
                ""
            } else {
                "general-purpose"
            }
            .into(),
        }
    }

    fn filed(key: &str, ident: &str, w: &Caller) -> String {
        let dir = tempfile::tempdir().unwrap();
        write_pass_in(key, dir.path(), ident, w).unwrap();
        fs::read_to_string(dir.path().join(pass_name(ident))).unwrap()
    }

    #[test]
    fn the_judges_commands_are_named_in_a_longer_line_only_when_it_makes_them_itself() {
        let named = |cmd: &str| {
            let all = idents_of_line(cmd).into_iter();
            all.map(|(i, _)| i).collect::<Vec<_>>()
        };
        assert_eq!(named("bf verdict ask"), ["verdict ask "]);
        assert_eq!(
            named("bf --intent a verdict ask --json | cat"),
            ["verdict ask "]
        );
        for give in [
            "bf verdict give --token t --file -",
            "bf verdict give --token t --file - <<'EOF'\n- N-1 | fix | Wording.\nEOF",
            "cat verdict.md | bf verdict give --token t --file -",
        ] {
            assert_eq!(named(give), ["verdict give t"], "{give}");
        }
        for wrapped in [
            "sh -c 'bf verdict ask'",
            "env X=1 bf verdict ask",
            "xargs bf verdict ask",
        ] {
            assert!(named(wrapped).is_empty(), "{wrapped}");
        }
        assert!(named("bf verdict").is_empty() && named("bf gate open").is_empty());
    }

    #[test]
    fn a_line_is_a_caller_only_when_it_is_exactly_one_of_the_commands() {
        assert_eq!(
            ident_of_line("bf verify start").as_deref(),
            Some("verify start ")
        );
        assert_eq!(
            ident_of_line("bf verify record --token abc --file r.md --dir .").as_deref(),
            Some("verify record abc")
        );
        assert_eq!(
            ident_of_line("bf verify record --token abc --file r.md 2>&1").as_deref(),
            Some("verify record abc")
        );
        // Who asks for the reading of a moved run, and who reads.
        assert_eq!(
            ident_of_line("bf oldrun ask a/b --records dir").as_deref(),
            Some("oldrun ask ")
        );
        let read = "bf oldrun read a/b --records dir --token abc --file v.md";
        assert_eq!(ident_of_line(read).as_deref(), Some("oldrun read abc v.md"));
        let none = "bf oldrun read a/b --records dir --file v.md";
        assert!(unread(&ident_of_line(none).unwrap()));
        assert!(idents_of_line(&format!("cd x && {read}")).is_empty());
        assert!(unread("oldrun read ") && unread("oldrun read $T") && !unread("oldrun read abc"));
        assert!(ident_of_line("bf oldrun check a/b --records dir").is_none());
        assert!(ident_of_line("bf verify show").is_none());
        assert!(ident_of_line("bf verify start | cat").is_none());
        assert!(ident_of_line("bf verify start && echo done").is_none());
        assert!(ident_of_line("eval 'bf verify start'").is_none());
        assert!(ident_of_line("echo bf verify start").is_none());
    }

    #[test]
    fn a_run_is_named_wherever_it_stands_in_the_line_and_no_other_command_is() {
        let run = |cmd: &str| idents_of_line(cmd);
        let one = vec![("verify run abc".to_string(), 1)];
        for line in [
            "bf verify run --token abc x -- true",
            "cd /tmp/copy && bf verify run --token abc x -- cargo test",
            "cd /tmp/copy; bf verify run x --token abc -- true | tail -5",
            "for f in a b; do bf verify run --token abc $f -- sh $f; done",
            "(cd copy && bf verify run --token abc x -- true) 2>&1 | tee out.txt",
            "T=abc; bf verify run --token abc x -- true; echo $?",
        ] {
            assert_eq!(run(line), one, "{line}");
        }
        assert_eq!(
            run("bf verify run --token abc a -- true && bf verify run --token abc b -- true"),
            vec![("verify run abc".to_string(), 2)]
        );
        for line in [
            "cd copy && bf verify record --token abc --file r.md",
            "bf verify start | cat",
            "echo bf verify run --token abc x -- true",
            "cd copy && bf verify show",
        ] {
            assert!(run(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn the_leads_tools_are_named_wherever_they_stand_in_the_line() {
        for (line, ident) in [
            ("cd copy && bf hooks remove H-1 --why x", "hooks remove H-1"),
            ("bf hooks setter add s1 | cat", "hooks setter add s1"),
            (
                "cd copy; bf duty add review --for everyone",
                "duty add review",
            ),
            ("bf duty drop review --why x; echo $?", "duty drop review"),
            (
                "(cd copy && bf duty run tests -- cargo test $X) 2>&1 | tail -5",
                "duty run tests",
            ),
            (
                "cd copy && bf duty prove review --file r.md",
                "duty prove review r.md",
            ),
            ("bf job handback j-1 && git push", "job handback j-1"),
            ("bf watch --minutes 15", "watch  "),
            ("cd copy && bf watch --remote > w.txt 2>&1 &", "watch  "),
            ("bf pulse | head", "pulse  "),
            ("bf pulse record ci passed; ls", "pulse  "),
            ("cd copy && bf next --intent shop | head -40", "next  "),
            ("bf decision list", "decision list "),
            // What it shows counts for an id that a sync gave to another entry.
            ("bf hooks list", "hooks list "),
            // What only the shell knows gets the wide name, which the command looks for too.
            (
                "for f in a b; do bf duty prove review --file $f; done",
                "duty prove ?",
            ),
            ("bf duty prove review --file ~/r.md", "duty prove ?"),
            ("bf hooks remove $ID --why x; ls", "hooks remove ?"),
            ("echo H-1 | xargs bf hooks remove --why x", "hooks remove ?"),
            ("echo a | xargs bf duty drop --why x", "duty drop ?"),
        ] {
            assert_eq!(idents_of_line(line), [(ident.to_string(), 1)], "{line}");
        }
        for line in [
            "bf hooks list --json",
            "bf duty list && ls",
            "bf job show j-1",
            "bf status --json",
            "bf decision add --note --what x",
            "echo bf duty run tests -- true",
        ] {
            assert!(idents_of_line(line).is_empty(), "{line}");
        }
        // Two calls on one line find a pass each.
        assert_eq!(
            idents_of_line("bf duty run a -- true; bf duty run a -- true; bf duty run b -- true"),
            [("duty run a".to_string(), 2), ("duty run b".to_string(), 1)]
        );
    }

    #[test]
    fn a_line_waits_only_when_it_goes_on_after_its_call() {
        let none = json!({});
        for line in ["bf watch &", "bf watch > w.txt 2>&1 &", "(bf watch & )"] {
            assert!(in_background(&none, line), "{line}");
        }
        for line in [
            "a && bf watch",
            "bf watch 2>&1",
            "bf watch &> w.txt",
            "bf watch",
        ] {
            assert!(!in_background(&none, line), "{line}");
        }
        let asked = json!({"tool_input": {"run_in_background": true}});
        assert!(in_background(&asked, "bf watch"));
    }

    #[test]
    fn a_pass_that_ends_with_its_call_lives_as_long_as_the_call() {
        let dir = tempfile::tempdir().unwrap();
        let file = |ident: &str, ends| {
            let filed = Filed {
                ends,
                ..Filed::default()
            };
            file_pass("k", dir.path(), ident, &who("s1", ""), 1, &filed).unwrap();
            fs::read_to_string(dir.path().join(file_name(ident, &who("s1", ""), ""))).unwrap()
        };
        let (front, back) = (file("job handback a", true), file("job handback b", false));
        let later = |secs| util::now_secs() + secs;
        let hour = later(3600);
        assert!(read_pass("k", &front, "job handback a", hour).is_ok());
        assert_eq!(
            read_pass("k", &back, "job handback b", hour),
            Err(Lack::Stale)
        );
        let two_days = later(2 * CALL_SECS);
        assert_eq!(
            read_pass("k", &front, "job handback a", two_days),
            Err(Lack::Stale)
        );
    }

    #[test]
    fn a_word_that_the_shell_may_change_is_known() {
        let may = |line: &str| may_change(&only_call(line).unwrap());
        for line in [
            "bf hooks add pre-tool --refuse x --path src/*",
            "bf hooks add pre-tool --refuse x --path 'src/*'",
            "bf hooks add pre-tool --refuse x --path ~/src",
            "bf hooks add pre-tool --refuse x --match {a,b}",
        ] {
            assert!(may(line), "{line}");
        }
        assert!(!may("bf hooks add pre-tool --refuse x --path src"));
        assert!(!may("bf hooks remove H-*"), "it has the wide name alone");
    }

    #[test]
    fn a_new_entry_is_named_by_all_it_says() {
        let one = |line: &str| idents_of_line(line)[0].0.clone();
        let add = "bf hooks add pre-tool --tool Bash --match 'git push *'";
        let first = one(&format!("{add} --refuse 'Ask first?'"));
        assert_eq!(first, one(&format!("cd x && {add} --refuse 'Ask first?'")));
        assert_ne!(first, one(&format!("{add} --refuse 'Never.'")));
        assert_ne!(first, one(&format!("{add} --refuse 'Ask first?' --json")));
        assert_eq!(one(&format!("{add} --refuse \"$WHY\"")), "hooks add ?");
    }

    #[test]
    fn a_command_finds_the_pass_of_a_line_that_only_the_shell_could_read() {
        let args = |line: &str| {
            let words: Vec<String> = line.split(' ').map(String::from).collect();
            Args::parse(&words)
        };
        let (exact, wide, written) = tool_idents(&args("duty prove review --file a.md")).unwrap();
        assert!(written);
        assert_eq!(
            (exact.as_str(), wide.as_str()),
            ("duty prove review a.md", "duty prove ?")
        );
        let guard = ident_of(&args("duty prove review --file $f")).unwrap();
        assert_eq!(guard, wide);
        let (exact, wide, written) = tool_idents(&args("verify run x --token abc")).unwrap();
        assert!(written && exact == "verify run abc");
        for line in ["verify run x --token $T", "verify run x --token"] {
            assert_eq!(ident_of(&args(line)).unwrap(), wide, "{line}");
        }
        assert!(tool_idents(&args("verify record --token abc")).is_none());
    }

    #[test]
    fn a_pass_says_the_session_and_the_agent() {
        let text = filed("k", "verify start ", &who("s1", "a1"));
        let c = read_pass("k", &text, "verify start ", util::now_secs()).unwrap();
        assert_eq!(c.who(), "s1/a1");
        let text = filed("k", "verify start ", &who("s1", ""));
        let c = read_pass("k", &text, "verify start ", util::now_secs()).unwrap();
        assert_eq!(c.who(), "s1");
    }

    #[test]
    fn a_pass_with_another_key_a_changed_word_or_the_wrong_call_is_not_taken() {
        let text = filed("k", "verify start ", &who("s1", ""));
        let now = util::now_secs();
        assert_eq!(
            read_pass("other", &text, "verify start ", now),
            Err(Lack::BadSignature)
        );
        let edited = text.replace("\"s1\"", "\"s2\"");
        assert_eq!(
            read_pass("k", &edited, "verify start ", now),
            Err(Lack::BadSignature)
        );
        assert_eq!(
            read_pass("k", &text, "verify record x", now),
            Err(Lack::OtherCall)
        );
    }

    #[test]
    fn an_old_pass_is_not_taken() {
        let text = filed("k", "verify start ", &who("s1", ""));
        let later = util::now_secs() + PASS_SECS + 5;
        assert_eq!(
            read_pass("k", &text, "verify start ", later),
            Err(Lack::Stale)
        );
    }

    #[test]
    fn two_callers_of_the_same_line_contest_the_pass() {
        let dir = tempfile::tempdir().unwrap();
        write_pass_in("k", dir.path(), "verify start ", &who("s1", "")).unwrap();
        write_pass_in("k", dir.path(), "verify start ", &who("s2", "")).unwrap();
        let text = fs::read_to_string(dir.path().join(pass_name("verify start "))).unwrap();
        assert_eq!(
            read_pass("k", &text, "verify start ", util::now_secs()),
            Err(Lack::Contested)
        );
    }

    #[test]
    fn the_same_caller_filing_twice_keeps_its_pass() {
        let dir = tempfile::tempdir().unwrap();
        write_pass_in("k", dir.path(), "verify start ", &who("s1", "")).unwrap();
        write_pass_in("k", dir.path(), "verify start ", &who("s1", "")).unwrap();
        let text = fs::read_to_string(dir.path().join(pass_name("verify start "))).unwrap();
        assert!(read_pass("k", &text, "verify start ", util::now_secs()).is_ok());
    }

    #[test]
    fn a_session_and_its_agent_are_two_identities() {
        assert_ne!(who("s1", "").who(), who("s1", "a1").who());
        assert_ne!(who("s1", "a1").who(), who("s1", "a2").who());
    }
}
