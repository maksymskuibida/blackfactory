//! What is said before a tool call. Two notices, neither of which ever blocks: before a session on another
//! machine is started while the remote lacks something of this one, and before the first `bf sync` that
//! pushes the factory's state to a remote. Which tool calls and command lines start a session elsewhere is
//! data of the harness's adapter file.

use super::{compare, Factory, Upstream};
use crate::adapter::DATA;
use crate::around::hooktable::{command_words, words_fit};
use crate::base::args::Args;
use crate::refusal::R;
use crate::shell;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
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
    shell::commands(line).iter().any(|c| {
        DATA.remote_session_commands
            .iter()
            .any(|p| words_fit(p, &c.words))
    })
}

/// The call of a sync that pushes in a command line, read as the engine itself reads its words.
fn sync_call(line: &str) -> Option<Args> {
    shell::commands(line).iter().find_map(|c| {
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

/// What this machine knows of the remotes, each by the hash of its address.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    pushed: BTreeSet<String>,
    /// What the human said and what went, for each address.
    places: BTreeMap<String, Place>,
    /// Each no, by the hash of the place and not of its address: another way to write that takes none back.
    noes: BTreeMap<String, No>,
    /// The branches that somebody named for the state. They may carry the code of a session, so no sync sends a product file
    /// on one.
    picked: BTreeSet<String>,
}

/// An address. A yes and a push count for the branch that they were about, and for no other one there.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Place {
    /// The hash of the place that this is an address of.
    of: String,
    yes: BTreeSet<String>,
    went: BTreeSet<String>,
    /// The questions that were put, by their branch.
    asked: BTreeMap<String, Asked>,
}

/// What the human refused at one place.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct No {
    /// The whole place. From then on nothing goes there but to a branch with a yes from after it, whatever lies there. Only a
    /// sync that names a branch asks once more, about that one.
    whole: bool,
    /// These branches.
    on: BTreeSet<String>,
}

/// A question that was put about one branch of an address.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    pub at: String,
    /// How many lines each log had then: words from before it answer something else.
    logs: BTreeMap<String, u64>,
    /// A sync takes this branch only when `--state-branch` names it.
    pub by_name: bool,
    /// The state lies on another branch of the address, so a no is about this branch alone.
    pub moves: bool,
    /// The human said yes or no to it.
    pub is_answered: bool,
}

impl Asked {
    /// Put the question to the time of now.
    fn now(&mut self, p: &Project) {
        self.at = util::rfc3339(util::now_secs());
        self.logs = super::once::lengths(p);
    }

    /// Whether the message at line `turn` of `log` came after the question.
    pub fn is_before(&self, log: &str, turn: u64) -> bool {
        turn > self.logs.get(log).copied().unwrap_or(0)
    }
}

