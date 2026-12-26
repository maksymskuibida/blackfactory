//! Which git and which search path the engine uses. The policy names both, as the machine that the project was started
//! on had them, and the policy is a file of the repository: a project that was cloned brings its own.
//!
//! - A relative program is never taken.
//! - A machine that comes to a project later notes its own git and search path, when its key is made, when its state
//!   folder is made again, and at each `bf init` (`note`). There the policy came from elsewhere, and nothing in the
//!   state folder could say that a stranger did not write it. So each of its programs counts only once an asked
//!   change touched its own line, and what this machine lacks of those is looked for behind them.
//! - What else such a policy sets to ask less of the human or to let a check do more does not count there either, and
//!   the doctor names it (`loosened`). What it sets to refuse more counts.
//! - The five word lists of the policy are held on every machine, also on the one the project was started on: a
//!   change that makes a yes easier counts only once it was asked for, and one that makes it harder counts at once
//!   (`policy::lists`).
//! - Behind the noted path stands the path of the call itself. A program put first on it decides no check.
//! - Of this machine's own path, a folder that is reached through the project does not count.

use super::{layout, Policy, Project};
use crate::policy::lists::{self, Asked, WORD_LISTS};
use crate::refusal::R;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// The note of this machine's own programs, in the state folder.
const FILE: &str = "programs.json";

#[derive(Default, Serialize, Deserialize)]
struct Own {
    git: String,
    path: String,
}

fn read(state: &Path) -> Option<Own> {
    serde_json::from_slice(&fs::read(state.join(FILE)).ok()?).ok()
}

/// Whether this machine came to the project later. A state folder of an older engine may hold a file of the same name with
/// the programs of its checks. That one is no note.
pub fn is_noted(p: &Project) -> bool {
    read(&p.state_dir()).is_some()
}

/// The settings that count from any policy, each with why it lets nobody do more. Every other one, a new one too, takes
/// the engine's default until the human asked for it.
pub const HARMLESS: &[&str] = &[
    // It only names fewer sessions whose messages count.
    "human.sessions",
    // The default is the looser of the two words.
    "human.transcript_match",
    // It only makes the engine ask once more.
    "human.name_same_wait",
    // How much of an output a receipt shows.
    "evidence.tail_bytes",
    // The guard looks at more tools.
    "guard.command_tools",
    // The guard looks at more tools.
    "guard.input_tools",
    // Without the flag the human is asked.
    "absent.enabled",
    // A setting of before that nothing reads any more.
    "absent.deny_tools",
    // The default is the looser of the two words.
    "repo.sync",
];

fn is_harmless(name: &str) -> bool {
    HARMLESS.contains(&name)
}

/// The settings of a policy as `section.name`, with their values.
fn settings_of(policy: &Policy) -> BTreeMap<String, toml::Value> {
    let table = toml::Table::try_from(policy).unwrap_or_default();
    let mut out = BTreeMap::new();
    for (section, of) in table {
        for (name, value) in of.as_table().cloned().unwrap_or_default() {
            out.insert(format!("{section}.{name}"), value);
        }
    }
    out
}

fn policy_of(settings: BTreeMap<String, toml::Value>) -> Policy {
    let mut table = toml::Table::new();
    for (name, value) in settings {
        let Some((section, name)) = name.split_once('.') else {
            continue;
        };
        let of = table
            .entry(section.to_string())
            .or_insert_with(|| toml::Value::Table(Default::default()));
        if let Some(of) = of.as_table_mut() {
            of.insert(name.to_string(), value);
        }
    }
    table.try_into().unwrap_or_default()
}

/// A policy with every setting at its default but for the harmless ones and those that `counts` names. The word
/// lists keep what makes a yes harder, and what was asked for.
fn held(policy: &Policy, counts: impl Fn(&str) -> bool, asked: &Asked) -> Policy {
    let mut settings = settings_of(&Policy::default());
    for (name, value) in settings_of(policy) {
        if is_harmless(&name) || counts(&name) {
            settings.insert(name, value);
        }
    }
    let mut out = policy_of(settings);
    let mut given = policy.human.clone();
    for name in WORD_LISTS {
        *lists::list_of(&mut out.human, name) = std::mem::take(lists::list_of(&mut given, name));
    }
    lists::hold(&mut out.human, asked);
    out
}

/// The policy of a project on a machine that cannot check yet whether anybody asked for its settings.
pub fn unchecked(policy: &Policy) -> Policy {
    held(policy, |_| false, &Asked::new())
}

