//! The guard's side of the kind binding (C-28, D-198, D-207, TH-23, TH-35, TH-37): what kind an agent's
//! call is judged as, which tools and engine calls that kind may use, and the pass the claim needs.
//!
//! `resolve` runs first in `decide`. It reads the agent type of the payload and the table the engine
//! signed, which carries the bindings and each kind's tools, and gives back the agent type every later
//! rule keys on: the bound kind for an agent of the four roles, today's agent type for any other agent.
//! It reads one table and starts no process (T-16).
//!
//! Two rules hold in every project, whichever harness is installed: the hold on the explore type and the
//! refusal of `bf rules propose --human` to any agent (`human_rule_denial`, which `decide` calls beside the
//! refusal of `bf checkpoint finding --human`, so a line that hides either keeps the refusal it had). The four-role rules apply only when the table
//! marks the installed harness as the new one, because `reviewer` and `verifier` are both a name of
//! today's agent files and of the four roles.

use super::bind;
use super::{
    alias_value_hides_filing, deny, judge_pass_dir, run_time_before_subcommand, run_time_word,
    state_dir, Decision,
};
use crate::cli::Args;
use crate::shellparse::{commands, engine_calls, Call};
use crate::strings::t;
use serde_json::Value;
use std::path::Path;

/// The harness's explore agent type, the type collectors run on (D-207).
const EXPLORE: &str = "explore";

/// The tools a collector and an agent that holds no kind yet may use.
const READ_TOOLS: &[&str] = &["Read", "Glob", "Grep"];

fn is_explore(atype: &str) -> bool {
    atype.eq_ignore_ascii_case(EXPLORE)
}

fn four_role(atype: &str) -> bool {
    bind::ROLES.contains(&atype)
}

/// Whether the project keeps the role tokens; the table says it, and a table with no word keeps them.
fn tokens_on(table: &Value) -> bool {
    table["tokens"].as_bool() != Some(false)
}

fn new_harness(table: &Value) -> bool {
    table["new_harness"].as_bool() == Some(true)
}

/// The agent type the repair judge's rule and pass key on: the findings and the release judge run as
/// the repair judge's type at the base (R-84).
fn rule_type(kind: &str) -> String {
    match kind {
        "findings-judge" | "release-judge" => crate::judge::AGENT_TYPE.to_string(),
        other => other.to_string(),
    }
}

// ---------------------------------------------------------------- what an agent is bound to

/// How the table stands for one agent of the four roles.
enum Standing {
    /// A live binding of this agent: its kind and the hash of its token.
    Bound { kind: String, hash: String },
    /// No binding: the agent holds no kind yet.
    Unbound,
    /// The binding cannot be read, or the payload has no agent id: a fault leaves the agent narrower.
    Fault,
}

fn standing(input: &Value, table: &Value, atype: &str) -> Standing {
    let agent = input["agent_id"].as_str().unwrap_or("");
    if agent.is_empty() {
        return Standing::Fault;
    }
    let list = match &table["bindings"] {
        Value::Null => return Standing::Unbound,
        Value::Array(a) => a,
        _ => return Standing::Fault,
    };
    let session = input["session_id"].as_str().unwrap_or("");
    for e in list {
        if e["agent"].as_str() != Some(agent) {
            continue;
        }
        let text = |k: &str| e[k].as_str().filter(|s| !s.is_empty());
        let (Some(kind), Some(role), Some(hash)) = (text("kind"), text("role"), text("hash"))
        else {
            return Standing::Fault;
        };
        let other_session = text("session").is_some_and(|s| !session.is_empty() && s != session);
        if role != atype || other_session {
            return Standing::Unbound;
        }
        if table["kinds"][kind]["tools"].as_array().is_none() {
            return Standing::Fault;
        }
        return Standing::Bound {
            kind: kind.to_string(),
            hash: hash.to_string(),
        };
    }
    Standing::Unbound
}

// ---------------------------------------------------------------- the refusals

fn explore_denial(tool: &str) -> Decision {
    let v = [("tool", tool)];
    deny(
        &t("kind_bind.explore.refused", &v),
        &t("kind_bind.explore.because", &v),
        &[&t("kind_bind.explore.step", &v)],
        &t("kind_bind.explore.worked", &v),
    )
}

