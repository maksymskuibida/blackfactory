//! What is said before a tool call. Two notices, neither of which ever blocks: before a session on another
//! machine is started while the remote lacks something of this one, and before the first `bf sync` that
//! pushes the factory's state to a remote. Which tool calls and command lines start a session elsewhere is
//! data of the harness's adapter file.

use super::{compare, Factory, Upstream};
use crate::adapter::DATA;
use crate::around::hooktable::{command_words, words_fit};
use crate::base::args::Args;
use crate::refusal::R;
use crate::shellparse;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The file of the state folder that holds the remotes this machine has pushed to.
const PUSHED: &str = "sync-remotes.json";

fn command_of(input: &Value) -> &str {
    input.get("command").and_then(Value::as_str).unwrap_or("")
}

/// Whether a tool call starts a session on another machine.
pub fn starts_session(tool: &str, input: &Value) -> bool {
    let by_tool = DATA.remote_session_tools.iter().any(|r| {
        if r.tool != tool {
            return false;
        }
        if r.field.is_empty() {
            return true;
        }
        let given = input.get(r.field).and_then(Value::as_str).unwrap_or("");
        match r.values {
            [] => !given.is_empty(),
            values => values.contains(&given),
        }
    });
    if by_tool {
        return true;
    }
    let line = command_of(input);
    if line.is_empty() {
        return false;
    }
    shellparse::commands(line).iter().any(|c| {
        DATA.remote_session_commands
            .iter()
            .any(|p| words_fit(p, &c.words))
    })
}

/// The call of a sync that pushes in a command line, read as the engine itself reads its words.
fn sync_call(line: &str) -> Option<Args> {
    shellparse::commands(line).iter().find_map(|c| {
        let w = command_words(&c.words);
        let (program, words) = w.split_first()?;
        let args = Args::parse(words);
        let syncs = program == "bf" && args.pos.first().map(String::as_str) == Some("sync");
        (syncs && !asks_to_look(&args)).then_some(args)
    })
}

/// Whether a sync is asked to look only. A word after `--check` is taken for its value: it still asks for that.
pub fn asks_to_look(args: &Args) -> bool {
    args.bools.contains("check") || args.flags.contains_key("check")
}

/// Whether a command line runs a sync that pushes.
pub fn runs_sync(line: &str) -> bool {
    sync_call(line).is_some()
}

/// The cheap test before the project is opened: could this call call for one of the two notices.
pub fn could_apply(tool: &str, input: &Value) -> bool {
    starts_session(tool, input) || runs_sync(command_of(input))
}

fn pushed_file(p: &Project) -> PathBuf {
    p.state_dir().join(PUSHED)
}

fn pushed(p: &Project) -> Vec<String> {
    fs::read_to_string(pushed_file(p))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| serde_json::from_value(v["pushed"].clone()).ok())
        .unwrap_or_default()
}

/// Whether this machine has pushed the factory's state to the remote at `url`.
pub fn pushed_before(p: &Project, url: &str) -> bool {
    pushed(p).contains(&util::sha256_hex(url.as_bytes()))
}

/// Whether the leak notice is of no use for the remote at `url`: this machine pushed there before, or the remote's
/// state branch already holds a log of this project, as on a machine whose state folder was built anew.
pub fn told_before(f: &Factory, up: &Upstream, url: &str) -> R<bool> {
    Ok(pushed_before(f.p, url) || (rebuilt(f.p) && holds_a_log(f, up)?))
}

/// Whether this machine's state folder may be younger than its work: the key comes from the environment, or the folder
/// was built anew from the logs.
fn rebuilt(p: &Project) -> bool {
    matches!(
        crate::key::find(&p.state_dir(), &p.root),
        crate::key::Found::Environment(_)
    ) || crate::events::hooklog::is_rebuilt(p)
}

/// Whether the remote's state branch holds the workspace log of this project, as of the last fetch.
fn holds_a_log(f: &Factory, up: &Upstream) -> R<bool> {
    let log = layout::workspace_log(&f.p.root);
    let Ok(rel) = log.strip_prefix(&f.p.root) else {
        return Ok(false);
    };
    let path = format!("{}{}", f.prefix, rel.to_string_lossy());
    Ok(f.blob(&up.tracking, &path)?.is_some_and(|t| !t.is_empty()))
}

