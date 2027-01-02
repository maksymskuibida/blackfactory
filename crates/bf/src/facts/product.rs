//! Whether two contents are the same product. The files of the harness are the factory's own, so an update of it changes no
//! product. Only a text that a release shipped at its path is left out, by the lists that the build put into this program.
//! A file that the project changed counts, and so does every other file below `.claude`. The installer's list names what
//! it wrote, and anybody can write that list, so it is left out and never believed.
//!
//! The hashes that the log holds stay those of all files, which released engines compare. They are ids of git trees, and
//! where two differ git says in which files. What git cannot read is another product.

use super::content::{tree_files_hash, Place};
use crate::base::shipped::{data, is_the_products};
use crate::context::caller::judge::without_settings;
use crate::flow::decide::{Content, RepoContent};
use crate::gitx;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::{BufRead, Read};
use std::path::Path;
use std::sync::LazyLock;

/// The folder that the harness is installed in.
const FOLDER: &str = ".claude";

/// One side of a changed file: its mode and the id of its text.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Side {
    mode: String,
    id: String,
}

impl Side {
    fn is_file(&self) -> bool {
        self.mode.starts_with("100")
    }
}

/// A file that differs between two trees or commits, with git's letter for what became of it.
#[derive(Clone, Debug)]
pub(super) struct Change {
    pub letter: char,
    pub path: String,
    old: Option<Side>,
    new: Option<Side>,
}

impl Change {
    /// The path below the folder of the harness.
    fn below(&self) -> Option<&str> {
        self.path.strip_prefix(FOLDER)?.strip_prefix('/')
    }

    fn sides(&self) -> impl Iterator<Item = &Side> {
        self.old.iter().chain(&self.new)
    }
}

/// What git lists between two trees or commits. None when it cannot read one of them.
pub(super) fn changes(dir: &Path, options: &[&str], of: &[&str]) -> Option<Vec<Change>> {
    // Settings of the repository, also in files that it carries, can tell git to pass over what differs in a submodule or
    // outside a folder.
    let mut args = vec!["diff-tree", "--raw", "--no-abbrev", "-z", "--no-renames"];
    args.extend(["--ignore-submodules=none", "--no-relative"]);
    args.extend(options);
    args.extend(of);
    // A replaced object would show another text than the one that was hashed.
    let envs = [("GIT_NO_REPLACE_OBJECTS", "1")];
    let said = gitx::run(dir, &args, &envs).ok().filter(|o| o.ok)?;
    let words: Vec<&str> = said.stdout.split('\0').collect();
    let side = |mode: &str, id: &str| {
        let (mode, id) = (mode.to_string(), id.to_string());
        (mode != "000000").then_some(Side { mode, id })
    };
    let one = |pair: &[&str; 2]| {
        // `:<mode> <mode> <id> <id> <letter>`, then the path.
        let head: Vec<&str> = pair[0].strip_prefix(':')?.split(' ').collect();
        let &[old_mode, new_mode, old, new, letter] = head.as_slice() else {
            return None;
        };
        Some(Change {
            letter: letter.chars().next()?,
            path: pair[1].to_string(),
            old: side(old_mode, old),
            new: side(new_mode, new),
        })
    };
    words.as_chunks::<2>().0.iter().map(one).collect()
}

/// The texts of these objects by their ids. One that git does not give is not among them.
fn texts(dir: &Path, ids: Vec<&str>) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    if ids.is_empty() {
        return out;
    }
    let asked: String = ids.iter().map(|id| format!("{id}\n")).collect();
    let args = ["--no-replace-objects", "cat-file", "--batch"];
    let read = gitx::stream(dir, &args, asked, |from: &mut dyn BufRead| {
        for id in &ids {
            let mut head = String::new();
            if from.read_line(&mut head)? == 0 {
                break;
            }
            // `<id> blob <size>`, the text and a line end; or `<id> missing`.
            let words: Vec<&str> = head.split_whitespace().collect();
            let &[_, kind, size] = words.as_slice() else {
                continue;
            };
            let Ok(size) = size.parse::<u64>() else { break };
            let mut text = Vec::new();
            (&mut *from).take(size).read_to_end(&mut text)?;
            from.read_line(&mut String::new())?;
            if kind == "blob" && text.len() as u64 == size {
                out.insert(id.to_string(), text);
            }
        }
        Ok(())
    });
    match read {
        Ok(()) => out,
        Err(_) => BTreeMap::new(),
    }
}