fn hold_denial(key: &str, tool: &str, role: &str) -> Decision {
    let v = [("tool", tool), ("role", role)];
    deny(
        &t(&format!("kind_bind.{key}.refused"), &v),
        &t(&format!("kind_bind.{key}.because"), &v),
        &[&t(&format!("kind_bind.{key}.step"), &v)],
        &t(&format!("kind_bind.{key}.worked"), &v),
    )
}

fn tool_denial(tool: &str, kind: &str, tools: &[String]) -> Decision {
    let list = tools.join(", ");
    let v = [("tool", tool), ("kind", kind), ("tools", list.as_str())];
    deny(
        &t("kind_bind.tool.refused", &v),
        &t("kind_bind.tool.because", &v),
        &[&t("kind_bind.tool.step", &v)],
        &t("kind_bind.tool.worked", &v),
    )
}

fn mint_denial(what: &str) -> Decision {
    let v = [("command", what)];
    let key = if what.is_empty() {
        "kind_bind.mint.opaque"
    } else {
        "kind_bind.mint"
    };
    deny(
        &t(&format!("{key}.refused"), &v),
        &t(&format!("{key}.because"), &v),
        &[&t(&format!("{key}.step"), &v)],
        &t(&format!("{key}.worked"), &v),
    )
}

fn token_denial(opaque: bool) -> Decision {
    let key = if opaque {
        "kind_bind.token.opaque"
    } else {
        "kind_bind.token"
    };
    deny(
        &t(&format!("{key}.refused"), &[]),
        &t(&format!("{key}.because"), &[]),
        &[&t(&format!("{key}.step"), &[])],
        &t(&format!("{key}.worked"), &[]),
    )
}

// ---------------------------------------------------------------- the shell rules

/// The plain words of a call: its subcommand and what follows, flags apart.
fn plain_of(c: &Call) -> Vec<String> {
    Args::parse(c.words.get(1..).unwrap_or(&[])).pos
}

/// The four commands that mint, lift or hand out a token (D-198, TH-23): refused to every agent of the
/// four roles, so only the conductor hands out tokens. A call whose words before the subcommand are read
/// at run time may be one of them, and is refused too.
fn mint_call(cmd: &str) -> Option<Decision> {
    for c in engine_calls(cmd) {
        let plain = plain_of(&c);
        let sub = plain.first().map(|x| x.as_str()).unwrap_or("");
        let second = plain.get(1).map(|x| x.as_str()).unwrap_or("");
        let run_time = c.group || run_time_before_subcommand(c.words.get(1..).unwrap_or(&[]));
        let named = match (sub, second) {
            ("roles", "token" | "lift") => Some("roles token|lift"),
            ("review", "token") => Some("review token"),
            ("next", _) => Some("next"),
            _ => None,
        };
        if let Some(what) = named {
            return Some(mint_denial(what));
        }
        if run_time {
            return Some(mint_denial(""));
        }
    }
    None
}

/// The words of a call up to the `--` that hands the rest to another program.
fn own_words(c: &Call) -> &[String] {
    let w = c.words.get(1..).unwrap_or(&[]);
    match w.iter().position(|x| x == "--") {
        Some(i) => &w[..i],
        None => w,
    }
}

/// A bound agent's engine calls carry no `--token` but its own (TH-23): a word that does not hash to the
/// token of its binding is refused, and so is a word built at run time that may stand for one.
fn token_call(cmd: &str, hash: &str) -> Option<Decision> {
    for c in engine_calls(cmd) {
        let words = own_words(&c);
        let hides = words.iter().any(|w| {
            w.starts_with('$')
                || w.starts_with('`')
                || (w.starts_with("--token") && run_time_word(w))
        });
        if c.group || hides {
            return Some(token_denial(true));
        }
        let args = Args::parse(c.words.get(1..).unwrap_or(&[]));
        for v in args.multi.get("token").into_iter().flatten() {
            if bind::token_hash(v) != hash {
                return Some(token_denial(false));
            }
        }
    }
    None
}

