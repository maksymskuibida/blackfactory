//! The guard's rules of the human-absent flag (R-74, D-96): while the run's flag is on, the tools that
//! ask the human are refused with the step to take in their place; and, flag or not, the hook commands
//! and the harness's own program are kept from every agent, in the shell and in the listed tools that
//! run a command line or type (R-72 acceptance 4, finding F-220).
//!
//! The tool lists are adapter data (`harness/claude/adapter.toml`); the policy adds to the command and
//! input lists, and names the tools refused under the flag, by name or by prefix. A tool that no list
//! names passes unseen: D-94 states it as a limit.

use super::{deny, Decision};
use crate::adapter::{ToolField, DATA};
use crate::strings::t;
use serde_json::Value;
use std::collections::HashMap;

/// Does the tool name match a policy entry, by name or by prefix (a trailing `*` is dropped)?
fn named_by(entry: &str, tool: &str) -> bool {
    let e = entry.trim().trim_end_matches('*');
    !e.is_empty() && tool.starts_with(e)
}

fn policy_list(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
}

/// The field of a tool in an adapter list, when the tool is one of its entries.
fn adapter_entry<'a>(list: &'a [ToolField], tool: &str) -> Option<&'a ToolField> {
    list.iter().find(|e| e.tool == tool)
}

/// Every string in a value, keys left out.
fn texts_of(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|x| texts_of(x, out)),
        Value::Object(m) => m.values().for_each(|x| texts_of(x, out)),
        _ => {}
    }
}

/// The texts a tool's input carries in a field, or every text of the input when the field is empty.
pub(super) fn input_texts(ti: &Value, field: &str) -> Vec<String> {
    let mut out = Vec::new();
    if field.is_empty() {
        texts_of(ti, &mut out);
    } else if let Some(v) = ti.get(field) {
        texts_of(v, &mut out);
    }
    out
}

/// How a tool is listed for a rule: by the adapter with its field, or by the policy (every text).
pub(super) fn listed(adapter: &[ToolField], policy: &Value, tool: &str) -> Option<String> {
    if let Some(e) = adapter_entry(adapter, tool) {
        return Some(e.field.to_string());
    }
    policy_list(policy)
        .any(|e| named_by(e, tool))
        .then(String::new)
}

fn step_lines(key: &str) -> Vec<String> {
    t(key, &[])
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect()
}

fn denial(group: &str, tool: &str) -> Decision {
    let v = [("tool", tool)];
    let steps = step_lines(&format!("guard_absent.{group}.steps"));
    let steps: Vec<&str> = steps.iter().map(|s| s.as_str()).collect();
    deny(
        &t(&format!("guard_absent.{group}.refused"), &v),
        &t(&format!("guard_absent.{group}.because"), &v),
        &steps,
        &t(&format!("guard_absent.{group}.worked"), &v),
    )
}

/// The listed tools in the one flow: a command line one of them runs is judged as the shell tool's, and
/// text one of them types or sends may not hold a command that is the human's own word.
pub(super) fn listed_call(tool: &str, ti: &Value, table: &Value, cwd: &str) -> Option<Decision> {
    if let Some(field) = listed(DATA.command_tools, &table["command_tools"], tool) {
        for text in input_texts(ti, &field) {
            let d = super::check_bash_budgeted(table, cwd, &text);
            if !d.allow {
                return Some(d);
            }
        }
    }
    let field = listed(DATA.input_tools, &table["input_tools"], tool)?;
    let types_it = input_texts(ti, &field).iter().any(|text| {
        let low = text.to_lowercase();
        let named = |c: &&str| holds_command(&low, &c.to_lowercase());
        DATA.absent_commands.iter().any(named)
    });
    types_it.then(|| denial("typed", tool))
}

