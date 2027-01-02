//! The arguments of a command as they were typed, and the small helpers that every reader of them needs.

use super::context::Ctx;
use crate::refusal::R;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::PathBuf;

const VALUE_FLAGS: &[&str] = &[
    "file",
    "dir",
    "kind",
    "unit",
    "check",
    "note",
    "findings",
    "tail",
    "name",
    "branch",
    "public",
    "why",
    "key",
    "scope",
    "solved",
    "state-branch",
    "on-remote",
    "send",
    "let-go",
    "quote",
    "for",
    "token",
    "fix-quote",
    "root",
    "space",
    "intent",
    "C",
    "put-back",
    "repo",
    "to",
    "records",
    "part",
    "tool",
    "match",
    "reminder",
    "notice",
    "engine",
    "command",
    "end",
    "refuse",
    "path",
    "gate",
    "change",
    "keep",
    "redo",
    "except",
    "decline",
    "undo",
    "redo-cost",
    "what",
    "who",
    "rule",
    "proposal",
    "level",
    "remove",
    "text",
    "new",
    "minutes",
    "slow-after",
    "wake",
    "every",
    "job",
    "proof",
    "reason",
    "state",
    "saw",
    "did",
    "built",
    "build",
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
    pub ctx: Option<Ctx>,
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
                    // `--judge` is a switch of the judge's findings turn when a flag follows it, `--note` one of
                    // `bf decision add` and `--check` one of `bf sync`.
                    && !(matches!(f, "judge" | "note" | "check") && raw[i + 1].starts_with("--"))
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
    pub(crate) fn has(&self, k: &str) -> bool {
        self.bools.contains(k)
    }
    /// Whether the call asks for help: the engine prints it and runs nothing. The guard reads a call by the same rule.
    pub(crate) fn asks_for_help(&self) -> bool {
        self.has("help") || self.pos.iter().any(|x| x == "-h")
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

pub(crate) fn read_stdin() -> String {
    let mut s = String::new();
    let _ = std::io::stdin().read_to_string(&mut s);
    s
}

pub(crate) fn start_dir(args: &Args) -> PathBuf {
    args.flag("C")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}

pub(crate) fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}