impl Known {
    fn read(p: &Project) -> Known {
        let text = fs::read_to_string(pushed_file(p)).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn at(&mut self, p: &Project, url: &str) -> &mut Place {
        let place = self.places.entry(hash_of(url)).or_default();
        place.of = hash_of(&plain_place(p, url));
        place
    }

    fn no(&self, p: &Project, url: &str) -> Option<&No> {
        self.noes.get(&hash_of(&plain_place(p, url)))
    }

    fn write(&self, p: &Project) -> R<()> {
        fs::create_dir_all(p.state_dir())?;
        let text = serde_json::to_string(self)?;
        util::atomic_write(&pushed_file(p), text.as_bytes())?;
        Ok(())
    }
}

fn hash_of(url: &str) -> String {
    util::sha256_hex(url.as_bytes())
}

/// Whether this machine has pushed the factory's state to the remote at `url`.
pub fn pushed_before(p: &Project, url: &str) -> bool {
    Known::read(p).pushed.contains(&hash_of(url))
}

fn place<T>(p: &Project, url: &str, read: impl Fn(&Place) -> T) -> Option<T> {
    Known::read(p).places.get(&hash_of(url)).map(read)
}

/// Change what is known of an address.
fn change(p: &Project, url: &str, how: impl FnOnce(&mut Place)) -> R<()> {
    let mut known = Known::read(p);
    how(known.at(p, url));
    known.write(p)
}

/// Whether a push may go to a branch of the address without a question: the human said yes to it, or this machine pushed the
/// state there before.
pub(super) fn may_push(p: &Project, url: &str, branch: &str) -> bool {
    let has = |of: &Place| of.yes.contains(branch) || of.went.contains(branch);
    place(p, url, has) == Some(true)
}

/// Whether this machine pushed the state to this branch of the address.
pub(super) fn has_gone(p: &Project, url: &str, branch: &str) -> bool {
    place(p, url, |of| of.went.contains(branch)) == Some(true)
}

/// Whether a `bf` before 0.1.5 pushed the state to this address. It kept no branch.
pub(super) fn is_of_old(p: &Project, url: &str) -> bool {
    let is_blank = place(p, url, |of| of.went.is_empty()) != Some(false);
    pushed_before(p, url) && is_blank
}

/// The place that an address leads to, without the way and the name by which git goes there: the host and the path, or a
/// folder of this machine.
fn plain_place(p: &Project, url: &str) -> String {
    plain_of(url, || Factory::open(p).ok().flatten().map(|f| f.top))
}

/// A folder without the links on its way. git also finds one that is written without its `.git`, and one that is away now
/// keeps the name that it has when it is back.
fn real_folder(path: &str) -> PathBuf {
    let path = path.trim_end_matches('/');
    let found = fs::canonicalize(path).or_else(|_| fs::canonicalize(format!("{path}.git")));
    if let Ok(found) = found {
        return found;
    }
    let path = Path::new(path);
    let mut above = path.ancestors().skip(1);
    let real = above.find_map(|dir| {
        let rest = path.strip_prefix(dir).ok()?;
        Some(fs::canonicalize(dir).ok()?.join(rest))
    });
    real.unwrap_or_else(|| path.to_path_buf())
}

/// The same. git reads a folder that is not written from the root against the top of the repository.
fn plain_of(url: &str, top: impl Fn() -> Option<PathBuf>) -> String {
    let plain = match url.split_once("://") {
        Some((_, rest)) => rest.to_string(),
        // The short form of ssh has a colon behind the host.
        None => match url.split_once(':') {
            Some((host, path)) if !host.contains('/') => format!("{host}/{path}"),
            _ => match url.starts_with('/') {
                true => url.to_string(),
                false => match top() {
                    Some(top) => top.join(url).to_string_lossy().into_owned(),
                    None => url.to_string(),
                },
            },
        },
    };
    let (host, path) = plain.split_once('/').unwrap_or((&plain, ""));
    let bare = |path: &str| {
        let path = path.trim_matches('/').trim_end_matches(".git");
        path.trim_end_matches('/').to_string()
    };
    if host.is_empty() {
        return format!("/{}", bare(&real_folder(&plain).to_string_lossy()));
    }
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let host = host.split_once(':').map_or(host, |(host, _)| host);
    let path = path.split_once('?').map_or(path, |(path, _)| path);
    format!("{host}/{}", bare(path)).to_lowercase()
}

/// Whether a push to a remote reaches the place that a fetch asks. Else a branch that a sync makes is never seen again.
pub(super) fn is_seen_again(f: &Factory, remote: &str) -> R<bool> {
    let push = push_urls(f, remote)?;
    let fetched = fetch_urls(f, remote)?;
    let is_reached = |url: &String| {
        push.iter()
            .any(|to| plain_place(f.p, to) == plain_place(f.p, url))
    };
    Ok(fetched.iter().all(is_reached))
}

/// Whether the human said no to the whole address.
pub(super) fn said_no(p: &Project, url: &str) -> bool {
    Known::read(p).no(p, url).is_some_and(|no| no.whole)
}

/// Whether the human said no to this branch of the address.
pub(super) fn said_no_on(p: &Project, url: &str, branch: &str) -> bool {
    let known = Known::read(p);
    known.no(p, url).is_some_and(|no| no.on.contains(branch))
}

/// Whether the human said yes to any branch of the address.
pub fn is_agreed(p: &Project, url: &str) -> bool {
    place(p, url, |of| !of.yes.is_empty()) == Some(true)
}

pub fn note_yes(p: &Project, url: &str, branch: &str) -> R<()> {
    let mut known = Known::read(p);
    let of = known.at(p, url);
    of.yes.insert(branch.to_string());
    let of = of.of.clone();
    if let Some(no) = known.noes.get_mut(&of) {
        no.on.remove(branch);
    }
    known.write(p)
}

/// Note a no to these branches of the address, and to all of it unless the state lies there. Words from before it are no yes
/// any more.
pub fn note_no(p: &Project, url: &str, branches: &[&String], is_whole: bool) -> R<()> {
    let mut known = Known::read(p);
    let of = known.at(p, url).of.clone();
    let Known {
        pushed,
        places,
        noes,
        ..
    } = &mut known;
    let no = noes.entry(of.clone()).or_default();
    no.whole |= is_whole;
    no.on
        .extend(branches.iter().map(|branch| branch.to_string()));
    // Every address of that place.
    for (hash, place) in places.iter_mut().filter(|(_, place)| place.of == of) {
        if is_whole {
            pushed.remove(hash);
            no.on.append(&mut place.yes);
            no.on.append(&mut place.went);
        }
        place.yes.retain(|branch| !no.on.contains(branch));
        for asked in place.asked.values_mut() {
            asked.now(p);
        }
    }
    known.write(p)
}

/// Note that the question about a branch of `url` is put now. The first time counts.
pub(super) fn note_asked(
    p: &Project,
    url: &str,
    branch: &str,
    (by_name, moves): (bool, bool),
) -> R<()> {
    change(p, url, |of| {
        let is_new = !of.asked.contains_key(branch);
        let asked = of.asked.entry(branch.to_string()).or_default();
        if is_new {
            asked.now(p);
        }
        asked.by_name = by_name && (is_new || asked.by_name);
        asked.moves = moves;
    })
}

/// The questions that were put about `url`, by their branch.
pub fn questions(p: &Project, url: &str) -> BTreeMap<String, Asked> {
    let known = Known::read(p);
    let Some(of) = known.places.get(&hash_of(url)) else {
        return BTreeMap::new();
    };
    let had_no = |branch: &String| known.no(p, url).is_some_and(|no| no.on.contains(branch));
    let mut asked = of.asked.clone();
    for (branch, one) in &mut asked {
        one.is_answered = of.yes.contains(branch) || had_no(branch);
    }
    asked
}

pub(super) fn note_picked(p: &Project, branch: &str) -> R<()> {
    let mut known = Known::read(p);
    match known.picked.insert(branch.to_string()) {
        true => known.write(p),
        false => Ok(()),
    }
}

pub(super) fn is_picked(p: &Project, branch: &str) -> bool {
    Known::read(p).picked.contains(branch)
}

/// Whether the human said no to a remote of this factory, and nothing of this machine went to any: the end of a turn is quiet
/// about it then.
pub fn is_off(p: &Project) -> bool {
    let known = Known::read(p);
    if !known.noes.values().any(|no| no.whole) {
        return false;
    }
    let urls = || -> R<Vec<String>> {
        let Some(f) = Factory::open(p)? else {
            return Ok(Vec::new());
        };
        let all = super::remotes(&f)?;
        let each: R<Vec<Vec<String>>> = all.iter().map(|r| push_urls(&f, r)).collect();
        Ok(each?.concat())
    };
    let urls = urls().unwrap_or_default();
    let of = |url: &String| known.places.get(&hash_of(url));
    let is_open = |url: &String| {
        known.pushed.contains(&hash_of(url)) || of(url).is_some_and(|of| !of.yes.is_empty())
    };
    let had_no = |url: &String| known.no(p, url).is_some_and(|no| no.whole);
    urls.iter().any(had_no) && !urls.iter().any(is_open)
}

/// The address of a remote without the name and the password that may stand in it.
pub fn shown_address(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.to_string();
    };
    let end = rest.find('/').unwrap_or(rest.len());
    let from = rest[..end].rfind('@').map_or(0, |at| at + 1);
    let shown = &rest[from..];
    // What stands behind a question mark can be a key too.
    let shown = shown.split_once('?').map_or(shown, |(plain, _)| plain);
    format!("{scheme}://{shown}")
}

