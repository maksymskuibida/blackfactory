//! Who is calling: the pass for the commands that need to know their caller.
//!
//! The engine process sees no session or agent id of its own; only the guard sees them, in the payload of the
//! hook. So the guard files a signed, one-use pass for a call of a command that must know who runs it (`CALLERS`),
//! and the command takes that pass. A verifier's run and the commands of the lead's tools (`TOOLS`) and those that
//! print a list for the human (`LISTS`) are filed the same way, but they count without a pass too. The pass says the
//! session and the agent, and nothing else: the command decides what the identity means.
//!
//! The sessions are trusted (P10), so the guard reads only a call that is written out on the line. One whose id or token
//! only the shell knows, or to which `xargs` adds words, gets no pass: a command of `CALLERS` is then refused, and any
//! other says that its caller is not known.
//!
//! Of a command of `SERVE_THEIR_LINE` whose id or token only the shell knows, the pass stands for any call of it.
//!
//! A pass is found by what the command is (its words and its token), and each tool call has files of its own. When two
//! callers have a pass for the same call at once, nobody can say which of them runs it, and both are refused.
//!
//! A command of `CALLERS` has to be the whole line, but for those of `IN_A_LINE`. A longer line that writes one out gets a mark instead of a pass: while
//! it is under way it could run the command on the pass of another caller, so that pass serves nobody.
//!
//! A pass of `SERVE_THEIR_LINE` serves every round of its line, so that a loop names its caller each time. Passes and marks end with
//! their tool call. For a line in the background see `sweep`.

use super::{absent, caller_pass_dir, state_dir_at_call};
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

/// The start of the name of a caller's pass.
pub const PASS_PREFIX: &str = "caller-pass-";
/// The start of the name of the mark of a longer line that holds a call of a command that needs its caller.
const MARK_PREFIX: &str = "caller-line-";

/// The commands that need to know their caller: the word and the sub-word.
const CALLERS: &[(&str, &str)] = &[
    ("verify", "start"),
    ("verify", "record"),
    ("verdict", "ask"),
    GIVE,
    ("oldrun", "ask"),
    ("oldrun", "read"),
    ("oldrun", "clear"),
    ("oldrun", "outside-ask"),
    SPACE_EDIT,
];

/// The judge's answer. Only the judge gets a pass for it.
const GIVE: (&str, &str) = ("verdict", "give");

/// The commands of `CALLERS` that get their pass in a longer line too: the judge hands in its answer with a
/// here-document, and an acceptance rests on the human's own words.
const IN_A_LINE: &[(&str, &str)] = &[("verdict", "ask"), GIVE, SPACE_EDIT];

/// Of `bf space edit` only `accept` needs its caller.
const SPACE_EDIT: (&str, &str) = ("space", "edit");

/// A verifier's run. The one who asked for the verification is refused.
const RUN: (&str, &str) = ("verify", "run");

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
    // Any session may propose a rule, and only a lead sets one for its intent with the same command.
    ("rule", "propose"),
];

/// The commands of `TOOLS` that say no to somebody or keep a proof. Their pass serves every round of its line, because a
/// caller that the engine loses sight of in a loop would count as its session. So does an agent's pass for a list. Any
/// other pass is used once.
const SERVE_THEIR_LINE: &[(&str, &str)] = &[
    RUN,
    ("hooks", "add"),
    ("hooks", "remove"),
    ("hooks", "setter"),
    ("duty", "add"),
    ("duty", "drop"),
    ("duty", "run"),
    ("duty", "prove"),
    ("rule", "propose"),
];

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

/// The row the call belongs to. One with no sub-word stands for every call of its word. The data form of a list shows
/// nobody anything and has none, but for [`NEXT_DATA`].
fn command_of(args: &Args) -> Option<(&'static str, &'static str)> {
    let word = args.pos.first()?.as_str();
    if word == NEXT_DATA.0 && args.has("json") {
        return Some(NEXT_DATA);
    }
    let sub = args.pos.get(1).map_or("", |s| s.as_str());
    let of = |rows: &[(&'static str, &'static str)]| {
        let mut rows = rows.iter().copied();
        rows.find(|(w, s)| *w == word && (s.is_empty() || *s == sub))
    };
    of(CALLERS)
        .filter(|c| *c != SPACE_EDIT || args.pos.get(2).is_some_and(|w| w == "accept"))
        .or_else(|| of(TOOLS))
        .or_else(|| of(LISTS).filter(|_| !args.has("json")))
}