/// Whether the text holds the command as a word of its own. In `commands/NAME.md` it is a part of a path.
fn holds_command(text: &str, command: &str) -> bool {
    text.match_indices(command).any(|(at, _)| {
        let of_a_word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-' | '/');
        let mut after = text[at + command.len()..].chars();
        let goes_on = match after.next() {
            Some('.') => after.next().is_some_and(char::is_alphanumeric),
            Some(c) => of_a_word(c),
            None => false,
        };
        !goes_on && !text[..at].ends_with(|c: char| of_a_word(c) || c == '.')
    })
}

/// Is a program word one of the harness's own programs (`claude`)? Case is ignored, as for the engine's
/// name, since the default macOS volume opens `/usr/local/bin/Claude` as `claude`.
fn is_harness_program(w: &str) -> bool {
    let b = super::basename(w.strip_prefix('=').unwrap_or(w));
    DATA.programs.iter().any(|p| b.eq_ignore_ascii_case(p)) || is_harness_package(w)
}

/// Does the word name the harness's package, with or without a version (`pkg@latest`)?
fn is_harness_package(w: &str) -> bool {
    DATA.packages
        .iter()
        .any(|p| w == *p || w.strip_prefix(p).is_some_and(|r| r.starts_with('@')))
}

/// Does a word of a script path run inside the harness's package (`.../node_modules/pkg/cli.js`, `$(npm root -g)/pkg/cli.js`)?
fn in_harness_package(w: &str) -> bool {
    DATA.packages.iter().any(|p| w.contains(&format!("/{p}/")))
}

/// The shell lines an `osascript` call hands to a shell: the quoted text after `do shell script`.
fn osascript_lines(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for a in args {
        let mut rest = a.as_str();
        while let Some(i) = rest.find("do shell script") {
            rest = &rest[i + "do shell script".len()..];
            let r = rest.trim_start();
            if let Some(q) = r.strip_prefix('"') {
                let mut line = String::new();
                let mut it = q.chars();
                while let Some(c) = it.next() {
                    match c {
                        '\\' => line.extend(it.next()),
                        '"' => break,
                        c => line.push(c),
                    }
                }
                out.push(line);
            }
        }
    }
    out
}

/// Programs that run the program they are given: the first plain word after their own options.
const RUNNERS: &[&str] = &["npx", "bunx", "pnpx", "xargs", "nohup", "doas"];
/// Package tools whose `exec` or `dlx` runs a program.
const PACKAGE_RUNNERS: &[&str] = &["npm", "pnpm", "yarn", "bun"];

/// Does one simple command start the harness's own program with arguments that `with` picks?
fn starts_harness(
    words: &[String],
    vars: &[HashMap<String, String>],
    with: &dyn Fn(&[String]) -> bool,
) -> bool {
    let Some(i) = crate::shellparse::program_index(words) else {
        return false;
    };
    let prog = &words[i];
    let args = &words[i + 1..];
    let named = |w: &str| {
        is_harness_program(w)
            || (w.contains('$')
                && vars
                    .iter()
                    .any(|v| is_harness_program(&super::subst_vars(w, v))))
    };
    if named(prog) {
        return with(args);
    }
    let base = super::basename(prog);
    if matches!(base, "node" | "nodejs" | "bun" | "deno")
        && args.iter().any(|a| in_harness_package(a))
        && with(args)
    {
        return true;
    }
    if base == "osascript" {
        let hit = osascript_lines(args).iter().any(|l| {
            let parsed = crate::shellparse::commands(l);
            let v = super::var_readings(&super::assigned_vars(&parsed));
            parsed.iter().any(|p| starts_harness(&p.words, &v, with))
        });
        if hit {
            return true;
        }
    }
    let runs = |rest: &[String]| {
        rest.iter()
            .position(|a| !a.starts_with('-'))
            .is_some_and(|k| named(&rest[k]) && with(&rest[k + 1..]))
    };
    if RUNNERS.contains(&base) && runs(args) {
        return true;
    }
    if PACKAGE_RUNNERS.contains(&base) {
        if let Some(k) = args
            .iter()
            .position(|a| matches!(a.as_str(), "exec" | "dlx" | "x"))
        {
            // What stands after the first `--` belongs to the program, like what stands before it.
            let mut rest = args[k + 1..].to_vec();
            if runs(&rest) {
                return true;
            }
            if let Some(at) = rest.iter().position(|a| a == "--") {
                rest.remove(at);
                if runs(&rest) {
                    return true;
                }
            }
        }
    }
    if base == "find" {
        return crate::shellparse::exec_commands(args)
            .iter()
            .any(|c| starts_harness(c, vars, with));
    }
    false
}