/// The changes that are the product's: all but those of the harness alone.
pub(super) fn of_the_product(dir: &Path, all: Vec<Change>) -> Vec<Change> {
    let is_same_mode = |c: &Change| match (&c.old, &c.new) {
        (Some(old), Some(new)) => old.mode == new.mode,
        _ => true,
    };
    let may_be = |c: &&Change| {
        c.below().is_some_and(is_known) && c.sides().all(Side::is_file) && is_same_mode(c)
    };
    let mut ids: Vec<&str> = all
        .iter()
        .filter(may_be)
        .flat_map(Change::sides)
        .map(|s| &*s.id)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let texts = texts(dir, ids);
    let is_harness = |c: &Change| {
        let Some(path) = c.below() else { return false };
        if path == ".bf-harness" {
            return true;
        }
        if !may_be(&c) {
            return false;
        }
        let text = |side: &Option<Side>| match side {
            None => Some(None),
            Some(side) => texts.get(&side.id).map(|t| Some(t.as_slice())),
        };
        let (Some(old), Some(new)) = (text(&c.old), text(&c.new)) else {
            return false;
        };
        match path {
            "settings.json" => only_our_settings(old, new),
            _ => only_shipped(path, old, new),
        }
    };
    all.into_iter().filter(|c| !is_harness(c)).collect()
}

/// Whether the harness has or had a file at this path below `.claude`.
fn is_known(path: &str) -> bool {
    path == "settings.json"
        || data::FILES.iter().any(|(p, _)| *p == path)
        || [data::RELEASED, data::RETIRED]
            .iter()
            .any(|list| list.iter().any(|(p, _)| *p == path))
}

