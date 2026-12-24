//! Receipts. The engine runs a check's command itself and seals the result.
//!
//! A receipt is sealed with a key kept in the project's state folder, outside the project tree,
//! which is never committed and which the guard keeps agents away from. The seal covers every field that
//! matters, including the content hash the command ran on. A receipt written by
//! hand has no valid seal and is ignored everywhere.

pub mod free;

use crate::refusal::{err, refuse, R};
use crate::store::{s, Project};
use crate::strings;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};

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
const SEPARATOR: char = '\x1f';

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
        // The snapshot and the states a mockup check ran on; sealed only when present (R-25).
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
        // R-32: what makes two runs the same run, and the receipt a counted one stands for.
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
    let mut files = Vec::new();
    for path in paths {
        if let Some(v) = read_receipt_file(&path)? {
            files.push(v);
        }
    }
    Ok(receipts_from(p, files))
}

/// One receipt file as a value: none when it is no `.toml` file, does not parse, or is a copy under
/// another name (a receipt's id is its file name: a copy is not a second receipt).
pub fn read_receipt_file(path: &Path) -> R<Option<Value>> {
    if path.extension().and_then(|e| e.to_str()) != Some("toml") {
        return Ok(None);
    }
    crate::loadstats::bump(crate::loadstats::Kind::ReceiptFilesRead, 1);
    let text = fs::read_to_string(path)?;
    let Ok(v) = toml::from_str::<Value>(&text) else {
        return Ok(None);
    };
    if path.file_stem().and_then(|f| f.to_str()) != v.get("id").and_then(|x| x.as_str()) {
        return Ok(None);
    }
    Ok(Some(v))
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

/// The start of the name of a receipt written here. Two machines may each write receipts before they hear of each
/// other, so a machine that has the key from its environment puts its own id into the name.
fn receipt_stem(p: &Project) -> R<String> {
    Ok(match crate::key::find(&p.state_dir(), &p.root) {
        crate::key::Found::Environment(_) => format!("rc-{}-", crate::reader::own::machine(p)?),
        _ => "rc-".to_string(),
    })
}

fn next_receipt_id(p: &Project, stem: &str) -> String {
    let mut max = 0u32;
    if let Ok(rd) = fs::read_dir(p.receipts_dir()) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(num) = n
                .strip_prefix(stem)
                .and_then(|r| r.split('.').next())
                .and_then(|r| r.parse::<u32>().ok())
            {
                max = max.max(num);
            }
        }
    }
    format!("{stem}{:05}", max + 1)
}

pub fn write_receipt(p: &Project, mut v: Value) -> R<Value> {
    let key = read_key(p).ok_or_else(|| crate::reader::no_write(p))?;
    fs::create_dir_all(p.receipts_dir())?;
    let stem = receipt_stem(p)?;
    loop {
        let id = next_receipt_id(p, &stem);
        v["id"] = json!(id);
        let sl = seal(&key, &v);
        v["seal"] = json!(sl);
        let path = p.receipts_dir().join(format!("{id}.toml"));
        let text = toml::to_string_pretty(&crate::store::strip_nulls(v.clone()))?;
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes())?;
                drop(f);
                return Ok(v);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
}

/// The first word of a command that is a shell operator or redirection (`&&`, `||`, `;`, `|`, `&`, `>`,
/// `>>`, `<`, `<<`, `2>`, `2>&1`, `&>`, `>|`, a word that ends in `;` or begins with `|`, `<` or `>`).
/// A command written as one string (`one_string`) is split on spaces, so a quote, a backtick, a backslash
/// or `$(` in it would reach the program as it is: such a word is found too. The list form keeps an
/// argument with a space.
pub fn shell_operator_word(words: &[String], one_string: bool) -> Option<String> {
    const OPS: [&str; 13] = [
        "&&", "||", ";", "|", "&", ">", ">>", "<", "<<", "2>", "2>&1", "&>", ">|",
    ];
    words
        .iter()
        .find(|w| {
            OPS.contains(&w.as_str())
                || w.ends_with(';')
                || w.starts_with(['|', '<', '>'])
                || (one_string
                    && (w.contains(['\'', '"', '`', '\\', '&', '|', ';', '<', '>'])
                        || w.contains("$(")))
        })
        .cloned()
}

/// The one-minute load average and the number of cores. A test build reads the load from
/// `BF_TEST_LOAD` when it is set (C-3).
pub(crate) fn machine_load() -> (f64, u64) {
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as u64)
        .unwrap_or(1);
    #[cfg(feature = "test_seam")]
    if let Some(l) = std::env::var("BF_TEST_LOAD")
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
    {
        return (l, cores);
    }
    let mut avg = [0f64; 1];
    // SAFETY: the call writes at most one value into the array it is given.
    let n = unsafe { libc::getloadavg(avg.as_mut_ptr(), 1) };
    (if n >= 1 { avg[0] } else { 0.0 }, cores)
}