/// Do the arguments take up a session that already exists? Its new words reach that session's prompt hook
/// under the session's own id, so in the main session they read as the human's.
fn takes_up_a_session(args: &[String], vars: &[HashMap<String, String>]) -> bool {
    const LONG: &[&str] = &[
        "--resume",
        "--continue",
        "--session-id",
        "--from-pr",
        "--teleport",
    ];
    let takes = |a: &str| {
        if a.starts_with("--") {
            return LONG.contains(&a.split('=').next().unwrap_or(a));
        }
        // A cluster of short flags (`-pc`, `-pr <id>`): `-p`, `-v` and `-h` take no value.
        a.strip_prefix('-')
            .and_then(|s| s.chars().find(|c| !"pvh".contains(*c)))
            .is_some_and(|c| c == 'r' || c == 'c')
    };
    args.iter().take_while(|a| *a != "--").any(|a| {
        takes(a)
            || vars.iter().any(|v| {
                super::subst_vars(a, v)
                    .split_whitespace()
                    .next()
                    .is_some_and(takes)
            })
    })
}

/// A shell command that hands words to a session that already exists is refused, however the harness is
/// reached.
pub(super) fn resume_denial(cmd: &str) -> Option<Decision> {
    let parsed = crate::shellparse::commands(cmd);
    let vars = super::var_readings(&super::assigned_vars(&parsed));
    let hit = parsed
        .iter()
        .any(|p| starts_harness(&p.words, &vars, &|a| takes_up_a_session(a, &vars)));
    hit.then(|| denial("resume", ""))
}

/// Code handed to an interpreter that takes up a session: a line it hands to a shell, or an argument list
/// that starts with the harness's program. A plain start of the harness is open, as it is in the shell.
pub(super) fn resume_code_denial(code: &str) -> Option<Decision> {
    let code = super::without_comment_lines(code);
    if !super::code_has_call(&code) {
        return None;
    }
    let chars: Vec<char> = code.chars().collect();
    let literals: Vec<String> = super::literal_spans(&chars)
        .into_iter()
        .map(|(text, _, _)| text)
        .collect();
    if let Some(d) = literals
        .iter()
        .filter(|l| l.contains(char::is_whitespace))
        .find_map(|l| resume_denial(l))
    {
        return Some(d);
    }
    let list = literals
        .iter()
        .position(|l| is_harness_program(l.trim()))
        .is_some_and(|k| takes_up_a_session(&literals[k + 1..], &[]));
    if list {
        return Some(denial("resume", ""));
    }
    engine_call_in_code(&code, "hook").then(|| denial("hook", ""))
}

/// The words of code, with quotes, commas, brackets and the signs between them read as spaces.
fn words_of_code(code: &str) -> Vec<String> {
    code.split(|c: char| c.is_whitespace() || "\"'`,[](){};=|&<>+".contains(c))
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

/// Do the words of the code hold a call of the engine with the subcommand `sub`?
pub(super) fn engine_call_in_code(code: &str, sub: &str) -> bool {
    let tokens = words_of_code(code);
    (0..tokens.len()).any(|k| {
        super::basename(&tokens[k]).eq_ignore_ascii_case("bf")
            && super::light::as_the_engine_reads(&tokens[k..tokens.len().min(k + 24)])
                .first()
                .is_some_and(|w| w == sub)
    })
}