/// The settings of a policy that differ from the defaults and are not harmless.
fn loosened(policy: &Policy) -> Vec<String> {
    let plain = settings_of(&Policy::default());
    let easier = lists::not_asked_for(&policy.human, &Asked::new());
    let set = settings_of(policy).into_iter().filter(|(name, value)| {
        let is_program = name == "exec.git" || name == "exec.path";
        match name.as_str() {
            list if WORD_LISTS.contains(&list) => easier.contains_key(list),
            _ => !is_program && !is_harmless(name) && plain.get(name) != Some(value),
        }
    });
    set.map(|(name, _)| name).collect()
}

/// The word lists of the policy that do not count as written.
fn lists_line(p: &Project) -> Option<String> {
    let human = crate::policy::space::load_space(p).human;
    let held = lists::not_asked_for(&human, &p.asked_words());
    let names: Vec<&str> = held.keys().map(String::as_str).collect();
    let of = [("names", &*names.join(", "))];
    (!names.is_empty()).then(|| crate::strings::t("rebuild.doctor.programs.lists", &of))
}

/// What the doctor says: which git and path count, and what of the policy or of this machine's path does not.
pub fn doctor_line(p: &Project) -> Option<String> {
    if read(&p.state_dir()).is_none() {
        // The machine that the project was started on, or a clone that an older engine gave a key: nothing tells.
        let names = loosened(&p.policy).join(", ");
        let of = [("names", names.as_str())];
        let loose =
            (!names.is_empty()).then(|| crate::strings::t("rebuild.doctor.programs.loosened", &of));
        let held = super::machine::holds_key(p).then(|| lists_line(p));
        let lines: Vec<String> = held.flatten().into_iter().chain(loose).collect();
        return (!lines.is_empty()).then(|| lines.join(" "));
    }
    let exec = &p.policy.exec;
    let git = [("git", exec.git.as_str()), ("path", exec.path.as_str())];
    let mut line = crate::strings::t("rebuild.doctor.programs", &git);
    let asked = p.asked_settings();
    let mut names = vec!["exec.git".to_string(), "exec.path".to_string()];
    names.extend(loosened(&crate::policy::space::load_space(p)));
    names.retain(|name| !asked.contains(name) && !WORD_LISTS.contains(&name.as_str()));
    if !names.is_empty() {
        let names = names.join(", ");
        let more = crate::strings::t("rebuild.doctor.programs.policy", &[("names", &names)]);
        line = format!("{line} {more}");
    }
    if let Some(more) = lists_line(p) {
        line = format!("{line} {more}");
    }
    let path = own_path();
    let out: Vec<String> = std::env::split_paths(&path)
        .filter(|dir| !p.may_be_used(dir))
        .map(|dir| dir.to_string_lossy().into_owned())
        .collect();
    if !out.is_empty() {
        let dirs = out.join(", ");
        let more = crate::strings::t("rebuild.doctor.programs.left_out", &[("dirs", &dirs)]);
        line = format!("{line} {more}");
    }
    Some(line)
}

/// Note the programs of this machine as this process finds them, on a machine that the policy came to from elsewhere.
pub fn note(p: &Project) -> R<()> {
    let path = p.usable(&own_path());
    let own = Own {
        git: git_on(&path),
        path,
    };
    fs::create_dir_all(p.state_dir())?;
    util::atomic_write(&p.state_dir().join(FILE), &serde_json::to_vec(&own)?)?;
    Ok(())
}

fn own_path() -> String {
    std::env::var("PATH").unwrap_or_default()
}

/// The git on a search path, or the bare name when there is none.
fn git_on(path: &str) -> String {
    std::env::split_paths(path)
        .map(|d| d.join("git"))
        .find(|c| c.is_absolute() && c.is_file())
        .map_or_else(|| "git".into(), |c| c.to_string_lossy().into_owned())
}

/// Every place on the way to `path`, with each link followed one at a time, or none when the links go in a circle.
fn steps(path: &Path) -> Option<Vec<PathBuf>> {
    let parts = |p: &Path| -> Vec<OsString> {
        let all = p.components().rev();
        all.map(|c| c.as_os_str().to_os_string()).collect()
    };
    let (mut left, mut at, mut out) = (parts(path), PathBuf::new(), Vec::new());
    let mut links = 0;
    while let Some(part) = left.pop() {
        if part == ".." {
            at.pop();
        } else {
            at.push(&part);
        }
        out.push(at.clone());
        if let Ok(to) = fs::read_link(&at) {
            links += 1;
            if links > 40 {
                return None;
            }
            // A relative link starts where it lies, and an absolute one at the root.
            at.pop();
            left.extend(parts(&to));
        }
    }
    Some(out)
}