/// The identity of a call, from its arguments: the words of the command and what it is about, so that two callers at
/// two things do not contest one pass. The guard and the command both compute it, so they name the same pass.
pub fn ident_of(args: &Args) -> Option<String> {
    let at = |i: usize| args.pos.get(i).map_or("", |w| w.as_str());
    let flag = |name: &str| args.flag(name).map_or("", str::trim);
    let (word, sub) = command_of(args)?;
    let about = match (word, sub) {
        ("verify", "run" | "record") | GIVE => vec![flag("token")],
        // Several readers record with one token at once, each from a file of its own.
        ("oldrun", "read") => vec![flag("token"), flag("file")],
        // The other words of a new entry may hold patterns, which nothing shows to be quoted.
        ("hooks", "add") => {
            // A text with a blank stood in quotes, where only a variable or a command changes it.
            let shows = |w: &str| match w.contains(char::is_whitespace) {
                true => !w.contains(['$', '`']),
                false => is_written_out(w),
            };
            if !shows(flag("refuse")) || !args.pos.iter().all(|w| shows(w)) {
                return Some(format!("{word} {sub} ?"));
            }
            let says = [at(2), flag("refuse")].join(" ");
            let hash = util::sha256_hex(says.as_bytes());
            return Some(format!("{word} {sub} {}", &hash[..16]));
        }
        ("hooks", "setter") | ("cleanup", "add") => vec![at(2), at(3)],
        ("hooks", "remove") | ("duty" | "job", _) | ("cleanup", "done" | "stays") => {
            vec![at(2), if sub == "prove" { flag("file") } else { "" }]
        }
        ("rule", "propose") => vec![flag("level"), at(2)],
        _ => Vec::new(),
    };
    let about = about.join(" ");
    Some(format!("{word} {sub} {}", about.trim_end()))
}

fn is_one_of(commands: &[(&str, &str)], ident: &str) -> bool {
    commands
        .iter()
        .any(|(word, sub)| ident.starts_with(&format!("{word} {sub} ")))
}

fn needs_its_caller(ident: &str) -> bool {
    is_one_of(CALLERS, ident)
}

/// Whether the line shows what the call is about: the shell hands every word of it on as it is written.
fn is_written_out(ident: &str) -> bool {
    !ident.contains(['$', '`', '*', '?', '[', '{', '~'])
}

