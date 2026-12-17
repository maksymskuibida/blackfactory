//! The claim (C-28, D-198, TH-23, TH-25): `bf roles claim --token <token>` binds the agent that runs it to
//! the kind of work its token names, so that the guard judges each later call of that agent by the kind's
//! tools and rules.
//!
//! The guard sees the agent type and the agent id in the hook payload, the engine does not. So the guard
//! writes a signed one-use pass for the claim call (`guard/kind.rs`), found by the token in its command,
//! and the claim takes it: who spoke, in which role. The claim checks the token's kind against the role,
//! the installed agent file against the copy compiled in, and that one agent holds one kind; then it
//! writes the binding to the intent's state folder and rewrites the signed guard table, which carries the
//! bindings and each kind's tools. A binding lasts as long as its token: the table keeps only the
//! bindings whose key still holds the same token hash in the token store.

use crate::refusal::{from_key, R};
use crate::roles::{kinds, Kind};
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// The file of an intent's state folder that holds its bindings.
pub const BINDINGS_FILE: &str = "kind-bindings.json";

/// The start of the name of a claim pass, which ends with the first 16 digits of the token's hash.
pub const PASS_PREFIX: &str = "claim-pass-";

/// How long a pass is fresh, in seconds: the agent runs its claim right after the guard saw it.
pub const PASS_SECS: u64 = 600;

/// The four roles an agent file serves (D-182).
pub const ROLES: &[&str] = &["implementer", "reviewer", "verifier", "judge"];

/// The four agent files, compiled in: the claim compares the installed copy with them (TH-25).
const AGENT_FILES: &[(&str, &str)] = &[
    (
        "implementer",
        include_str!("../../../../harness/claude/agents/implementer.md"),
    ),
    (
        "reviewer",
        include_str!("../../../../harness/claude/agents/reviewer.md"),
    ),
    (
        "verifier",
        include_str!("../../../../harness/claude/agents/verifier.md"),
    ),
    (
        "judge",
        include_str!("../../../../harness/claude/agents/judge.md"),
    ),
];

/// The claim without a token, for a project whose human lifted the role tokens (D-198): `bf roles claim
/// <subject> --kind <kind>`, with the round of the work when the kind has one.
#[derive(Debug, Clone, PartialEq)]
pub struct Lifted {
    pub subject: String,
    pub kind: String,
    /// An audit's check, or a design review's kind.
    pub check: Option<String>,
    /// A stage designer's stage.
    pub stage: Option<String>,
}

impl Lifted {
    /// What names the pass of this claim where a token names the pass of the token form.
    pub fn ident(&self) -> String {
        format!(
            "lifted:{}:{}:{}:{}",
            self.subject,
            self.kind,
            self.check.as_deref().unwrap_or(""),
            self.stage.as_deref().unwrap_or("")
        )
    }
}

/// The name of the pass of a claim: found by the token (or the lifted claim's ident), so agents of one
/// role that start side by side each take their own.
pub fn pass_name(ident: &str) -> String {
    let hash = util::sha256_hex(ident.trim().as_bytes());
    format!("{PASS_PREFIX}{}.json", &hash[..16])
}

/// The hash of a token (or of a lifted claim's ident), as a binding keeps it.
pub fn token_hash(token: &str) -> String {
    util::sha256_hex(token.trim().as_bytes())
}

fn pass_sig(key: &str, body: &Value) -> String {
    util::hmac_sha256_hex(
        key.trim().as_bytes(),
        serde_json::to_string(body).unwrap_or_default().as_bytes(),
    )
}