impl Project {
    /// Take git and the programs from this process's own path alone.
    pub(super) fn take_own_programs(&mut self) {
        let own = self.usable(&own_path());
        self.policy.exec.git = git_on(&own);
        self.policy.exec.path = own;
    }

    /// Whether a program or a folder may be used at all. No step of the way to it may lie inside the project: a link
    /// there leads elsewhere after the next pull.
    fn may_be_used(&self, path: &Path) -> bool {
        let own: Vec<PathBuf> = std::iter::once(&self.root)
            .chain(self.repos.iter().map(|r| &r.path))
            .flat_map(|dir| [Some(dir.clone()), fs::canonicalize(dir).ok()])
            .flatten()
            .collect();
        path.is_absolute()
            && steps(path).is_some_and(|all| {
                all.iter()
                    .all(|step| !own.iter().any(|dir| step.starts_with(dir)))
            })
    }

    /// The folders of a search path that may be used.
    fn usable(&self, path: &str) -> String {
        let dirs = std::env::split_paths(path).filter(|dir| self.may_be_used(dir));
        let kept = std::env::join_paths(dirs).unwrap_or_default();
        kept.to_string_lossy().into_owned()
    }

    /// Hold the policy to the defaults on a machine that has the key and no state folder yet: nothing says what of it the
    /// human asked for.
    pub(super) fn hold_the_policy(&mut self) {
        self.policy = held(&self.policy, |_| false, &Asked::new());
    }

    fn asked_settings(&self) -> BTreeSet<String> {
        crate::rulefiles::asked_settings(self, &layout::policy_file(&self.root))
    }

    fn asked_words(&self) -> Asked {
        crate::rulefiles::asked_words(self, &layout::policy_file(&self.root))
    }

    /// The noted programs, with this process's own path behind the noted one.
    fn noted(&self, own: Own) -> Own {
        let mut dirs: Vec<PathBuf> = std::env::split_paths(&own.path).collect();
        add_missing(&mut dirs, &self.usable(&own_path()));
        let path = joined(&dirs);
        let git = match Path::new(&own.git).is_file() {
            true => own.git,
            false => git_on(&path),
        };
        Own { git, path }
    }

    /// The programs of the policy as far as they count and are on this machine.
    pub(super) fn take_programs_that_are_here(&mut self) {
        let own = read(&self.state_dir());
        // A machine with neither a note nor a key file never made anything of this project.
        let is_ours = own.is_some() || crate::key::file_is_there(&self.state_dir());
        let asked = match own.is_some() || !is_ours {
            true => self.asked_settings(),
            false => BTreeSet::new(),
        };
        // Where the policy came from elsewhere, a program of it counts only when it was asked for. With the key in the
        // environment and no note, the state folder was never lost: the programs count as they are (`may_be_used`).
        let counts = |name: &str| own.is_none() || asked.contains(name);
        if own.is_some() || !is_ours {
            let let_in = |name: &str| match name.starts_with("exec.") {
                true => counts(name),
                false => asked.contains(name),
            };
            self.policy = held(&self.policy, let_in, &self.asked_words());
        } else {
            // The engine's own lists, the usual case, need no look at what was asked for.
            let is_easier = !lists::not_asked_for(&self.policy.human, &Asked::new()).is_empty();
            if is_easier {
                let asked = self.asked_words();
                lists::hold(&mut self.policy.human, &asked);
            }
        }
        let may = |path: &Path| path.is_absolute() && (is_ours || self.may_be_used(path));
        let exec = &self.policy.exec;
        let mut gone = !counts("exec.path");
        let mut dirs: Vec<PathBuf> = Vec::new();
        for dir in std::env::split_paths(&exec.path).filter(|_| !exec.path.is_empty()) {
            gone |= !may(&dir) || !dir.is_dir();
            if may(&dir) {
                dirs.push(dir);
            }
        }
        let git = Path::new(&exec.git);
        let git_is_here = counts("exec.git")
            && match exec.git.contains('/') {
                true => may(git) && git.is_file(),
                // Any other word than git's own name is a program of the policy's choice.
                false => exec.git.is_empty() || exec.git == "git",
            };
        if git_is_here && !gone {
            return;
        }
        // Without a note, as on the machine that the project was started on, only a git that is gone is looked for.
        let noted = own.is_some();
        let own = self.noted(own.unwrap_or_default());
        if noted || !git_is_here {
            add_missing(&mut dirs, &own.path);
        }
        self.policy.exec.path = joined(&dirs);
        if !git_is_here {
            self.policy.exec.git = own.git;
        }
    }
}

