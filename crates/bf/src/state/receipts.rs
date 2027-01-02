//! The receipts as they lie in their files, and the seal over what each says.

use super::checks::{ARGV, CHECK_LINE};
use crate::refusal::R;
use crate::store::{s, Project};
use crate::util;
use serde_json::Value;
use std::fs;
use std::path::Path;

#[derive(Clone)]
pub struct Receipt {
    pub v: Value,
    pub seal_ok: bool,
    /// The receipt names no verification: it is one for a duty, or a run of the old flow wrote it. It proves
    /// nothing for a verification.
    pub stale: bool,
}

impl Receipt {
    pub fn id(&self) -> &str {
        s(&self.v, "id")
    }
    pub fn check(&self) -> &str {
        s(&self.v, "check")
    }
    pub fn content(&self) -> &str {
        s(&self.v, "content_hash")
    }
    pub fn is_run(&self) -> bool {
        s(&self.v, "type") == "run"
    }
    /// A sealed receipt of a verification's command that ended with exit 0.
    pub fn passes(&self) -> bool {
        self.is_run() && self.seal_ok && !self.stale && self.v["exit"].as_i64() == Some(0)
    }
}

/// What stands between two fields in the text that is sealed.
pub(crate) const SEPARATOR: char = '\x1f';

/// Whether a field could pass for several in the text that is sealed. The end of the output is no part of it.
fn is_ambiguous(v: &Value) -> bool {
    let fields = v.as_object().into_iter().flatten();
    let mut sealed = fields.filter(|(k, _)| *k != "output_tail");
    sealed.any(|(_, x)| x.as_str().is_some_and(|x| x.contains(SEPARATOR)))
}

fn seal_input(v: &Value) -> String {
    let f = |k: &str| match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    };
    [
        "bf-receipt-v1",
        "id",
        "type",
        "check",
        "unit",
        "command",
        "exit",
        "content_hash",
        "output_hash",
        "file_hash",
        "at",
        "bytes",
        "reason",
        "check_hash",
        "program",
        "sandbox",
    ]
    .iter()
    .map(|k| {
        if *k == "bf-receipt-v1" {
            k.to_string()
        } else {
            format!("{k}={}", f(k))
        }
    })
    .collect::<Vec<_>>()
    .join("\x1f")
        // The screens a design-stage judgment looked at; sealed only when present, so older
        // receipts keep their seals.
        + &match f("screens_hash") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fscreens_hash={h}"),
        }
        // The snapshot and the states a mockup check ran on; sealed only when present.
        + &["snapshot_hash", "states_hash"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A deliberate repeat's attempt number and a judgement are sealed only when present.
        + &match f("attempt") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fattempt={h}"),
        }
        + &match f("judgement") {
            h if h.is_empty() => String::new(),
            h => format!("\x1fjudgement={h}"),
        }
        // A UI/UX journey step (or screen state) receipt seals what it is about and what was seen.
        + &["journey", "step", "step_outcome"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A design review receipt seals the kind of review, the amendment it is for and the hash of
        // the records it judged, each only when present.
        + &["review_kind", "review_amendment", "records_hash", "review_round"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // What makes two runs the same run, and the receipt a counted one stands for.
        + &["repos", "folder", "counted_from", "load", "cores", "folders", "runs"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A verifier's receipt names the intent, the verification and the repository it was made for;
        // sealed only when present, so older receipts keep their seals and a receipt cannot be moved.
        + &["intent", "verification", "repo", "ran_by"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A run in the checkout that the engine made names its commit and what was missing there. No other receipt
        // has a commit.
        + &["commit", "gaps"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // A receipt for a duty names the duty, the line that set it and the checkout it ran in.
        + &["duty", "duty_set", "duty_line", "checkout", "duty_branch"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // The commit that checkout stood on, the files of that commit, and the session of the environment that ran it.
        + &["duty_commit", "duty_commit_files", "ran_in"]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
        // The command word by word, and the line that registered it as a check.
        + &[ARGV, CHECK_LINE]
            .iter()
            .map(|k| match f(k) {
                h if h.is_empty() => String::new(),
                h => format!("\x1f{k}={h}"),
            })
            .collect::<String>()
}

pub fn read_key(p: &Project) -> Option<String> {
    p.read_key()
}

pub fn seal(key: &str, v: &Value) -> String {
    util::sha256_hex(format!("{key}\x1e{}", seal_input(v)).as_bytes())
}

pub fn load_receipts(p: &Project) -> R<Vec<Receipt>> {
    crate::loadstats::bump(crate::loadstats::Kind::ReceiptScans, 1);
    let rd = match fs::read_dir(p.receipts_dir()) {
        Ok(r) => r,
        Err(_) => return Ok(Vec::new()),
    };
    let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    let files = paths.iter().filter_map(|path| read_receipt_file(path));
    Ok(receipts_from(p, files.collect()))
}

/// One receipt file as a value: none when it is no `.toml` file, cannot be read as text, does not parse, or is a copy
/// under another name (a receipt's id is its file name: a copy is not a second receipt). Such a file proves nothing, and
/// `verify::kept` names it.
pub fn read_receipt_file(path: &Path) -> Option<Value> {
    if path.extension().and_then(|e| e.to_str()) != Some("toml") {
        return None;
    }
    crate::loadstats::bump(crate::loadstats::Kind::ReceiptFilesRead, 1);
    let v = toml::from_str::<Value>(&fs::read_to_string(path).ok()?).ok()?;
    let is_own = path.file_stem().and_then(|f| f.to_str()) == v.get("id").and_then(|x| x.as_str());
    is_own.then_some(v)
}

/// Whether a text is the receipt with this id and this machine's key sealed it.
pub fn is_sealed(p: &Project, id: &str, text: &str) -> bool {
    let v = toml::from_str::<Value>(text).ok();
    let v = v.filter(|v| v["id"] == id);
    v.is_some_and(|v| receipts_from(p, vec![v])[0].seal_ok)
}

/// The receipts of receipt files already read, in the order given: each one's seal checked, and whether it
/// was made for a verification.
fn receipts_from(p: &Project, files: Vec<Value>) -> Vec<Receipt> {
    let key = read_key(p);
    files
        .into_iter()
        .map(|v| {
            let want = s(&v, "seal");
            let seal_ok = key
                .as_ref()
                .is_some_and(|k| !want.is_empty() && !is_ambiguous(&v) && seal(k, &v) == want);
            let stale = s(&v, "verification").is_empty();
            Receipt { v, seal_ok, stale }
        })
        .collect()
}