/// The hash of the file that `duty prove` attaches, read from the folder the call runs in. Empty for a file that
/// is not there or that the command turns down for its size, and none for any other call.
fn content_of(args: &Args, dir: &Path) -> Option<String> {
    if command_of(args) != Some(("duty", "prove")) {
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

fn open_note(sd: &Path, who: &Caller) -> PathBuf {
    sd.join(OPEN)
        .join(&util::sha256_hex(who.who().as_bytes())[..16])
}

/// Keep that a pass or a mark waits for its tool call, so that it can be taken away without a search.
/// One that `waits` belongs to a line in the background, which goes on after its tool call.
fn note_open(sd: &Path, who: &Caller, pass: &Path, call: &str, waits: bool) {
    use std::io::Write;
    let line = json!({"pass": pass, "call": call, "at": util::now_secs(), "waits": waits,
        "session": who.session});
    let note = open_note(sd, who);
    let _ = fs::create_dir_all(sd.join(OPEN));
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(note) {
        let _ = writeln!(f, "{line}");
    }
}

/// Tool calls that a session starts side by side reach the guard within this many seconds.
const SIDE_BY_SIDE_SECS: u64 = 2;

/// Go through the notes of one file. `keep` says of each whether its pass stays, and may change the note. With no pass
/// waiting this is one failed read.
fn sweep(sd: &Path, note: &Path, keep: &dyn Fn(&mut Value) -> bool) {
    let Ok(text) = fs::read_to_string(note) else {
        return;
    };
    let mut kept = String::new();
    for line in text.lines() {
        let Ok(mut v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let pass = PathBuf::from(v["pass"].as_str().unwrap_or(""));
        if pass.exists() && keep(&mut v) {
            kept.push_str(&format!("{v}\n"));
            continue;
        }
        let is_ours = pass.file_name().is_some_and(|n| {
            let name = n.to_string_lossy();
            name.starts_with(PASS_PREFIX) || name.starts_with(MARK_PREFIX)
        });
        if is_ours && pass.starts_with(sd) {
            let _ = fs::remove_file(pass);
        }
    }
    let _ = match kept.is_empty() {
        true => fs::remove_file(note),
        false => fs::write(note, kept),
    };
}

/// Whether what a line in the background left stays after its caller's turn. A mark stays until the session ends,
/// and a pass for ten more minutes.
fn stays_after_the_turn(sd: &Path, root: &Path, v: &mut Value) -> bool {
    let now = util::now_secs();
    if let Some(over) = v["over"].as_u64() {
        return now.saturating_sub(over) <= PASS_SECS;
    }
    let pass = PathBuf::from(v["pass"].as_str().unwrap_or(""));
    let name = pass.file_name().map(|n| n.to_string_lossy().to_string());
    if name.is_some_and(|n| n.starts_with(MARK_PREFIX)) {
        return true;
    }
    let text = fs::read_to_string(&pass).unwrap_or_default();
    let Some(key) = crate::key::read(sd, root) else {
        return false;
    };
    let Some(mut body) = whole(&key, &text) else {
        return false;
    };
    v["over"] = json!(now);
    body["over"] = json!(now);
    body["sig"] = json!(sign(&key, &body));
    fs::write(&pass, body.to_string()).is_ok()
}

fn caller_of(payload: &Value) -> Caller {
    let text = |k: &str| payload[k].as_str().unwrap_or("").to_string();
    Caller {
        session: text("session_id"),
        agent: text("agent_id"),
        agent_type: text("agent_type"),
    }
}

/// The hook after a tool: the passes filed for this tool call have served. A command that runs too long is put in the
/// background by the harness, and the hook comes while it still runs.
pub fn call_ended(sd: &Path, payload: &Value) {
    let id = payload["tool_use_id"].as_str().unwrap_or("");
    let goes_on = payload["tool_response"]["backgroundTaskId"].is_string();
    sweep(sd, &open_note(sd, &caller_of(payload)), &|v| {
        if goes_on && v["call"] == id {
            v["waits"] = json!(true);
        }
        v["waits"] == true || v["call"] != id
    });
}

/// The caller's next call: the one before it is over, unless the two were started side by side.
fn next_call(sd: &Path, who: &Caller) {
    let now = util::now_secs();
    sweep(sd, &open_note(sd, who), &|v| {
        let age = now.saturating_sub(v["at"].as_u64().unwrap_or(0));
        v["waits"] == true || age < SIDE_BY_SIDE_SECS
    });
}

/// The hook at the end of a turn: no tool call of this caller is under way any more, but for lines in the background.
pub fn turn_ended(sd: &Path, root: &Path, payload: &Value) {
    sweep(sd, &open_note(sd, &caller_of(payload)), &|v| {
        v["waits"] == true && stays_after_the_turn(sd, root, v)
    });
}

/// The hook at the end of a session: nothing that it or its agents started counts any more.
pub fn session_ended(sd: &Path, payload: &Value) {
    let session = caller_of(payload).session;
    for note in fs::read_dir(sd.join(OPEN)).into_iter().flatten().flatten() {
        sweep(sd, &note.path(), &|v| v["session"] != session.as_str());
    }
}

/// Whether the line goes on after its tool call has returned, so that its passes wait for it. In doubt it does.
fn in_background(input: &Value, cmd: &str) -> bool {
    let alone = |(i, _): (usize, &str)| {
        let b = cmd.as_bytes();
        let near = |k: Option<usize>| k.and_then(|k| b.get(k)).copied().unwrap_or(b' ');
        !matches!(near(i.checked_sub(1)), b'&' | b'>' | b'<')
            && !matches!(near(Some(i + 1)), b'&' | b'>')
            && !is_plain_text(cmd, i)
    };
    input["tool_input"]["run_in_background"] == true || cmd.match_indices('&').any(alone)
}

/// Whether the sign at `at` stands in quotes on a line that hands no text to a shell. A shell joins the pieces of a word,
/// so no quoted text of the line may name the engine or hold a variable, and no other program may make a call of it. In
/// a line with a comment, a here-document or a backslash, where an odd quote need not open a text, no sign counts as one.
fn is_plain_text(cmd: &str, at: usize) -> bool {
    if cmd.contains(['#', '\\']) || cmd.contains("<<") || cmd.contains("$'") {
        return false;
    }
    let (mut from, mut is_quoted) = (0, false);
    while let Some(open) = cmd[from..].find(['\'', '"']).map(|k| from + k) {
        let quote = &cmd[open..open + 1];
        let Some(close) = cmd[open + 1..].find(quote).map(|k| open + 1 + k) else {
            return false;
        };
        let text = cmd[open..close].to_ascii_lowercase();
        if text.contains("bf") || text.contains(['$', '`']) {
            return false;
        }
        is_quoted |= (open..close).contains(&at);
        from = close + 1;
    }
    is_quoted && engine_calls(cmd).iter().all(|c| c.via.is_none())
}

/// The arguments of the call when the line is exactly one, read the way the guard reads a claim: no pipe, no
/// here-document, nothing bound to it, and the words read as they are. Redirects of the output are allowed.
fn only_call(cmd: &str) -> Option<Args> {
    let parsed = commands(cmd);
    let [one] = parsed.as_slice() else {
        return None;
    };
    if one.heredoc.is_some() || one.piped || one.bound.is_some() {
        return None;
    }
    match written_calls(cmd).as_slice() {
        [(args, words, true)] if *words == one.words.len() => Some(args.clone()),
        _ => None,
    }
}

/// The programs that add words of their own to the command they run.
const ADDS_WORDS: &[&str] = &["xargs", "parallel", "find -exec"];

/// Every call of the engine that is written out on the line: its arguments, the number of its words, and whether it
/// stands there itself, not behind another program such as `env`, `timeout` or `sh -c`.
fn written_calls(cmd: &str) -> Vec<(Args, usize, bool)> {
    let calls = engine_calls(cmd);
    let adds = |via: &Option<String>| via.as_deref().is_some_and(|v| ADDS_WORDS.contains(&v));
    let written = calls
        .iter()
        .filter(|c| !adds(&c.via) && !c.group && !c.cargo);
    written
        .filter_map(|c| {
            let args = Args::parse(c.words.get(1..)?);
            Some((args, c.words.len(), c.via.is_none()))
        })
        .collect()
}

/// What the guard files for a call.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Gets {
    Pass,
    /// The line may make a call that needs its caller, and gets no pass for it.
    Mark,
    /// The same for a command of `IN_A_LINE`, which gets its pass there. The line may make the call again when that is used.
    PassAndMark,
    /// The line does not show which call it is.
    Nothing,
}

/// A call that is written out on a line.
struct Named {
    ident: String,
    args: Args,
    gets: Gets,
}

/// The calls of a line that name their caller. A command that is refused without a pass must be the whole line, but for
/// those of `IN_A_LINE` that stand on the line themselves. The lead's tools and a verifier's run are named wherever
/// they stand in the line (after `cd`, `&&` or `;`, before a pipe, behind `env`).
fn named_calls(cmd: &str, who: &Caller) -> Vec<Named> {
    let is_alone = only_call(cmd).is_some();
    let is_judge = who.agent_type == crate::judge::ROLE && !who.agent.is_empty();
    let calls = written_calls(cmd)
        .into_iter()
        .filter_map(|(args, _, stands_itself)| {
            let ident = ident_of(&args)?;
            let in_a_line = stands_itself && is_one_of(IN_A_LINE, &ident);
            let may = is_alone || !needs_its_caller(&ident) || in_a_line;
            if !is_written_out(&ident) && is_one_of(SERVE_THEIR_LINE, &ident) {
                let (ident, gets) = (unread_name(&ident), Gets::Pass);
                return Some(Named { ident, args, gets });
            }
            let gets = match may && (is_judge || !is_one_of(&[GIVE], &ident)) {
                _ if !is_written_out(&ident) => Gets::Nothing,
                true if is_alone || !needs_its_caller(&ident) => Gets::Pass,
                true => Gets::PassAndMark,
                false => Gets::Mark,
            };
            Some(Named { ident, args, gets })
        });
    calls.collect()
}

/// The name of a call of `SERVE_THEIR_LINE` whose id or token only the shell knows. It may be any call of its command.
fn unread_name(ident: &str) -> String {
    format!("{} ?", command_words(ident))
}

/// The two words of the command an identity names, without what the call is about.
fn command_words(ident: &str) -> String {
    ident.split(' ').take(2).collect::<Vec<_>>().join(" ")
}

/// The start of the names of the passes of one command, whatever its calls are about.
fn command_prefix(ident: &str) -> String {
    let hash = util::sha256_hex(command_words(ident).as_bytes());
    format!("{PASS_PREFIX}{}-", &hash[..8])
}

/// The start of the names of the passes of one call, whoever makes it.
fn pass_prefix(ident: &str) -> String {
    let hash = util::sha256_hex(ident.as_bytes());
    format!("{}{}-", command_prefix(ident), &hash[..16])
}

/// The same for the marks of the lines that may make it.
fn mark_prefix(ident: &str) -> String {
    pass_prefix(ident).replacen(PASS_PREFIX, MARK_PREFIX, 1)
}

/// Each tool call `call` of each caller has a file of its own, so that the end of one takes nothing from another.
fn file_name(ident: &str, who: &Caller, filed: &Filed) -> String {
    let whose = util::sha256_hex(format!("{} {}", who.who(), filed.call).as_bytes());
    let start = match filed.mark {
        true => mark_prefix(ident),
        false => pass_prefix(ident),
    };
    format!("{start}{}.json", &whose[..16])
}

/// The files in a folder whose names start like this.
fn files_of(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let all = fs::read_dir(dir).into_iter().flatten().flatten();
    all.filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .collect()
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

/// Write the pass of one call into `dir`, signed with the project's key.
pub fn write_pass_in(key: &str, dir: &Path, ident: &str, who: &Caller) -> std::io::Result<()> {
    file_pass(key, dir, ident, who, &Filed::default()).map(drop)
}

/// What a pass says of the tool call it was filed for, besides who made it.
#[derive(Default)]
struct Filed {
    /// The harness's id of the tool call.
    call: String,
    /// See `Gets::Mark`.
    mark: bool,
    /// The hash of the file the call attaches, for a line that is the call alone.
    content: Option<String>,
    /// It ends with its line, so it may live as long as a call can last.
    ends: bool,
    /// The line is this call and nothing else, and the tool call lasts as long as it.
    alone: bool,
}

fn file_pass(
    key: &str,
    dir: &Path,
    ident: &str,
    who: &Caller,
    filed: &Filed,
) -> std::io::Result<PathBuf> {
    // The call may name a token, whose text lies in no file: the pass holds the hash of the call and its command.
    let mut body = json!({"v": 1, "ident": util::sha256_hex(ident.as_bytes()), "call": command_words(ident),
        "at": util::now_secs(), "session": who.session, "agent": who.agent, "agent_type": who.agent_type,
        "ends": filed.ends, "alone": filed.alone});
    if let Some(content) = &filed.content {
        body["content"] = json!(content);
    }
    body["sig"] = json!(sign(key, &body));
    fs::create_dir_all(dir)?;
    let path = dir.join(file_name(ident, who, filed));
    fs::write(&path, body.to_string())?;
    Ok(path)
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
    // After the turn of its caller a pass has ten minutes left.
    let over = v["over"].as_u64();
    let at = over.or(v["at"].as_u64()).unwrap_or(0);
    let lives = match v["ends"] == true && over.is_none() {
        true => CALL_SECS,
        false => PASS_SECS,
    };
    at <= now + 60 && now.saturating_sub(at) <= lives
}

/// A pass on file that is good for a call.
struct Pass {
    file: PathBuf,
    body: Value,
    who: Caller,
}

/// Read a pass: whole, fresh and for this call.
fn read_pass(key: &str, file: &Path, ident: &str, now: u64) -> Result<Pass, Lack> {
    let text = fs::read_to_string(file).map_err(|_| Lack::None)?;
    let body = whole(key, &text).ok_or(Lack::BadSignature)?;
    if !fresh(&body, now) {
        return Err(Lack::Stale);
    }
    if body["ident"] != util::sha256_hex(ident.as_bytes()) {
        return Err(Lack::OtherCall);
    }
    let text_of = |k: &str| body[k].as_str().unwrap_or("").to_string();
    let who = Caller {
        session: text_of("session"),
        agent: text_of("agent"),
        agent_type: text_of("agent_type"),
    };
    if who.session.is_empty() {
        return Err(Lack::NoSession);
    }
    let file = file.to_path_buf();
    Ok(Pass { file, body, who })
}

/// The one caller that has a good pass for the call, with that pass. `fits` says which passes may be meant.
fn one_of(found: Vec<Result<Pass, Lack>>, fits: &dyn Fn(&Pass) -> bool) -> Result<Pass, Lack> {
    let lack = found.iter().find_map(|f| f.as_ref().err().copied());
    let mut good = found.into_iter().flatten().filter(|p| fits(p));
    let first = good.next().ok_or(lack.unwrap_or(Lack::None))?;
    match good.any(|other| other.who.who() != first.who.who()) {
        true => Err(Lack::Contested),
        false => Ok(first),
    }
}

/// What the engine knows of the caller of one of the lead's tools.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    By(Caller),
    /// More than one caller has a pass for this call.
    Contested {
        agent: bool,
    },
    Untold,
}

/// Who runs this call of the lead's tools or this verifier's run. A pass names nobody when the command runs in another
/// session than the pass was filed for, or attaches another file than the guard saw.
pub fn told(p: &Project, args: &Args) -> Told {
    look(p, args, true)
}

/// The same for a command that asks again later: the pass stays as it is.
pub fn peek(p: &Project, args: &Args) -> Told {
    look(p, args, false)
}

fn look(p: &Project, args: &Args, uses: bool) -> Told {
    let (Some(ident), Some(key)) = (ident_of(args), p.read_key()) else {
        return Told::Untold;
    };
    let content = content_of(args, &crate::cli::start_dir(args));
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    let fits = |pass: &Pass| {
        session.is_none_or(|s| pass.who.session == s)
            && (pass.body.get("content").is_none()
                || pass.body["content"].as_str() == content.as_deref())
    };
    let mut found = passes_of(p, args, &key, &pass_prefix(&ident), &ident);
    if is_one_of(SERVE_THEIR_LINE, &ident) {
        let unread = unread_name(&ident);
        found.extend(passes_of(p, args, &key, &pass_prefix(&unread), &unread));
    }
    // A session that runs this very command and nothing else is not held up by an agent whose turn is over.
    let acts = |p: &Pass| fits(p) && p.body["alone"] == true && p.who.agent.is_empty();
    if found.iter().flatten().any(acts) {
        found.retain(|f| f.as_ref().is_ok_and(|p| p.body["over"].is_null()));
    }
    let mut callers = found.iter().flatten().filter(|p| fits(p));
    let agent = callers.any(|p| !p.who.agent.is_empty());
    match one_of(found, &fits) {
        Ok(pass) => {
            // An agent that prints a list in a loop would take the pass of its session in a later round.
            let of_agent = !pass.who.agent.is_empty() && is_one_of(LISTS, &ident);
            let serves_on =
                (is_one_of(SERVE_THEIR_LINE, &ident) || of_agent) && pass.body["ends"] == true;
            if uses && !serves_on {
                let _ = fs::remove_file(&pass.file);
            }
            Told::By(pass.who)
        }
        Err(Lack::Contested) => Told::Contested { agent },
        Err(_) => Told::Untold,
    }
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

/// The passes of a call, or its marks, in each folder that may hold one, and why any of them is not good.
fn passes_of(
    p: &Project,
    args: &Args,
    key: &str,
    prefix: &str,
    ident: &str,
) -> Vec<Result<Pass, Lack>> {
    let files = dirs_of(p, args)
        .into_iter()
        .flat_map(|dir| files_of(&dir, prefix));
    files
        .map(|file| read_pass(key, &file, ident, util::now_secs()))
        .collect()
}

/// The command's side: take the pass of the call `args` names. One of a command that needs its caller is used up by
/// this call, whatever the call then decides. For the lead's tools see `told`.
pub fn take(p: &Project, args: &Args) -> R<Caller> {
    let got = match ident_of(args).is_some_and(|i| needs_its_caller(&i)) {
        true => taken(p, args),
        false => match told(p, args) {
            Told::By(who) => Ok(who),
            Told::Contested { .. } => Err(Lack::Contested),
            Told::Untold => Err(Lack::None),
        },
    };
    got.map_err(|lack| {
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

/// The same for a command that needs its caller, with the bare reason when there is no pass to take. Two callers of one
/// call are both refused, so their passes go.
pub fn taken(p: &Project, args: &Args) -> Result<Caller, Lack> {
    let ident = ident_of(args).ok_or(Lack::None)?;
    let key = p.read_key().ok_or(Lack::None)?;
    let found = passes_of(p, args, &key, &pass_prefix(&ident), &ident);
    let mut got = one_of(found, &|_| true);
    // A longer line of somebody else may be the one that runs this.
    if let Ok(pass) = &got {
        let marks = passes_of(p, args, &key, &mark_prefix(&ident), &ident);
        if marks
            .iter()
            .flatten()
            .any(|m| m.who.who() != pass.who.who())
        {
            got = Err(Lack::Contested);
        }
    }
    if matches!(got, Err(Lack::Contested)) {
        for dir in dirs_of(p, args) {
            drop_passes(&dir, &pass_prefix(&ident));
        }
    }
    let pass = got?;
    // The call of another session than the pass was filed for leaves it to the one it names.
    let session = args.ctx.as_ref().and_then(|c| c.session_id.as_deref());
    if session.is_some_and(|s| pass.who.session != s) {
        return Err(Lack::OtherCall);
    }
    let _ = fs::remove_file(&pass.file);
    Ok(pass.who)
}

/// Take away every pass whose name starts like this.
fn drop_passes(dir: &Path, prefix: &str) {
    for file in files_of(dir, prefix) {
        let _ = fs::remove_file(file);
    }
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
    let sd = state_dir_at_call(table);
    if sd.is_empty() || !crate::session::id::valid_id(&who.session) {
        return;
    }
    next_call(Path::new(&sd), &who);
    for cmd in lines_of(input, table) {
        file_line(input, table, &sd, &who, &cmd);
    }
}

fn file_line(input: &Value, table: &Value, sd: &str, who: &Caller, cmd: &str) {
    let named = named_calls(cmd, who);
    if named.is_empty() {
        return;
    }
    let Some(key) = super::table_key(table, sd) else {
        return;
    };
    let state = Path::new(sd);
    let call = input["tool_use_id"].as_str().unwrap_or("");
    let waits = input["tool_name"] != SHELL || in_background(input, cmd);
    let only = only_call(cmd);
    let alone = !waits && only.is_some();
    // A line that does more than the call may write the file itself.
    let content = only.and_then(|args| {
        let cwd = PathBuf::from(input["cwd"].as_str()?);
        content_of(&args, &args.flag("C").map_or(cwd.clone(), |c| cwd.join(c)))
    });
    for n in named {
        // Each call has the folder of its own intent.
        let dir = caller_pass_dir(table, sd, &n.args);
        if n.gets == Gets::Nothing {
            // It may be any call of its command, so no pass that somebody else left behind must serve it.
            if needs_its_caller(&n.ident) {
                let prefix = command_prefix(&n.ident);
                drop_passes(&dir, &prefix);
                drop_passes(state, &prefix);
            }
            continue;
        }
        let marks: &[bool] = match n.gets {
            Gets::Mark => &[true],
            Gets::PassAndMark => &[false, true],
            _ => &[false],
        };
        for &mark in marks {
            let filed = Filed {
                call: call.to_string(),
                mark,
                content: content.clone().filter(|_| is_written_out(&n.ident)),
                ends: mark || !needs_its_caller(&n.ident),
                alone,
            };
            if let Ok(pass) = file_pass(&key, &dir, &n.ident, who, &filed) {
                note_open(state, who, &pass, call, waits);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who(session: &str, agent: &str) -> Caller {
        let agent_type = if agent.is_empty() { "" } else { "judge" };
        Caller {
            session: session.into(),
            agent: agent.into(),
            agent_type: agent_type.into(),
        }
    }

    /// The passes that a line of the judge gets.
    fn named(cmd: &str) -> Vec<String> {
        let calls = named_calls(cmd, &who("s1", "a1")).into_iter();
        calls
            .filter(|n| matches!(n.gets, Gets::Pass | Gets::PassAndMark))
            .map(|n| n.ident)
            .collect()
    }

    #[test]
    fn a_command_that_needs_its_caller_is_the_whole_line() {
        for (line, ident) in [
            ("bf verify start", "verify start "),
            (
                "bf verify record --token abc --file r.md --dir .",
                "verify record abc",
            ),
            (
                "bf verify record --token abc --file r.md 2>&1",
                "verify record abc",
            ),
            ("bf oldrun ask a/b --records dir", "oldrun ask "),
            (
                "bf oldrun read a/b --records dir --token abc --file v.md",
                "oldrun read abc v.md",
            ),
            (
                "bf oldrun clear a/b N-1 --records dir --why x",
                "oldrun clear ",
            ),
        ] {
            assert_eq!(named(line), [ident], "{line}");
            for longer in [
                format!("cd x && {line}"),
                format!("{line} | cat"),
                format!("{line}; echo done"),
                format!("sh -c '{line}'"),
                format!("env X=1 {line}"),
                format!("echo {line}"),
            ] {
                assert!(named(&longer).is_empty(), "{longer}");
            }
        }
        for line in [
            "bf verify show",
            "bf oldrun check a/b --records dir",
            "bf space edit diff",
            "bf space edit",
            "bf verify record --token $T --file r.md",
        ] {
            assert!(named(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn the_judges_commands_and_an_acceptance_are_named_in_a_longer_line() {
        for (line, ident) in [
            ("bf verdict ask", "verdict ask "),
            ("bf --intent a verdict ask --json | cat", "verdict ask "),
            ("bf verdict give --token t --file -", "verdict give t"),
            (
                "bf verdict give --token t --file - <<'EOF'\n- N-1 | fix | Wording.\nEOF",
                "verdict give t",
            ),
            (
                "bf space edit accept --quote 'Yes, $5 is fine.'",
                "space edit ",
            ),
            (
                "cd p && bf space edit accept --quote Yes. | tail",
                "space edit ",
            ),
            (
                "cat verdict.md | bf verdict give --token t --file -",
                "verdict give t",
            ),
        ] {
            assert_eq!(named(line), [ident], "{line}");
        }
        for line in [
            "sh -c 'bf verdict ask'",
            "env X=1 bf verdict ask",
            "xargs bf verdict ask",
            "bf verdict",
            "bf gate open",
        ] {
            assert!(named(line).is_empty(), "{line}");
        }
    }

    #[test]
    fn a_run_and_the_leads_tools_are_named_wherever_they_are_written_out() {
        for (line, ident) in [
            ("bf verify run --token abc x -- true", "verify run abc"),
            (
                "cd /tmp/copy && bf verify run --token abc x -- cargo test",
                "verify run abc",
            ),
            (
                "for f in a b; do bf verify run --token abc $f -- sh $f; done",
                "verify run abc",
            ),
            (
                "(cd copy && bf verify run --token abc x -- true) 2>&1 | tee out.txt",
                "verify run abc",
            ),
            ("cd copy && bf hooks remove H-1 --why x", "hooks remove H-1"),
            ("bf hooks setter add s1 | cat", "hooks setter add s1"),
            (
                "cd copy; bf duty add review --for everyone",
                "duty add review",
            ),
            ("bf duty drop review --why x; echo $?", "duty drop review"),
            (
                "bf duty run tests -- cargo test $X | tail -5",
                "duty run tests",
            ),
            (
                "cd copy && bf duty prove review --file r.md",
                "duty prove review r.md",
            ),
            ("bf job handback j-1 && git push", "job handback j-1"),
            ("cd copy && bf watch --remote > w.txt 2>&1 &", "watch  "),
            ("bf pulse record ci passed; ls", "pulse  "),
            (
                "bf rule propose --level intent --text x",
                "rule propose intent",
            ),
            ("cd copy && bf next --intent shop | head -40", "next  "),
            ("bf decision list", "decision list "),
            ("bf hooks list", "hooks list "),
            ("bf cleanup done C-1", "cleanup done C-1"),
        ] {
            assert_eq!(named(line), [ident], "{line}");
        }
        // Behind another program that runs the call as it stands.
        for wrap in [
            "env X=1 @",
            "timeout 60 @",
            "command @",
            "sh -c '@'",
            "until @; do sleep 1; done",
        ] {
            let line = wrap.replace('@', "bf hooks remove H-1 --why x");
            assert_eq!(named(&line), ["hooks remove H-1"], "{line}");
        }
        // One whose id or token only the shell knows stands for any call of its command.
        for (line, ident) in [
            ("T=abc; bf verify run --token $T x -- true", "verify run ?"),
            ("bf verify run --token $(cat t) x -- true", "verify run ?"),
            ("bf hooks remove $ID --why x; ls", "hooks remove ?"),
            ("bf duty prove review --file ~/r.md", "duty prove ?"),
            ("bf rule propose --level $L --text x", "rule propose ?"),
            ("bf rule propose $ALL --text x", "rule propose ?"),
            (
                "bf hooks add pre-tool --refuse \"Ask $WHO first.\"",
                "hooks add ?",
            ),
            ("bf hooks add pre-tool --refuse $WHY", "hooks add ?"),
            ("bf hooks add $EVENT --refuse x", "hooks add ?"),
        ] {
            assert_eq!(named(line), [ident], "{line}");
        }
        // A new entry is named by its event and its reason, whatever the shell makes of a pattern.
        let add = |refuse: &str, path: &str| {
            named(&format!(
                "bf hooks add pre-tool --refuse {refuse} --path {path}"
            ))
        };
        assert_eq!(add("x", "src/*"), add("x", "'src/*'"));
        assert_ne!(add("x", "src"), add("y", "src"));
        assert_eq!(
            named("bf duty run a -- true; bf duty run a -- true; bf duty run b -- true"),
            ["duty run a", "duty run a", "duty run b"]
        );
        for line in [
            "bf hooks list --json",
            "bf duty list && ls",
            "bf status --json",
            "bf decision add --note --what x",
            "echo bf duty run tests -- true",
            // What only the shell knows, and a call through another program.
            "bf job handback $ID",
            "bf cleanup done $ID",
            "echo H-1 | xargs bf hooks remove --why x",
            "cargo run -- hooks remove H-1 --why x",
        ] {
            assert!(named(line).is_empty(), "{line}");
        }
    }

    /// Behind a `cd` each kind keeps its rule: the whole line for one that is refused without a pass, a pass for any other.
    #[test]
    fn a_call_behind_a_cd_is_named_by_the_kind_of_its_command() {
        let line = |(word, sub): &(&str, &str)| match (*word, *sub) {
            SPACE_EDIT => "bf space edit accept".to_string(),
            _ => format!("bf {word} {sub} a b --token t --file f"),
        };
        for command in CALLERS.iter().chain(TOOLS).chain(LISTS) {
            let call = line(command);
            let alone = named(&call);
            assert_eq!(alone.len(), 1, "{call}");
            let behind = named(&format!("cd x && {call}"));
            match CALLERS.contains(command) && !IN_A_LINE.contains(command) {
                true => assert!(behind.is_empty(), "{call}"),
                false => assert_eq!(behind, alone, "{call}"),
            }
        }
    }

    #[test]
    fn only_a_judge_gets_a_pass_to_give_a_verdict() {
        let give = "bf verdict give --token t --file -";
        let builder = Caller {
            agent_type: "builder".into(),
            ..who("s1", "a1")
        };
        for other in [who("s1", ""), builder] {
            assert!(named_calls(give, &other)
                .iter()
                .all(|n| n.gets == Gets::Mark));
        }
        assert_eq!(named(give), ["verdict give t"]);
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
        assert!(!in_background(&none, "bf next; echo 'a=1&b=2 & \"c\"'"));
        // What may run, or is not surely in quotes, goes on.
        for line in [
            "bf next; echo 'it is' & ls",
            "sh -c '(sleep 9; bf next) &'",
            "echo 'sleep 9; bf next &' | sh",
            "bash <<< 'sleep 9; bf next &'",
            "sh <<'EOF'\n# don't\nsleep 9 && bf next &\nEOF",
            "# don't wait\nsleep 9 && bf next &",
            "ls # it's here\nbf next > out.txt &",
            "cat > n.md <<'EOF'\nIt's done.\nEOF\n(sleep 9; bf next) &",
            "echo $'it\\'s' ; (sleep 9; bf next) &",
            "echo it\\'s; bf next & echo it\\'s",
            "C='bf next'; eval \"$C &\"",
            "echo 'open & ",
            "sh -c 'sleep 9 && bf hooks remove H-1 --why '\"'\"'it is done'\"'\"' &'",
            "bash -c \"sleep 9 && bf hooks remove H-1 --why \"'done &'",
            "sh -c 'sleep 9 && BF hooks remove H-1 --why done &'",
            "eval sleep 9 '&&' bf next '&'",
        ] {
            assert!(in_background(&none, line), "{line}");
        }
        let asked = json!({"tool_input": {"run_in_background": true}});
        assert!(in_background(&asked, "bf watch"));
    }

    const START: &str = "verify start ";

    /// The passes on file for a call, read after so many seconds.
    fn found(key: &str, dir: &Path, ident: &str, after: u64) -> Result<Caller, Lack> {
        let now = util::now_secs() + after;
        let files = files_of(dir, &pass_prefix(ident));
        let all = files.iter().map(|f| read_pass(key, f, ident, now));
        one_of(all.collect(), &|_| true).map(|p| p.who)
    }

    fn write(dir: &Path, by: &Caller, call: &str, ends: bool) -> PathBuf {
        let filed = Filed {
            call: call.into(),
            ends,
            ..Filed::default()
        };
        file_pass("k", dir, START, by, &filed).unwrap()
    }

    #[test]
    fn a_pass_says_the_session_and_the_agent() {
        for (by, text) in [(who("s1", "a1"), "s1/a1"), (who("s1", ""), "s1")] {
            let dir = tempfile::tempdir().unwrap();
            write_pass_in("k", dir.path(), START, &by).unwrap();
            assert_eq!(found("k", dir.path(), START, 0).unwrap().who(), text);
        }
        assert_ne!(who("s1", "a1").who(), who("s1", "a2").who());
    }

    #[test]
    fn a_pass_with_another_key_a_changed_word_or_the_wrong_call_is_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        let file = write(dir.path(), &who("s1", ""), "", false);
        assert_eq!(
            found("other", dir.path(), START, 0),
            Err(Lack::BadSignature)
        );
        assert_eq!(
            found("k", dir.path(), "verify record x", 0),
            Err(Lack::None)
        );
        let other = read_pass("k", &file, "verify record x", util::now_secs());
        assert_eq!(other.err(), Some(Lack::OtherCall));
        let edited = fs::read_to_string(&file)
            .unwrap()
            .replace("\"s1\"", "\"s2\"");
        fs::write(&file, edited).unwrap();
        assert_eq!(found("k", dir.path(), START, 0), Err(Lack::BadSignature));
    }

    #[test]
    fn an_old_pass_is_not_taken_and_one_that_ends_with_its_call_lives_as_long_as_the_call() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &who("s1", ""), "", false);
        assert_eq!(
            found("k", dir.path(), START, PASS_SECS + 5),
            Err(Lack::Stale)
        );
        write(dir.path(), &who("s1", ""), "", true);
        assert!(found("k", dir.path(), START, PASS_SECS + 5).is_ok());
        assert_eq!(
            found("k", dir.path(), START, 2 * CALL_SECS),
            Err(Lack::Stale)
        );
    }

    #[test]
    fn two_callers_of_one_call_contest_it_and_one_caller_that_files_twice_does_not() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), &who("s1", ""), "t1", false);
        write(dir.path(), &who("s1", ""), "t2", false);
        assert!(found("k", dir.path(), START, 0).is_ok());
        write(dir.path(), &who("s1", "a1"), "t3", false);
        assert_eq!(found("k", dir.path(), START, 0), Err(Lack::Contested));
    }
}