/// The arguments of a call that is exactly one `bf roles claim` and nothing else on its line.
fn claim_args(cmd: &str) -> Option<Args> {
    let parsed = commands(cmd);
    let [one] = parsed.as_slice() else {
        return None;
    };
    if !one.redirects.is_empty() || one.heredoc.is_some() || one.piped || one.bound.is_some() {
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

pub(crate) fn clean_word(w: &str) -> bool {
    !w.is_empty()
        && w.chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// The token of a call that is exactly `bf roles claim --token <token>` and nothing else on its line.
pub fn claim_token(cmd: &str) -> Option<String> {
    let args = claim_args(cmd)?;
    let token = args.flag("token")?.trim().to_string();
    let plain_only = args.pos == ["roles", "claim"]
        && args.flags.len() == 1
        && args.bools.iter().all(|b| b == "json")
        && args.multi.get("token").is_some_and(|v| v.len() == 1);
    let clean = !token.is_empty()
        && token
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_');
    (plain_only && clean).then_some(token)
}

/// The claim of a project whose human lifted the role tokens (D-198): a call that is exactly `bf roles
/// claim <subject> --kind <kind>`, with at most one `--check` or `--stage` word, and nothing else on its
/// line.
pub fn claim_lifted(cmd: &str) -> Option<bind::Lifted> {
    let args = claim_args(cmd)?;
    let one = |k: &str| args.multi.get(k).is_none_or(|v| v.len() == 1);
    let shaped = args.pos.len() == 3
        && args.pos[..2] == ["roles", "claim"]
        && args
            .flags
            .keys()
            .all(|k| matches!(k.as_str(), "kind" | "check" | "stage"))
        && args.bools.iter().all(|b| b == "json")
        && ["kind", "check", "stage"].iter().all(|k| one(k));
    let word = |k: &str| args.flag(k).map(|w| w.trim().to_string());
    let (subject, kind) = (args.pos.get(2)?.clone(), word("kind")?);
    let (check, stage) = (word("check"), word("stage"));
    let clean = clean_word(&subject)
        && clean_word(&kind)
        && check.iter().chain(stage.iter()).all(|w| clean_word(w))
        && !(check.is_some() && stage.is_some());
    (shaped && clean).then_some(bind::Lifted {
        subject,
        kind,
        check,
        stage,
    })
}

/// What names the pass of a claim line: its token, or the ident of the claim with no token.
pub fn command_ident(cmd: &str) -> Option<String> {
    claim_token(cmd).or_else(|| claim_lifted(cmd).map(|l| l.ident()))
}

/// Whether a claim line is one the guard lets an agent with no kind run: the token form, and with the
/// role tokens lifted the form with no token.
fn claim_allowed(cmd: &str, table: &Value) -> bool {
    claim_token(cmd).is_some() || (!tokens_on(table) && claim_lifted(cmd).is_some())
}

/// The refusal of the human's correction form `bf rules propose --human` to every call whose payload
/// names an agent type, bound or not (C-46, D-214, TH-37). The engine calls of the line are found with
/// `shellparse::engine_calls`; a call whose words before the subcommand cannot be read is refused, and so
/// is a cargo alias call whose words after the program are read at run time, so `--human` cannot hide
/// behind a word the shell expands, an alias, `eval` or `cargo run --`.
pub fn human_rule_denial(agent: &str, cmd: &str) -> Option<Decision> {
    let v = [("agent", agent)];
    let calls = engine_calls(cmd);
    let human = |c: &Call| {
        c.words
            .iter()
            .any(|w| w == "--human" || w.starts_with("--human="))
    };
    let propose = |c: &Call| {
        let plain = plain_of(c);
        plain.first().map(|x| x.as_str()) == Some("rules")
            && plain.get(1).map(|x| x.as_str()) == Some("propose")
    };
    if calls.iter().any(|c| propose(c) && human(c)) {
        return Some(deny(
            &t("kind_bind.human_rule.refused", &v),
            &t("kind_bind.human_rule.because", &v),
            &[&t("kind_bind.human_rule.step", &v)],
            &t("kind_bind.human_rule.worked", &v),
        ));
    }
    let opaque = calls.iter().any(|c| {
        let plain = plain_of(c);
        run_time_before_subcommand(c.words.get(1..).unwrap_or(&[]))
            || (c.group && human(c))
            || (c.cargo
                && c.group
                && (alias_value_hides_filing(cmd)
                    || c.words.iter().skip(1).any(|w| run_time_word(w))))
            || (propose(c) && c.words.iter().skip(1).any(|w| run_time_word(w)))
            || plain.first().is_some_and(|x| run_time_word(x))
            || (plain.first().map(|x| x.as_str()) == Some("rules")
                && plain.get(1).is_some_and(|x| run_time_word(x)))
    });
    opaque.then(|| {
        deny(
            &t("kind_bind.human_rule.opaque.refused", &v),
            &t("kind_bind.human_rule.opaque.because", &v),
            &[&t("kind_bind.human_rule.opaque.step", &v)],
            &t("kind_bind.human_rule.opaque.worked", &v),
        )
    })
}

// ---------------------------------------------------------------- the judgement of a call's kind

/// What kind an agent's call is judged as: the agent type every later rule of `decide` keys on, or a
/// refusal. An empty type (the top-level session) is judged as before.
pub fn resolve(input: &Value, table: &Value) -> Result<String, Decision> {
    let atype = input["agent_type"].as_str().unwrap_or("");
    if atype.is_empty() {
        return Ok(String::new());
    }
    let tool = input["tool_name"].as_str().unwrap_or("");
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    // The hold on the explore type: a collector reads and searches, in every project (D-207, TH-35).
    if is_explore(atype) {
        return if READ_TOOLS.contains(&tool) {
            Ok(atype.to_string())
        } else {
            Err(explore_denial(tool))
        };
    }
    if !new_harness(table) {
        return Ok(atype.to_string());
    }
    if !four_role(atype) {
        // An agent started under one of today's kind names gets no tool its kind's row lacks (TH-26).
        if let Some(tools) = table["kinds"][atype]["tools"].as_array() {
            if !tools.iter().any(|x| x.as_str() == Some(tool)) {
                let list: Vec<String> = tools
                    .iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect();
                return Err(tool_denial(tool, atype, &list));
            }
        }
        return Ok(atype.to_string());
    }
    // An agent of the four roles: no agent of them mints a token (D-198).
    if tool == "Bash" {
        if let Some(d) = mint_call(cmd) {
            return Err(d);
        }
    }
    match standing(input, table, atype) {
        Standing::Fault => {
            if READ_TOOLS.contains(&tool) {
                Ok(atype.to_string())
            } else {
                Err(hold_denial("hold_fault", tool, atype))
            }
        }
        Standing::Unbound => {
            if READ_TOOLS.contains(&tool) || (tool == "Bash" && claim_allowed(cmd, table)) {
                Ok(atype.to_string())
            } else {
                Err(hold_denial("hold", tool, atype))
            }
        }
        Standing::Bound { kind, hash } => {
            let tools: Vec<String> = table["kinds"][kind.as_str()]["tools"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| x.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            if !tools.iter().any(|x| x == tool) {
                return Err(tool_denial(tool, &kind, &tools));
            }
            if tool == "Bash" {
                if let Some(d) = token_call(cmd, &hash) {
                    return Err(d);
                }
            }
            Ok(rule_type(&kind))
        }
    }
}

/// The agent type the rules key on for a call the guard allowed, for the passes written after it.
pub fn effective_type(input: &Value, table: &Value) -> String {
    resolve(input, table).unwrap_or_else(|_| input["agent_type"].as_str().unwrap_or("").to_string())
}

/// The claim's pass: written when an allowed call of an agent of the four roles is
/// exactly `bf roles claim --token <token>`, or with the role tokens lifted `bf roles claim <subject> --kind
/// <kind>` (TH-23). Any other call, or an agent that is not of the four
/// roles, writes none.
pub fn write_claim_pass(input: &Value, table: &Value) {
    let atype = input["agent_type"].as_str().unwrap_or("");
    if !new_harness(table) || !four_role(atype) || input["tool_name"].as_str() != Some("Bash") {
        return;
    }
    let cmd = input["tool_input"]["command"].as_str().unwrap_or("");
    let Some(ident) = command_ident(cmd) else {
        return;
    };
    if claim_lifted(cmd).is_some() && tokens_on(table) {
        return;
    }
    let agent = input["agent_id"].as_str().unwrap_or("");
    let sd = state_dir(table);
    if sd.is_empty() || agent.is_empty() {
        return;
    }
    // A bound agent gets a pass too, so the claim itself refuses it for holding a kind; only an agent
    // whose binding cannot be read gets none.
    if matches!(standing(input, table, atype), Standing::Fault) {
        return;
    }
    let dir = judge_pass_dir(table, sd, cmd);
    let _ = bind::write_pass_in(
        Path::new(sd),
        &dir,
        atype,
        input["session_id"].as_str().unwrap_or(""),
        agent,
        &ident,
        cmd,
    );
}