/// The guard's side: write the signed one-use pass for the claim of `token` or of a lifted claim's ident (the role of the agent type,
/// session, agent id, time and command) into `dir`; the key is the project's, in `state_dir`.
pub fn write_pass_in(
    state_dir: &Path,
    dir: &Path,
    role: &str,
    session: &str,
    agent: &str,
    token: &str,
    command: &str,
) -> std::io::Result<()> {
    let key = fs::read_to_string(state_dir.join("key"))?;
    let path = dir.join(pass_name(token));
    // A fresh pass of the same name that names another agent is not overwritten: the line of a claim with
    // no token is no secret of one agent, so two agents may run it side by side. Neither is bound to
    // the other; the pass is marked contested and the claim that takes it refuses (F-764).
    let contested = fresh_pass_of_another(&key, &path, agent);
    let mut body = json!({"v": 1, "role": role, "session": session,
        "agent": if contested { "" } else { agent },
        "token": token_hash(token), "at": util::now_secs(), "command": command});
    if contested {
        body["contested"] = json!(true);
    }
    let sig = pass_sig(&key, &body);
    body["sig"] = Value::String(sig);
    fs::create_dir_all(dir)?;
    fs::write(path, body.to_string())
}

/// Whether the file at `path` is a whole, fresh pass of the guard that names an agent other than `agent`.
fn fresh_pass_of_another(key: &str, path: &Path, agent: &str) -> bool {
    let Ok(text) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(mut v) = serde_json::from_str::<Value>(&text) else {
        return false;
    };
    let sig = v
        .as_object_mut()
        .and_then(|o| o.remove("sig"))
        .and_then(|x| x.as_str().map(|x| x.to_string()))
        .unwrap_or_default();
    if sig.is_empty() || pass_sig(key, &v) != sig {
        return false;
    }
    let at = v["at"].as_u64().unwrap_or(0);
    let fresh = util::now_secs().saturating_sub(at) <= PASS_SECS;
    let named = v["agent"].as_str().unwrap_or("");
    fresh && (v["contested"].as_bool() == Some(true) || named != agent)
}

/// Who spoke: what the pass says.
struct Pass {
    role: String,
    session: String,
    agent: String,
}

/// Take the one-use pass of `token`: it exists only when the guard saw an agent of one of the four roles
/// run the claim with that token, signed it with the project's key, and it is fresh. A pass that is
/// whole and fresh is used up by this claim, whatever the claim then decides.
fn take_pass(p: &Project, token: &str) -> R<Pass> {
    let none = || from_key("kind_bind.claim.no_pass", &[]);
    let name = pass_name(token);
    let own = p.intent_state_file(&name);
    let path = if own.exists() {
        own
    } else {
        p.state_dir().join(&name)
    };
    let text = fs::read_to_string(&path).map_err(|_| none())?;
    let mut v: Value = serde_json::from_str(&text).map_err(|_| none())?;
    let sig = v
        .as_object_mut()
        .and_then(|o| o.remove("sig"))
        .and_then(|x| x.as_str().map(|x| x.to_string()))
        .unwrap_or_default();
    let key = p.read_key().ok_or_else(none)?;
    if sig.is_empty() || pass_sig(&key, &v) != sig {
        return Err(from_key("kind_bind.claim.bad_signature", &[]));
    }
    let at = v["at"].as_u64().unwrap_or(0);
    let now = util::now_secs();
    if at > now + 60 || now.saturating_sub(at) > PASS_SECS {
        let _ = fs::remove_file(&path);
        return Err(from_key("kind_bind.claim.stale", &[]));
    }
    let _ = fs::remove_file(&path);
    if v["contested"].as_bool() == Some(true) {
        return Err(from_key("kind_bind.claim.contested", &[]));
    }
    let text_of = |k: &str| v[k].as_str().unwrap_or("").to_string();
    if text_of("token") != token_hash(token)
        || super::kind::command_ident(&text_of("command")).as_deref() != Some(token)
    {
        return Err(from_key("kind_bind.claim.other_pass", &[]));
    }
    let (role, agent) = (text_of("role"), text_of("agent"));
    if !ROLES.contains(&role.as_str()) {
        return Err(none());
    }
    if agent.is_empty() {
        return Err(from_key("kind_bind.claim.no_agent", &[]));
    }
    Ok(Pass {
        role,
        session: text_of("session"),
        agent,
    })
}