/// Whether what differs at a path is of releases alone: each text that stands there is one that a release shipped.
fn only_shipped(path: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> bool {
    if !path.starts_with("agents/") {
        return [old, new]
            .into_iter()
            .flatten()
            .all(|text| is_shipped(path, text));
    }
    match (old, new) {
        // The model and the effort of a role are the human's, and the lists know an agent file without them.
        (Some(old), Some(new)) => match (role(path, old), role(path, new)) {
            (Some(old), Some(new)) => old == new,
            _ => false,
        },
        (Some(one), None) | (None, Some(one)) => is_shipped(path, one),
        (None, None) => true,
    }
}

/// Whether this very text is one that a release shipped at the path.
fn is_shipped(path: &str, text: &[u8]) -> bool {
    let hash = crate::util::sha256_hex(text);
    let is_role = path.starts_with("agents/");
    let mut retired = data::RETIRED.iter();
    // The hashes of the releases are of agent files without what the human sets, so they say nothing of a whole one.
    (!is_role && is_the_products(path, &hash))
        || crate::base::shipped::shipped_hash(path) == Some(hash.as_str())
        || retired.any(|(p, all)| *p == path && all.contains(&hash.as_str()))
}

/// What the human set in the head of an agent file whose other lines a release shipped. None for any other text.
fn role(path: &str, text: &[u8]) -> Option<Vec<String>> {
    let text = std::str::from_utf8(text).ok()?;
    let rest = without_settings(text);
    let of_now = data::AGENTS.iter().find(|(p, _)| *p == path);
    let is_known = of_now.is_some_and(|(_, now)| without_settings(now) == rest)
        || crate::base::shipped::an_earlier_release_had(
            path,
            &crate::util::sha256_hex(rest.as_bytes()),
        );
    // The lines that are missing from the rest, in their order.
    let mut left = rest.split_inclusive('\n').peekable();
    let set = text
        .split_inclusive('\n')
        .filter(|line| left.next_if_eq(line).is_none());
    is_known.then(|| set.map(|line| line.trim_end().to_string()).collect())
}

/// The settings that this program and every release put into `settings.json`.
static SETTINGS: LazyLock<Vec<Value>> = LazyLock::new(|| {
    let releases: Vec<Value> = serde_json::from_str(data::RELEASED_SETTINGS).unwrap_or_default();
    let mut all: Vec<Value> = releases
        .into_iter()
        .map(|mut r| r["settings"].take())
        .collect();
    all.extend(serde_json::from_str(data::FRAGMENT).ok());
    all.retain(Value::is_object);
    all
});

/// The lists of a settings file that the installer adds to, each by its name: the two of the permissions, and the hooks of
/// every event.
fn lists(settings: &Value) -> Vec<(String, &Vec<Value>)> {
    let rules = ["allow", "deny"].into_iter();
    let rules = rules.filter_map(|k| Some((k.to_string(), settings["permissions"][k].as_array()?)));
    let hooks = settings["hooks"].as_object().into_iter().flatten();
    let hooks = hooks.filter_map(|(k, v)| Some((format!("hooks.{k}"), v.as_array()?)));
    rules.chain(hooks).collect()
}

/// A settings file without what a release put into it. None when it holds the settings of no release whole, because then
/// somebody changed them, and when it is no settings file.
fn own_settings(text: &[u8]) -> Option<Value> {
    let text = std::str::from_utf8(text).ok()?;
    let mut settings: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    settings.as_object()?;
    let have: BTreeMap<String, &Vec<Value>> = lists(&settings).into_iter().collect();
    let holds = |name: &str, one: &Value| have.get(name).is_some_and(|list| list.contains(one));
    let is_whole = |of: &&Value| {
        let mut lists = lists(of).into_iter();
        lists.all(|(name, list)| list.iter().all(|one| holds(&name, one)))
    };
    SETTINGS.iter().find(is_whole)?;
    let mut ours: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    for (name, list) in SETTINGS.iter().flat_map(lists) {
        ours.entry(name).or_default().extend(list);
    }
    let take = |from: &mut Map<String, Value>, key: &str, name: &str| {
        let Some(Value::Array(list)) = from.get_mut(key) else {
            return;
        };
        let ours = ours.get(name);
        list.retain(|one| !ours.is_some_and(|ours| ours.contains(&one)));
        if list.is_empty() {
            from.remove(key);
        }
    };
    let all = settings.as_object_mut()?;
    for (part, before) in [("permissions", ""), ("hooks", "hooks.")] {
        let Some(Value::Object(of)) = all.get_mut(part) else {
            continue;
        };
        for key in of.keys().cloned().collect::<Vec<_>>() {
            take(of, &key, &format!("{before}{key}"));
        }
        if of.is_empty() {
            all.remove(part);
        }
    }
    // The installer leaves a status line that is the project's own, so one that is missing was taken out.
    let line = all.get("statusLine").cloned().unwrap_or_default();
    match SETTINGS.iter().any(|of| of["statusLine"] == line) {
        true => all.remove("statusLine"),
        false => all.insert("statusLine".to_string(), line),
    };
    Some(settings)
}

/// Whether two settings files differ only in what releases put there. One that is gone took the person's own word with it.
fn only_our_settings(old: Option<&[u8]>, new: Option<&[u8]>) -> bool {
    let own = |text: Option<&[u8]>| text.map_or(Some(json!({})), own_settings);
    new.is_some() && own(new).is_some_and(|new| own(old) == Some(new))
}

/// Whether two trees hold the same product. None when git cannot read one of them.
fn is_same_tree(dir: &Path, old: &str, new: &str) -> Option<bool> {
    // Nearly every difference lies elsewhere, and the folders at the top say so.
    let tops = changes(dir, &[], &[old, new])?;
    if tops.is_empty() || tops.iter().any(|c| c.path != FOLDER) {
        return Some(false);
    }
    let files = changes(dir, &["-r"], &[old, new])?;
    Some(!files.is_empty() && of_the_product(dir, files).is_empty())
}

/// Whether the files of two hashes of one repository are the same product. `whole`: it is a code repository of a workspace,
/// which the installer never touches, so all its files count.
pub fn is_same_files(dir: &Path, whole: bool, old: &str, new: &str) -> bool {
    old == new || (!whole && is_same_tree(dir, old, new) == Some(true))
}

/// Whether the files of a hash are the same product as a recorded content. The tree of the record may be gone from this clone
/// or never have been in it. Its commit brings it back.
pub fn is_same(place: &Place, was: &RepoContent, files: &str) -> bool {
    if was.files_hash == files {
        return true;
    }
    if place.whole {
        return false;
    }
    let ask = || is_same_tree(&place.dir, &was.files_hash, files);
    let again = || {
        let of_commit = tree_files_hash(&place.dir, &was.commit, place.whole).ok()?;
        (of_commit == was.files_hash).then(ask)?
    };
    ask().or_else(again) == Some(true)
}

/// Give the content that was read the hash of a recorded one, in each repository where the two are the same product. So the
/// line of a gate or of a word names the files that were verified, and every engine that reads it finds them the same. The
/// commits stay those that were read.
pub fn name_as(content: &mut Content, was: &Content, places: &[Place]) {
    for r in &mut content.repos {
        let was = was.repos.iter().find(|w| w.repo == r.repo);
        let place = places.iter().find(|p| p.repo == r.repo);
        if let (Some(was), Some(place)) = (was, place) {
            if is_same(place, was, &r.files_hash) {
                r.files_hash = was.files_hash.clone();
            }
        }
    }
}