/// Remember that this machine has pushed to `url`, and so that the leak notice was shown for it. The
/// address is kept as a hash.
pub fn remember_push(p: &Project, url: &str) -> R<()> {
    let mut list = pushed(p);
    list.push(util::sha256_hex(url.as_bytes()));
    fs::create_dir_all(p.state_dir())?;
    let text = json!({"pushed": list}).to_string();
    util::atomic_write(&pushed_file(p), text.as_bytes())?;
    Ok(())
}

/// The address a remote is pushed to.
pub(super) fn push_url(f: &Factory, remote: &str) -> R<String> {
    f.must(&["remote", "get-url", "--push", remote])
}

/// What to say with a tool call.
#[derive(Default)]
pub struct Said {
    /// The remote lacks some of the factory's own files of this machine.
    pub unsent: Option<String>,
    /// The hash of the remote's address, and what its first push gives away.
    pub leak: Option<(String, String)>,
}

fn leak(p: &Project) -> R<Option<(String, String)>> {
    let Some(f) = Factory::open(p)? else {
        return Ok(None);
    };
    let Some(behind) = compare::compare(p)? else {
        return Ok(None);
    };
    let url = push_url(&f, &behind.remote)?;
    let told = match &behind.upstream {
        Some(up) => told_before(&f, up, &url)?,
        None => pushed_before(p, &url),
    };
    Ok((!told).then(|| {
        (
            util::sha256_hex(url.as_bytes()),
            t("sync.notice.leak", &[("remote", &behind.remote)]),
        )
    }))
}

fn unsent(p: &Project) -> R<Option<String>> {
    Ok(compare::compare(p)?
        .filter(|b| !b.files().is_empty())
        .map(|b| t("sync.notice.unsent", &[("n", &b.files().len().to_string())])))
}

/// What to say with this tool call, made in the folder `dir`. A failure to find out is silence.
pub fn for_call(p: &Project, dir: &Path, tool: &str, input: &Value) -> Said {
    let mut out = Said::default();
    if starts_session(tool, input) {
        out.unsent = unsent(p).ok().flatten();
    }
    if let Some(call) = sync_call(command_of(input)) {
        // `-C` names another folder, which may hold another project.
        out.leak = match call.flags.get("C") {
            Some(at) => Project::discover_workspace(&dir.join(at)).and_then(|p| leak(&p)),
            None => leak(p),
        }
        .ok()
        .flatten();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_adapter_file_says_which_calls_start_a_session_elsewhere() {
        let s = |tool: &str, input: Value| starts_session(tool, &input);
        let start = "mcp__ccd_session__start_session";
        assert!(s(start, json!({"target": "cloud"})));
        assert!(s(start, json!({"target": "ssh", "host": "box"})));
        assert!(!s(start, json!({"target": "local"})));
        assert!(!s(start, json!({"title": "x"})));
        assert!(s("mcp__ccd_session__move_to_cloud", json!({})));
        assert!(s("Bash", json!({"command": "claude --remote 'fix it'"})));
        assert!(s(
            "Bash",
            json!({"command": "cd x && ssh box claude -p hi"})
        ));
        assert!(!s("Bash", json!({"command": "claude -p hi"})));
        assert!(!s("Read", json!({"file_path": "a"})));
    }

    #[test]
    fn a_sync_that_pushes_is_told_apart_from_a_check() {
        assert!(runs_sync("bf sync"));
        assert!(runs_sync("cd /x && /usr/local/bin/bf sync --json"));
        assert!(runs_sync("bf --root /x sync"));
        assert!(runs_sync("bf -C /x --json sync --waiting"));
        assert!(!runs_sync("bf --root /x sync --check"));
        assert!(!runs_sync("bf --root sync status"));
        assert!(!runs_sync("bf sync --check"));
        assert!(!runs_sync("bf status"));
        assert!(!runs_sync("echo bf sync"));
    }
}