/// The sandbox's name in a run key and a receipt.
fn sandbox_name(sandboxed: bool) -> &'static str {
    if sandboxed {
        "sandbox-exec"
    } else {
        "none"
    }
}

/// The failing tests in the whole output of a run, each with the first lines of its own output. Reads
/// the output of `cargo nextest`, `cargo test`, XCTest and Swift Testing (see `failing`).
pub fn failing_tests(output: &str) -> Vec<(String, String)> {
    crate::failing::failing_tests(output)
}

/// How many whole-output files of failed runs stay in the receipts folder.
const KEPT_OUTPUTS: usize = 40;

/// The whole outputs are local files, not part of a commit: the folder ignores them.
fn write_output_ignore(p: &Project) {
    let ignore = p.receipts_dir().join(".gitignore");
    if !ignore.exists() {
        let _ = fs::write(&ignore, "output-*.txt\n.output-*.txt\n");
    }
}

/// Only the newest whole outputs stay.
fn keep_outputs_bounded(p: &Project) {
    let dir = p.receipts_dir();
    write_output_ignore(p);
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("output-") && n.ends_with(".txt")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort();
    let extra = files.len().saturating_sub(KEPT_OUTPUTS);
    for (_, f) in files.into_iter().take(extra) {
        let _ = fs::remove_file(f);
    }
}

/// Run a command with stdout and stderr merged. Keep a bounded tail and hash all of it.
pub(crate) fn shell_quote(a: &str) -> String {
    format!("'{}'", a.replace('\'', "'\\''"))
}

/// The environment a check runs in: nothing of the caller's except a short list, and the PATH from the
/// policy. A caller cannot put a fake `sh` or `cargo` first on the path, or point git elsewhere.
pub const CHECK_ENV: &[&str] = &[
    "USER",
    "LOGNAME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TMPDIR",
    "TZ",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CARGO_BUILD_JOBS",
];
pub const CHECK_SHELL: &str = "/bin/sh";

/// A name a check never gets from the caller or the policy's `env` list: a compile cache wrapper or an
/// sccache setting (R-76). The engine sets the two wrapper variables itself.
pub(crate) fn wrapper_name(k: &str) -> bool {
    matches!(
        k,
        "CARGO_BUILD_RUSTC_WRAPPER"
            | "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER"
            | "RUSTC_WRAPPER"
            | "RUSTC_WORKSPACE_WRAPPER"
    ) || k.starts_with("SCCACHE_")
}

/// The check profile of a command in `dir`, with the network as the policy says or denied.
fn base_profile(p: &Project, dir: &Path, network: bool) -> String {
    let repo_paths = p
        .repos
        .iter()
        .map(|r| r.path.to_string_lossy().to_string())
        .collect::<Vec<_>>();
    let mut profile = crate::sandbox::check_profile(
        &p.state_dir_resolved(),
        &p.root.to_string_lossy(),
        &dir.to_string_lossy(),
        network,
        &p.transcript_root(),
        &repo_paths,
    );
    if crate::sandbox::is_review_copy(&p.work_dir(), &crate::store::layout::as_in_main(dir)) {
        profile = crate::sandbox::review_profile(&profile, &repo_paths);
    }
    profile
}

/// Keep at most the last `keep` bytes of `tail`, cut on a character boundary: a character that the cut
/// would split is dropped whole, so the kept text never starts inside a multi-byte character.
pub(crate) fn keep_last_bytes(tail: &mut Vec<u8>, keep: usize) {
    if tail.len() <= keep {
        return;
    }
    let mut cut = tail.len() - keep;
    // A continuation byte (10xxxxxx) belongs to a character that began before the cut.
    // A character has at most three continuation bytes; more means the output is not text, so skip no more.
    let limit = (cut + 3).min(tail.len());
    while cut < limit && (tail[cut] & 0xC0) == 0x80 {
        cut += 1;
    }
    tail.drain(..cut);
}