/// What is known of who can read the place, as the key of a sentence. Only the settings say it: no host is asked.
pub fn place_key(p: &Project, url: &str) -> &'static str {
    let top = Factory::open(p).ok().flatten().map(|f| f.top);
    let same = |path: &Path| fs::canonicalize(path).ok() == top;
    let listed = p.repos.iter().find(|r| top.is_some() && same(&r.path));
    match listed.and_then(|r| r.public).or(p.config.public) {
        Some(true) => "sync.place.public",
        Some(false) => "sync.place.private",
        None if url.starts_with('/') || url.starts_with("file://") => "sync.place.folder",
        None => "sync.place.unknown",
    }
}

/// Whether the leak notice is of no use for the remote at `urls`: this machine pushed there before, the human said yes to
/// that, or the remote's
/// state branch already holds a log of this project, as on a machine whose state folder was built anew.
pub fn told_before(f: &Factory, up: &Upstream, urls: &[String]) -> R<bool> {
    let is_known = |url: &String| pushed_before(f.p, url) || is_agreed(f.p, url);
    Ok(urls.iter().all(is_known) || (rebuilt(f.p) && holds_a_log(f, up)?))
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

/// Remember that this machine has pushed the state to this branch of these addresses, and so that the leak notice was shown
/// for them. Each address is kept as a hash.
pub(super) fn remember_push(p: &Project, urls: &[String], branch: &str) -> R<()> {
    let mut known = Known::read(p);
    for url in urls {
        known.pushed.insert(hash_of(url));
        known.at(p, url).went.insert(branch.to_string());
    }
    known.write(p)
}

/// The addresses that a push to a remote goes to: there can be several, and another one than a fetch asks. The person's own
/// git settings count, because the push reads them too.
pub(super) fn push_urls(f: &Factory, remote: &str) -> R<Vec<String>> {
    urls_of(f, &["remote", "get-url", "--push", "--all", remote])
}

/// The addresses that a fetch from a remote asks.
pub(super) fn fetch_urls(f: &Factory, remote: &str) -> R<Vec<String>> {
    urls_of(f, &["remote", "get-url", remote])
}

fn urls_of(f: &Factory, args: &[&str]) -> R<Vec<String>> {
    let o = f.git_remote(args)?;
    if !o.ok {
        let of = [("args", &*args.join(" ")), ("why", &o.stderr)];
        return Err(crate::refusal::err(t("sync.git_failed", &of)));
    }
    let mut out: Vec<String> = Vec::new();
    for url in o.stdout.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if !out.iter().any(|known| known == url) {
            out.push(url.to_string());
        }
    }
    Ok(out)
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
    let urls = push_urls(&f, &behind.remote)?;
    let told = match &behind.upstream {
        Some(up) => told_before(&f, up, &urls)?,
        None => urls.iter().all(|url| pushed_before(p, url)),
    };
    Ok((!told).then(|| {
        (
            hash_of(&urls.join("\n")),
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
    use serde_json::json;

    #[test]
    fn one_place_has_several_addresses() {
        let top = || Some(PathBuf::from("/srv/work"));
        let is_same_place = |a: &str, b: &str| plain_of(a, top) == plain_of(b, top);
        let one = "git@code.example:x/shop.git";
        for same in [
            "ssh://git@code.example/x/shop.git",
            "ssh://git@code.example:22/x/shop",
            "ssh://Code.Example/x/shop/",
        ] {
            assert!(is_same_place(one, same), "{same}");
        }
        for other in [
            "ssh://git@code.example/x/shop2.git",
            "ssh://git@other.example/x/shop.git",
            "/x/shop.git",
        ] {
            assert!(!is_same_place(one, other), "{other}");
        }
        assert!(is_same_place("/srv/shop.git", "file:///srv/shop.git"));
        assert!(is_same_place("two.git", "/srv/work/two"));
        assert!(!is_same_place("/srv/shop.git", "/srv/two/shop.git"));
    }

    #[test]
    fn an_address_is_shown_without_a_password() {
        for (url, shown) in [
            (
                "ssh://door:hunter2@code.example/x.git",
                "ssh://code.example/x.git",
            ),
            ("ssh://p@ss@code.example/a@b", "ssh://code.example/a@b"),
            ("ssh://code.example/x.git", "ssh://code.example/x.git"),
            ("git@code.example:x.git", "git@code.example:x.git"),
            ("/srv/x.git", "/srv/x.git"),
        ] {
            assert_eq!(shown_address(url), shown);
        }
    }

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
