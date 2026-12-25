//! The files of lines without a seal: `from/<who>.<machine>.jsonl` in the intent's folder, one JSON object a
//! line. These lines are no events. The deciding function never sees them: every machine adds them to the open
//! list and to the cleanup list after that function ran (`standing::own`).

use crate::refusal::R;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// The format version of a line. A line of another version is skipped, and the list says so.
const VERSION: u64 = 1;

/// The start of the id of everything a line without a seal adds.
pub const PREFIX: &str = crate::state::flow::UNSEALED;

pub const DECISION: &str = "decision.added";

/// One line of an own file.
#[derive(Clone, Debug)]
pub struct Line {
    /// Made from the file and the line's own text, so a line that is edited counts as a new one.
    pub id: String,
    pub act: String,
    pub who: String,
    pub machine: String,
    pub data: Value,
}

impl Line {
    pub(crate) fn text(&self, key: &str) -> String {
        self.data
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }
}

/// Every line of every own file, in the order of file name and line, and what was left out.
#[derive(Clone, Debug, Default)]
pub struct Lines {
    pub lines: Vec<Line>,
    /// How many lines have a format version this engine does not read.
    pub skipped: usize,
    /// The names of the files that hold something no engine can read.
    pub damaged: Vec<String>,
}

impl Lines {
    /// The sentences on what was left out: none when every line was read.
    pub fn left_out(&self) -> Vec<String> {
        left_out(self.skipped, &self.damaged)
    }
}

/// The folder of the own files of the intent in hand. A session that works on no intent writes beside the
/// project's own files.
fn folder(p: &Project) -> PathBuf {
    match p.layout.has_intent() {
        true => p.layout.intent_git().join("from"),
        false => p.layout.workspace_git().join("from"),
    }
}

/// Only letters, digits, dots, hyphens and underscores; anything else is a hyphen.
pub(crate) fn plain(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '-'
            }
        })
        .collect();
    if s.is_empty() {
        NOBODY.into()
    } else {
        s
    }
}

/// The identity of everybody whose session the engine does not know.
pub(crate) const NOBODY: &str = "unknown";

/// Whether two lines have one speaker, each given as its identity and its machine. A name that stands for everybody
/// the engine does not know is one speaker only on one machine.
pub fn same_speaker(a: (&str, &str), b: (&str, &str)) -> bool {
    a.0 == b.0 && (a.0 != NOBODY || a.1 == b.1)
}

/// The identity of the session or agent that speaks, as the engine names it elsewhere.
pub fn identity(session: Option<&str>) -> String {
    let named = session
        .map(str::to_string)
        .or_else(|| std::env::var("CLAUDE_CODE_SESSION_ID").ok())
        .or_else(|| std::env::var("CLAUDE_SESSION_ID").ok())
        .unwrap_or_default();
    plain(&named)
}

/// The random id this machine keeps in the project's local folder, so two clones never write one file.
pub fn machine(p: &Project) -> R<String> {
    let dir = crate::store::layout::workspace_bf(&p.root);
    let file = dir.join("machine-id");
    if let Ok(s) = fs::read_to_string(&file) {
        if !s.trim().is_empty() {
            return Ok(plain(s.trim()));
        }
    }
    fs::create_dir_all(&dir)?;
    let id = util::random_hex(4)?;
    fs::write(&file, format!("{id}\n"))?;
    Ok(id)
}

fn id_of(file: &str, line: &str) -> String {
    let hash = util::sha256_hex(format!("{file}\n{line}").as_bytes());
    format!("{PREFIX}{}", &hash[..8])
}

/// Add a line to this session's own file and return its id.
pub fn write(p: &Project, who: &str, act: &str, data: Value) -> R<String> {
    let machine = machine(p)?;
    let name = format!("{who}.{machine}.jsonl");
    let line = serde_json::to_string(&json!({
        "v": VERSION,
        "act": act,
        "at": util::now(),
        "who": who,
        "machine": machine,
        "data": data,
    }))?;
    let dir = folder(p);
    fs::create_dir_all(&dir)?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(&name))?;
    writeln!(f, "{line}")?;
    Ok(id_of(&name, &line))
}

/// Read every own file of the intent in hand.
pub fn read(p: &Project) -> Lines {
    read_in(&folder(p))
}

/// The lines of every own file of the project, whichever intent it lies with.
pub fn read_all(p: &Project) -> Vec<Line> {
    let mut folders = BTreeSet::from([p.layout.workspace_git().join("from")]);
    for (space, intent) in crate::store::layout::intents_of(&p.root) {
        if let Ok(l) = p.layout.with_intent(&space, &intent) {
            folders.insert(l.intent_git().join("from"));
        }
    }
    folders.iter().flat_map(|f| read_in(f).lines).collect()
}

fn read_in(folder: &std::path::Path) -> Lines {
    let mut out = Lines::default();
    let Ok(dir) = fs::read_dir(folder) else {
        return out;
    };
    let mut files: Vec<PathBuf> = dir
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "jsonl"))
        .collect();
    files.sort();
    for file in files {
        let name = file
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let bytes = fs::read(&file);
        // One bad byte costs the line it stands in at most, and the file is named.
        let text = String::from_utf8_lossy(bytes.as_deref().unwrap_or_default());
        let mut damaged = bytes.is_err() || matches!(text, std::borrow::Cow::Owned(_));
        for raw in text.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(parsed) = serde_json::from_str::<Value>(raw) else {
                damaged = true;
                continue;
            };
            if parsed["v"].as_u64() != Some(VERSION) {
                out.skipped += 1;
                continue;
            }
            let s = |k: &str| parsed[k].as_str().unwrap_or("").to_string();
            out.lines.push(Line {
                id: id_of(&name, raw),
                act: s("act"),
                who: s("who"),
                machine: s("machine"),
                data: parsed["data"].clone(),
            });
        }
        if damaged {
            out.damaged.push(name);
        }
    }
    out
}

pub(crate) fn left_out(skipped: usize, damaged: &[String]) -> Vec<String> {
    let n = skipped.to_string();
    let version = (skipped > 0).then(|| t("reader.unsealed.skipped", &[("n", &n)]));
    let files = damaged.join(", ");
    let bad = (!damaged.is_empty()).then(|| t("reader.unsealed.damaged", &[("files", &files)]));
    version.into_iter().chain(bad).collect()
}