/// Run one command as a check: its exit code, the end of its output, the hash and length of the whole
/// output, and whether it ran under the sandbox. The whole output goes to `keep` when it is given.
pub(crate) fn exec_capture(
    p: &Project,
    dir: &Path,
    argv: &[String],
    tail_bytes: usize,
    keep: Option<&Path>,
) -> R<(i64, String, String, u64, bool)> {
    let mut keep_file = match keep {
        Some(k) => Some(fs::File::create(k)?),
        None => None,
    };
    let (mut reader, writer) = std::io::pipe().map_err(|e| {
        err(strings::t(
            "sweep_core.evidence.exec_capture_cache.5",
            &[("e", &e.to_string())],
        ))
    })?;
    let w2 = writer.try_clone().map_err(|e| {
        err(strings::t(
            "sweep_core.evidence.exec_capture_cache.5",
            &[("e", &e.to_string())],
        ))
    })?;
    let path = if p.policy.exec.path.is_empty() {
        "/usr/bin:/bin:/usr/sbin:/sbin".to_string()
    } else {
        p.policy.exec.path.clone()
    };
    let line = argv
        .iter()
        .map(|a| shell_quote(a))
        .collect::<Vec<_>>()
        .join(" ");
    // Under the sandbox where there is one. The profile is a deny list: it keeps the check out of the
    // state folder and the network, and it does not confine writes to the working copy.
    let sandboxed = p.policy.exec.sandbox && crate::sandbox::available();
    let mut cmd = if sandboxed {
        let profile = base_profile(p, dir, p.policy.exec.network);
        crate::sandbox::command(&profile, CHECK_SHELL)
    } else {
        Command::new(CHECK_SHELL)
    };
    cmd.arg("-c")
        .arg(&line)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(w2)
        .stderr(writer)
        .env_clear()
        .env("PATH", &path)
        .env("BF_EVIDENCE", "1");
    for k in CHECK_ENV
        .iter()
        .copied()
        .chain(p.policy.exec.env.iter().map(|s| s.as_str()))
    {
        if wrapper_name(k) {
            continue;
        }
        if let Some(v) = std::env::var_os(k) {
            cmd.env(k, v);
        }
    }
    // R-76: no caller's wrapper and no cargo config bring a compile cache into a run; both wrapper
    // variables are empty, which makes cargo ignore a wrapper that a `.cargo/config.toml` names.
    cmd.env("RUSTC_WRAPPER", "")
        .env("RUSTC_WORKSPACE_WRAPPER", "");
    // After the loop, so whatever the policy lists, the account's home is what the check sees.
    crate::session::home::set_env(&mut cmd);
    // Also when the policy lists the variable.
    crate::key::hide(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| {
        refuse(
            strings::t(
                "sweep_core.evidence.exec_capture_cache.1",
                &[("v1", &argv.join(" ").to_string())],
            ),
            strings::t(
                "sweep_core.evidence.exec_capture_cache.2",
                &[("e", &e.to_string())],
            ),
            &[&strings::t("sweep_core.evidence.exec_capture_cache.3", &[])],
            strings::t("sweep_core.evidence.exec_capture_cache.4", &[]),
        )
    })?;
    drop(cmd);
    let mut hasher = sha2::Sha256::default();
    use sha2::Digest;
    let mut tail: Vec<u8> = Vec::new();
    let mut buf = [0u8; 32_768];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        if let Some(f) = keep_file.as_mut() {
            use std::io::Write;
            f.write_all(&buf[..n])?;
        }
        total += n as u64;
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > tail_bytes * 2 {
            keep_last_bytes(&mut tail, tail_bytes);
        }
    }
    let status = child.wait()?;
    keep_last_bytes(&mut tail, tail_bytes);
    let exit = status.code().map(|c| c as i64).unwrap_or(-1);
    Ok((
        exit,
        String::from_utf8_lossy(&tail).to_string(),
        util::hex(&hasher.finalize()),
        total,
        sandboxed,
    ))
}

/// What is worth knowing about the folders on the check PATH, for `bf doctor`: ones inside the project
/// and ones in the user's home folder. Information only; nothing is refused for it.
pub fn path_notes(p: &Project) -> Vec<String> {
    let root = p.root.clone();
    let mut out = Vec::new();
    for dir in p.policy.exec.path.split(':').filter(|d| !d.is_empty()) {
        let Ok(canon) = fs::canonicalize(dir) else {
            continue;
        };
        if canon.starts_with(&root) {
            out.push(strings::t(
                "sweep_core.evidence.path_notes.1",
                &[("dir", dir)],
            ));
            continue;
        }
        let standard = ["/bin", "/usr/bin", "/sbin", "/usr/sbin"];
        if standard.iter().any(|s| canon == Path::new(s)) {
            continue;
        }
        let home = crate::session::home::account_home()
            .map(|h| h.to_string_lossy().to_string())
            .unwrap_or_default();
        if !home.is_empty() && canon.starts_with(&home) {
            out.push(strings::t(
                "sweep_core.evidence.path_notes.2",
                &[("dir", dir)],
            ));
        }
    }
    out
}

#[cfg(test)]
mod output_tests {
    use super::keep_last_bytes;

    #[test]
    fn an_output_tail_is_cut_on_a_character_boundary() {
        // Two-, three- and four-byte characters, cut at every offset.
        let text = "aé€😀b".as_bytes().to_vec();
        for keep in 0..=text.len() + 1 {
            let mut t = text.clone();
            keep_last_bytes(&mut t, keep);
            assert!(t.len() <= keep, "keep {keep}");
            let s = String::from_utf8(t).expect("valid text");
            assert!(!s.contains('\u{FFFD}'));
            assert!("aé€😀b".ends_with(&s));
        }
        // Bytes that are not text lose at most three bytes at the cut.
        let mut t = vec![0x80u8; 10];
        keep_last_bytes(&mut t, 5);
        assert_eq!(t.len(), 2);
        let mut t = "€€€".as_bytes().to_vec();
        keep_last_bytes(&mut t, 4);
        assert_eq!(String::from_utf8(t).unwrap(), "€");
    }
}