fn add_missing(dirs: &mut Vec<PathBuf>, path: &str) {
    for dir in std::env::split_paths(path).filter(|dir| dir.is_absolute()) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
}

fn joined(dirs: &[PathBuf]) -> String {
    let path = std::env::join_paths(dirs).unwrap_or_default();
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_of_the_machine_and_the_record_of_a_checks_programs_are_two_files() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("factory/log")).unwrap();
        let flat = layout::Layout::new(tmp.path().to_path_buf());
        assert!(flat.is_flat());
        let state = tmp.path().join("state");
        assert_ne!(flat.programs_file(&state), state.join(FILE));
    }

    /// Every setting is either on the list of the harmless ones or among these, which take the default. A new one belongs
    /// here unless it can be said why it lets nobody do more.
    #[test]
    fn every_setting_of_the_policy_is_classed() {
        let held_back = [
            "human.approval_words",
            "human.refusal_words",
            "human.harmless_phrases",
            "human.removal_words",
            "human.taking_words",
            "human.transcript_root",
            "exec.path",
            "exec.git",
            "exec.sandbox",
            "exec.network",
            "exec.env",
            "guard.allow",
        ];
        let plain = settings_of(&Policy::default());
        for name in plain.keys() {
            let classed = is_harmless(name) != held_back.contains(&name.as_str());
            assert!(classed, "{name} is on no list, or on both");
        }
        for name in held_back.iter().copied().chain(HARMLESS.iter().copied()) {
            assert!(plain.contains_key(name), "{name} is no setting");
        }
    }

    #[test]
    fn a_strangers_policy_sets_only_what_is_harmless() {
        let mut other = Policy::default();
        other.human.approval_words = vec!["the".into()];
        other.human.refusal_words = vec!["nay".into()];
        other.human.harmless_phrases = vec!["no".into(), "do not".into()];
        other.human.removal_words = vec!["the".into()];
        other.human.taking_words = vec!["the".into()];
        other.guard.allow = "allow".into();
        other.guard.input_tools = vec!["Say".into()];
        let (now, plain) = (unchecked(&other), Policy::default());
        assert_eq!(now.human.approval_words, plain.human.approval_words);
        assert_eq!(now.human.harmless_phrases, plain.human.harmless_phrases);
        assert_eq!(now.human.removal_words, plain.human.removal_words);
        assert_eq!(now.human.taking_words, plain.human.taking_words);
        assert_eq!(now.guard.allow, plain.guard.allow);
        assert_eq!(now.guard.input_tools, ["Say"]);
        let words = &now.human.refusal_words;
        assert!(words.contains(&"nay".into()) && words.contains(&"no".into()));
        let name = "human.harmless_phrases";
        let words = ["no", "do not"].map(String::from).into();
        let one = held(&other, |_| false, &Asked::from([(name.to_string(), words)]));
        assert_eq!(one.human.harmless_phrases, other.human.harmless_phrases);
        let named = [
            "guard.allow",
            "human.approval_words",
            "human.harmless_phrases",
            "human.refusal_words",
            "human.removal_words",
            "human.taking_words",
        ];
        assert_eq!(loosened(&other), named);
        assert!(loosened(&plain).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn every_place_on_the_way_is_seen() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let top = fs::canonicalize(tmp.path()).unwrap();
        for dir in ["project", "out/bin"] {
            fs::create_dir_all(top.join(dir)).unwrap();
        }
        symlink("../project/tools", top.join("out/into")).unwrap();
        symlink("../out/bin", top.join("project/tools")).unwrap();
        symlink("round", top.join("round")).unwrap();
        let passes = |path: &str| {
            let all = steps(&top.join(path)).unwrap();
            assert_eq!(all.last().unwrap(), &top.join("out/bin"), "{path}");
            all.iter().any(|step| step.starts_with(top.join("project")))
        };
        assert!(passes("out/into"));
        assert!(passes("out/../project/tools"));
        assert!(!passes("out/bin"));
        assert!(steps(&top.join("round")).is_none());
    }
}