/// The part of an agent file above its worker-rules section: the installer writes the section from the
/// data, so only what is above it must match.
fn above_rules(text: &str) -> String {
    let mut out = String::new();
    for line in text.split_inclusive('\n') {
        if line.trim_end_matches('\n') == "## Worker rules" {
            break;
        }
        out.push_str(line);
    }
    out
}

/// Why the installed agent file of `role` differs from the copy compiled in, when it does (TH-25): the
/// stem of the refusal.
fn agent_file_problem(p: &Project, role: &str) -> Option<&'static str> {
    let compiled = AGENT_FILES.iter().find(|(r, _)| *r == role)?.1;
    let path = p.root.join(format!(".claude/agents/{role}.md"));
    let Ok(text) = fs::read_to_string(&path) else {
        return Some("kind_bind.claim.file_missing");
    };
    if above_rules(&text) != above_rules(compiled) {
        return Some("kind_bind.claim.file_differs");
    }
    None
}

/// The key of the token store that holds `token`, if any does.
fn key_of(p: &Project, token: &str) -> Option<String> {
    crate::run::read_tokens(p)
        .as_object()?
        .iter()
        .find(|(_, v)| v.as_str() == Some(token))
        .map(|(k, _)| k.clone())
}

// ---------------------------------------------------------------- the bindings of an intent

/// The bindings the intent's file holds, as stored.
fn read_entries(p: &Project) -> Vec<Value> {
    if !p.layout.has_intent() {
        return Vec::new();
    }
    fs::read_to_string(p.intent_state_file(BINDINGS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// The events that close the work of a judge, a checkpoint review or audit round, a checkpoint fix or sync,
/// each with the field that names its subject (the work a token of the same key would be spent by).
const CLOSING: &[(&str, &str)] = &[
    ("amend.judge", "amend"),
    ("finding.judge", "subject"),
    ("release.judge", "subject"),
    ("checkpoint.review.done", "checkpoint"),
    ("checkpoint.fix.built", "checkpoint"),
    ("checkpoint.fix.reviewed", "checkpoint"),
    ("checkpoint.sync.built", "checkpoint"),
    ("checkpoint.sync.reviewed", "checkpoint"),
];

/// Whether an event ends the work of `subject` for a binding made with no token (key `key`): the start or
/// stop of a run, a report, verdict or park of the subject's work, or one of the events that close the
/// work of a judge, a checkpoint review, audit round, fix or sync (D-198).
fn ends_work(ev: &Value, key: &str, subject: &str) -> bool {
    let kind = ev["kind"].as_str().unwrap_or("");
    if kind == "run.start" || kind == "run.stop" {
        return true;
    }
    if let Some((_, field)) = CLOSING.iter().find(|(k, _)| *k == kind) {
        if ev[*field].as_str() != Some(subject) {
            return false;
        }
        // An audit round ends with the report of its own check, not with another check's.
        if kind == "checkpoint.review.done" {
            if let Some((_, check)) = key.split_once(":audit:") {
                return ev["source"].as_str() == Some(check);
            }
        }
        return true;
    }
    let ends = kind.contains("report") || kind.contains("verdict") || kind.ends_with(".park");
    let of_subject = ["unit", "checkpoint", "subject"]
        .iter()
        .any(|f| ev[*f].as_str() == Some(subject));
    ends && of_subject
}

/// What decides whether a binding still stands: the token store, and the log of the intent when a binding
/// was made with no token (the human lifted the role tokens).
struct Standing {
    tokens: Value,
    events: Vec<Value>,
}

impl Standing {
    /// Read the token store, and the log only when some entry needs it. Call before taking the tokens'
    /// lock, which a log read must not wait inside.
    fn load(p: &Project, entries: &[Value]) -> Standing {
        if entries.iter().any(is_lifted) {
            Standing::with_log(p)
        } else {
            Standing {
                tokens: crate::run::read_tokens(p),
                events: Vec::new(),
            }
        }
    }

    /// The same, with the log read whatever the entries hold.
    fn with_log(p: &Project) -> Standing {
        Standing {
            tokens: crate::run::read_tokens(p),
            events: crate::events::load_log(p)
                .map(|l| l.events)
                .unwrap_or_default(),
        }
    }

    /// Whether a binding stands: a token binding while its key still holds the same token hash, a binding
    /// made with no token until a run starts or stops or its subject reports.
    fn is_live(&self, e: &Value) -> bool {
        if is_lifted(e) {
            let (Some(subject), Some(mark)) = (e["subject"].as_str(), e["mark"].as_u64()) else {
                return false;
            };
            let key = e["key"].as_str().unwrap_or("");
            return !self
                .events
                .iter()
                .skip(mark as usize)
                .any(|ev| ends_work(ev, key, subject))
                && self.events.len() >= mark as usize;
        }
        let (Some(key), Some(hash)) = (e["key"].as_str(), e["hash"].as_str()) else {
            return false;
        };
        self.tokens
            .get(key)
            .and_then(|t| t.as_str())
            .is_some_and(|t| token_hash(t) == hash)
    }
}

fn is_lifted(e: &Value) -> bool {
    e["lifted"].as_bool() == Some(true)
}

fn write_entries(p: &Project, entries: &[Value]) -> R<()> {
    let path = p.intent_state_file(BINDINGS_FILE);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    util::atomic_write(&path, serde_json::to_string(entries)?.as_bytes())?;
    Ok(())
}

/// The bindings of an intent that still stand, each with the role its kind sits under, for the guard
/// table (D-198).
pub fn live_bindings(p: &Project) -> Vec<Value> {
    let entries = read_entries(p);
    let st = Standing::load(p, &entries);
    entries
        .into_iter()
        .filter(|e| st.is_live(e))
        .filter_map(|mut e| {
            let role = kinds::get(e["kind"].as_str()?)?.role;
            e["role"] = json!(role);
            e["space"] = json!(p.space());
            e["intent"] = json!(p.intent());
            Some(e)
        })
        .collect()
}

/// The kind a binding gives an agent, for the judge's check (H-37): the kind of the agent's live binding
/// in this intent.
pub fn bound_kind(p: &Project, agent: &str) -> Option<String> {
    if agent.is_empty() {
        return None;
    }
    live_bindings(p)
        .into_iter()
        .find(|e| e["agent"].as_str() == Some(agent))
        .and_then(|e| e["kind"].as_str().map(|k| k.to_string()))
}

/// The rows of the kind table the guard needs, for the signed table: each kind's role and tools.
pub fn kind_rows() -> Value {
    let mut rows = serde_json::Map::new();
    for k in kinds::KINDS {
        rows.insert(
            k.name.to_string(),
            json!({"role": k.role, "tools": k.tools}),
        );
    }
    Value::Object(rows)
}

/// A change of the token store, or a report of the work, ends the bindings whose token it dropped or
/// spent, or whose work it closed: the file is cleaned and the signed table rewritten, so the agent is held
/// again (D-198). Called by `spend_token`, `sync_tokens` and the report commands, after their own lock is
/// let go. It writes nothing for an intent that has no binding.
pub fn tokens_changed(p: &Project) -> R<()> {
    if !p.layout.has_intent() || !p.intent_state_file(BINDINGS_FILE).exists() {
        return Ok(());
    }
    let events = Standing::load(p, &read_entries(p)).events;
    {
        let _tl = crate::lock::tokens(p)?;
        let st = Standing {
            tokens: crate::run::read_tokens(p),
            events,
        };
        let all = read_entries(p);
        let live: Vec<Value> = all.iter().filter(|e| st.is_live(e)).cloned().collect();
        if live.len() != all.len() {
            write_entries(p, &live)?;
        }
    }
    p.write_guard()
}

// ---------------------------------------------------------------- the claim

/// What the claim call carries: the token of the token form, or the subject, kind and round of the form
/// with no token.
#[derive(Default)]
pub struct ClaimArgs<'a> {
    pub token: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub kind: Option<&'a str>,
    pub check: Option<&'a str>,
    pub stage: Option<&'a str>,
}

/// `bf roles claim --token <token>`, or with the role tokens lifted `bf roles claim <subject> --kind
/// <kind>`: bind the agent that holds the pass of this call to the kind of the token's key (or the
/// kind named), write its brief head and print it with the brief's path.
pub fn claim(p: &Project, a: &ClaimArgs) -> R<Value> {
    if !kinds::new_harness(p) {
        return Err(from_key("kind_bind.claim.old_harness", &[]));
    }
    let token = a.token.map(str::trim).filter(|x| !x.is_empty());
    match (token, a.kind) {
        (Some(_), Some(_)) => Err(from_key("kind_bind.claim.both", &[])),
        (None, Some(kind)) => claim_lifted(p, a, kind),
        (Some(token), None) => claim_token(p, token),
        (None, None) => Err(from_key("kind_bind.claim.no_token", &[])),
    }
}

fn claim_token(p: &Project, token: &str) -> R<Value> {
    let pass = take_pass(p, token)?;
    let Some(key) = key_of(p, token) else {
        return Err(from_key("kind_bind.claim.spent", &[]));
    };
    let Some(kk) = kinds::of_key(p, &key) else {
        return Err(from_key("kind_bind.claim.shape", &[("key", &key)]));
    };
    bind_agent(p, pass, key, kk, token_hash(token), false)
}

/// The key a claim with no token works for: the key the token store would hold for this work, so the brief
/// and its head are those of the same work.
fn lifted_key(a: &Lifted, kind: &Kind) -> String {
    let s = &a.subject;
    match (kind.name, a.check.as_deref(), a.stage.as_deref()) {
        ("repair-judge", _, _) => format!("{s}:judge"),
        ("findings-judge", _, _) => format!("{s}:judge:1"),
        ("release-judge", _, _) => format!("{s}:judge-release:1"),
        ("design-reviewer", Some(review), _) => format!("{s}:design-reviewer:{review}"),
        (_, Some(check), _) => format!("{s}:audit:{check}"),
        (name, _, Some(stage)) => format!("{s}:{name}:{stage}"),
        (name, _, _) => format!("{s}:{name}"),
    }
}

fn claim_lifted(p: &Project, a: &ClaimArgs, kind_name: &str) -> R<Value> {
    if p.policy.roles.tokens {
        return Err(from_key("kind_bind.claim.tokens_on", &[]));
    }
    let Some(subject) = a.subject.filter(|s| super::kind::clean_word(s)) else {
        return Err(from_key("kind_bind.claim.no_subject", &[]));
    };
    let Some(kind) = kinds::get(kind_name) else {
        return Err(from_key(
            "kind_bind.claim.unknown_kind",
            &[("kind", kind_name)],
        ));
    };
    let word = |w: Option<&str>| w.map(|x| x.to_string());
    let lifted = Lifted {
        subject: subject.to_string(),
        kind: kind.name.to_string(),
        check: word(a.check),
        stage: word(a.stage),
    };
    let pass = take_pass(p, &lifted.ident())?;
    let key = lifted_key(&lifted, kind);
    // The key must be a shape of the kind named, so the brief and its head are those of this work.
    let Some(kk) = kinds::of_key(p, &key).filter(|kk| kk.kind.name == kind.name) else {
        return Err(from_key("kind_bind.claim.shape", &[("key", &key)]));
    };
    bind_agent(p, pass, key, kk, token_hash(&lifted.ident()), true)
}

/// The part of the claim both forms share: the checks of the pass, the role and the agent file, the
/// brief, and the binding itself.
fn bind_agent(
    p: &Project,
    pass: Pass,
    key: String,
    kk: kinds::KeyKind,
    hash: String,
    lifted: bool,
) -> R<Value> {
    let kind = kk.kind;
    if kind.role != pass.role {
        return Err(from_key(
            "kind_bind.claim.other_role",
            &[
                ("key", &key),
                ("kind", kind.name),
                ("kind_role", kind.role),
                ("role", &pass.role),
            ],
        ));
    }
    if let Some(stem) = agent_file_problem(p, &pass.role) {
        return Err(from_key(stem, &[("role", &pass.role)]));
    }
    // One agent holds one kind, and one token binds one agent (TH-23). A claim with no token names no
    // token, so only the agent is checked.
    let check_free = |entries: &[Value]| -> R<()> {
        if let Some(e) = entries
            .iter()
            .find(|e| e["agent"].as_str() == Some(pass.agent.as_str()))
        {
            return Err(from_key(
                "kind_bind.claim.agent_bound",
                &[("kind", e["kind"].as_str().unwrap_or(""))],
            ));
        }
        if !lifted
            && entries
                .iter()
                .any(|e| e["hash"].as_str() == Some(hash.as_str()))
        {
            return Err(from_key("kind_bind.claim.token_bound", &[]));
        }
        Ok(())
    };
    let standing = |entries: Vec<Value>| -> Vec<Value> {
        let st = Standing::load(p, &entries);
        entries.into_iter().filter(|e| st.is_live(e)).collect()
    };
    check_free(&standing(read_entries(p)))?;
    // The brief: the head goes into the file when it exists; when it does not, the claim acts by the
    // key's shape, and a brief only the conductor writes refuses here, before anything is bound.
    let brief_file = kk.brief.as_ref().map(|f| p.briefs_dir().join(f));
    let written = brief_file.as_ref().is_some_and(|f| f.exists());
    let shown = if written {
        crate::run::head::stamp(p, &key)?;
        let head = crate::run::head::text(p, &key).unwrap_or_default();
        let path = brief_file
            .as_ref()
            .map(|f| f.display().to_string())
            .unwrap_or_default();
        format!("{head}{}\n", t("kind_bind.brief.path", &[("path", &path)]))
    } else {
        crate::run::head::missing(p, &key)?.unwrap_or_default()
    };
    // A claim with no token stands until a run starts or stops or its subject reports: the log's length
    // now marks where its work begins.
    let mark = if lifted {
        crate::events::load_log(p)
            .map(|l| l.events.len())
            .unwrap_or(0)
    } else {
        0
    };
    let subject = key.split(':').next().unwrap_or("").to_string();
    {
        // The log is read before the tokens' lock is taken, whatever the entries hold.
        let events = Standing::with_log(p).events;
        let _tl = crate::lock::tokens(p)?;
        let st = Standing {
            tokens: crate::run::read_tokens(p),
            events,
        };
        let mut entries: Vec<Value> = read_entries(p)
            .into_iter()
            .filter(|e| st.is_live(e))
            .collect();
        check_free(&entries)?;
        let mut entry = json!({
            "agent": pass.agent,
            "session": pass.session,
            "kind": kind.name,
            "subject": subject,
            "key": key,
            "hash": hash,
        });
        if lifted {
            entry["lifted"] = json!(true);
            entry["mark"] = json!(mark);
        }
        entries.push(entry);
        write_entries(p, &entries)?;
    }
    p.write_guard()?;
    Ok(json!({
        "claimed": true,
        "kind": kind.name,
        "role": kind.role,
        "key": key,
        "subject": subject,
        "brief": brief_file.map(|f| f.display().to_string()),
        "text": shown,
    }))
}

/// What `bf roles claim` prints: the head and the brief's path, or the head with the command that
/// writes the brief.
pub fn text(v: &Value) -> String {
    v["text"].as_str().unwrap_or("").to_string()
}
