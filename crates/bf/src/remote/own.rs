//! The one list of the factory's own files. Four groups: the paths the engine keeps for a project (under
//! `factory/`), the folders of jobs, hand-backs and own files, the rule files, and the files the harness
//! installer wrote, by its own list. The engine commits nothing else.

use super::Factory;
use crate::jobs;
use crate::refusal::R;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The list of files the installer writes into `.claude`, itself one of them.
pub const INSTALL_LIST: &str = ".bf-harness";

/// The two instruction files of the factory's repository that the harness reads, and its rules folder. They are watched
/// and carried in every project. The head line `rules:` of the policy adds to them. `CLAUDE.local.md` is none of them: it
/// belongs to one machine, and git does not carry it.
pub const RULE_ROOTS: [&str; 3] = ["CLAUDE.md", ".claude/CLAUDE.md", ".claude/rules"];

/// The one rule file of a space, directly in the folder of the space. It holds for the intents of that space. The files of
/// the folder `rules/` beside it belong to an earlier engine and are no rule files.
pub const SPACE_RULES: &str = "rules.md";

/// The harness's settings of one machine, which belong to the human.
const LOCAL_SETTINGS: &str = "settings.local.json";

/// What a file of the factory's own is, for the counts the sync gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Record,
    Ledger,
    Job,
    HandBack,
    OwnFile,
    Log,
    Rules,
    Instructions,
    Other,
}

impl Kind {
    /// The name of the kind in the strings.
    pub fn key(self) -> &'static str {
        match self {
            Kind::Record => "records",
            Kind::Ledger => "ledger",
            Kind::Job => "jobs",
            Kind::HandBack => "handbacks",
            Kind::OwnFile => "own",
            Kind::Log => "log",
            Kind::Rules => "rules",
            Kind::Instructions => "instructions",
            Kind::Other => "other",
        }
    }
}

/// A file or folder that is editor or system litter and is never carried.
fn litter(name: &str) -> bool {
    name.starts_with('.')
        || name.ends_with('~')
        || name.ends_with(".tmp")
        || name.ends_with(".swp")
        || name.ends_with(".lock")
}

/// The kind of a path below an intent's folder, or `None` when it is no file of an intent.
fn intent_kind(parts: &[&str]) -> Option<Kind> {
    // Every name a job may have travels, one that looks like litter too.
    match parts {
        ["jobs", name] if jobs::is_name(name) => return Some(Kind::Job),
        ["handbacks", name] if jobs::is_name(name) => return Some(Kind::HandBack),
        _ if parts.iter().any(|p| litter(p)) => return None,
        _ => {}
    }
    match parts {
        ["records", _, ..] => Some(Kind::Record),
        ["jobs", _, ..] => Some(Kind::Job),
        ["handbacks", _, ..] => Some(Kind::HandBack),
        ["from", _, ..] => Some(Kind::OwnFile),
        ["log", _, ..] => Some(Kind::Log),
        // Each machine writes this one anew from what it sees: carried, two that only look would differ.
        ["data", "ledger.json"] => None,
        ["receipts" | "evidence" | "data" | "legal", _, ..] => Some(Kind::Other),
        ["ledger.md"] => Some(Kind::Ledger),
        ["idea.md" | "request.md" | "wave.json"] => Some(Kind::Other),
        _ => None,
    }
}

/// The kind of a path below `factory/`, or `None` when the file is not one the engine keeps.
pub fn factory_kind(rel: &str) -> Option<Kind> {
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    // An intent's own folder, or the flat first intent's, says itself which names are litter.
    match parts.as_slice() {
        ["spaces", space, "intents", name, rest @ ..] if !litter(space) && !litter(name) => {
            return intent_kind(rest)
        }
        ["jobs" | "handbacks", _] => return intent_kind(&parts),
        _ if parts.iter().any(|p| litter(p)) => return None,
        _ => {}
    }
    match parts.as_slice() {
        ["spaces", "log", _, ..] => Some(Kind::Log),
        ["spaces", "seen", _, ..] => Some(Kind::Other),
        ["spaces", _, "policy.toml" | SPACE_RULES] => Some(Kind::Rules),
        ["spaces", _, "checks.json"] => Some(Kind::Other),
        ["spaces", _, "templates" | "code", _, ..] => Some(Kind::Other),
        ["policy.toml" | "policy.md"] => Some(Kind::Rules),
        ["config.toml" | "workspace.toml" | "checks.json" | "licences.toml"] => Some(Kind::Other),
        ["slowness.md"] => Some(Kind::Other),
        ["mockups", _, ..] => Some(Kind::Other),
        _ => intent_kind(&parts),
    }
}

/// A path as the policy or the installer's list names it, made safe: relative, inside the repository, and in its one
/// short form, because a path is compared by its letters: `docs/./a.md` and `docs//a.md` are `docs/a.md`.
pub fn inside(path: &str) -> Option<String> {
    let path = path.trim();
    if path.starts_with('/') || path.starts_with('~') {
        return None;
    }
    let parts: Vec<&str> = path
        .split('/')
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    let ok = !parts.is_empty() && parts.iter().all(|p| *p != ".." && *p != ".git");
    ok.then(|| parts.join("/"))
}

/// The path as the disk below `top` spells it. A disk that ignores case finds `Docs` under the name `docs`, and both
/// names have to be one path here.
pub fn spelled(top: &Path, path: &str) -> String {
    let real = || {
        let (top, file) = (fs::canonicalize(top).ok()?, top.join(path));
        let real = fs::canonicalize(file).ok()?;
        Some(real.strip_prefix(top).ok()?.to_string_lossy().to_string())
    };
    in_other_case(path, real()).unwrap_or_else(|| path.to_string())
}

/// The real path when it is the same one in another case. Any other one is behind a link, which is a path of its own.
fn in_other_case(path: &str, real: Option<String>) -> Option<String> {
    real.filter(|real| real.to_lowercase() == path.to_lowercase())
}

/// Whether the name is one of a copy the installer kept: `.bak`, or `.bak.1` and so on.
fn is_backup(name: &str) -> bool {
    let numbered = name.rsplit_once('.').filter(|(_, n)| {
        let digits = n.bytes().all(|b| b.is_ascii_digit());
        digits && !n.is_empty()
    });
    numbered.map_or(name, |(rest, _)| rest).ends_with(".bak")
}

/// Whether the file at `path` is a rule file: a policy file below `factory`, or one that `roots` name or hold. The
/// installer's own backup copies are none.
pub fn is_rule(factory: &str, roots: &[String], path: &str) -> bool {
    if path.rsplit('/').next() == Some(LOCAL_SETTINGS) {
        return false;
    }
    let under = |dir: &str| path.strip_prefix(dir).and_then(|r| r.strip_prefix('/'));
    if let Some(rest) = under(factory) {
        return factory_kind(rest) == Some(Kind::Rules);
    }
    roots.iter().any(|r| {
        path == r
            || under(r).is_some_and(|rest| {
                !is_backup(rest) && !rest.split('/').any(|p| p.is_empty() || litter(p))
            })
    })
}

/// The space whose rule file `path` is, or `None` for every other path. `factory` is the factory's folder below the top of
/// the repository.
pub fn space_of_rules<'a>(factory: &str, path: &'a str) -> Option<&'a str> {
    let space = space_of(factory, path)?;
    let is_one = path == space_rules(factory, space) && is_rule(factory, &[], path);
    is_one.then_some(space)
}

/// The rule file of a space.
pub fn space_rules(factory: &str, space: &str) -> String {
    format!("{factory}/spaces/{space}/{SPACE_RULES}")
}

/// The space in whose folder `path` lies.
pub fn space_of<'a>(factory: &str, path: &'a str) -> Option<&'a str> {
    let rest = path.strip_prefix(factory)?.strip_prefix("/spaces/")?;
    rest.split_once('/').map(|(space, _)| space)
}

/// The paths the head line `rules:` of the policy names, or `None` when there is no such line. The head
/// is what stands before the first section, item or table.
pub fn rules_line(policy: &str) -> Option<Vec<String>> {
    for line in policy.lines() {
        let l = line.trim();
        if l.starts_with("## ") || l.starts_with("- ") || l.starts_with('[') {
            break;
        }
        let l = l.strip_prefix('#').map_or(l, str::trim_start);
        if let Some(rest) = l.strip_prefix("rules:") {
            return Some(
                rest.split([',', ' ', '\t'])
                    .filter_map(|w| inside(w.trim_matches(['"', '\'', '`'])))
                    .collect(),
            );
        }
    }
    None
}

/// The files the installer's list names, as paths below `.claude`. The machine's own settings file is
/// never one of them.
pub fn listed(text: &str) -> Vec<String> {
    let list: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    list["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["path"].as_str())
        .filter_map(inside)
        .filter(|p| p != LOCAL_SETTINGS)
        .collect()
}

/// The files the installer's list marks as taken out by it, as paths below `.claude`.
fn taken_out(text: &str) -> Vec<String> {
    let list: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
    list["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|f| f["removed"] == true)
        .filter_map(|f| f["path"].as_str())
        .filter_map(inside)
        .collect()
}

/// The factory's own files of one repository. Every path is below the repository's top, with `/`.
pub struct Own {
    /// `<prefix>factory`.
    factory: String,
    /// The rule files and rule folders outside `factory/`.
    rules: Vec<String>,
    /// The installer's list and the files it names.
    installed: BTreeSet<String>,
}

impl Own {
    /// Read the list: the rule paths from the policy, the installed files from the installer's list on
    /// disk and in the last commit, so that a file a newer installer retired is carried as removed.
    pub fn read(f: &Factory) -> R<Own> {
        let rel = |path: &Path| -> String {
            let below = path.strip_prefix(&f.p.root).unwrap_or(path);
            format!("{}{}", f.prefix, below.to_string_lossy())
        };
        let factory = rel(&f.p.factory());
        // The accepted text of the policy is asked for its head line, not the file as it is now.
        let q = crate::rulefiles::quick::fresh(f.p).unwrap_or_default();
        let policy = q.policy().or(crate::rulefiles::watch::advice_now(f.p));
        let rules = crate::rulefiles::watch::roots_in(&f.top, policy.as_deref());
        let claude = format!("{}.claude", f.prefix);
        let list = format!("{claude}/{INSTALL_LIST}");
        let on_disk = fs::read_to_string(f.top.join(&list)).ok();
        let committed = f.blob("HEAD", &list)?;
        let mut installed = BTreeSet::new();
        if on_disk.is_some() || committed.is_some() {
            installed.insert(list);
            let gone = on_disk.as_deref().map(taken_out).unwrap_or_default();
            for text in [on_disk, committed].into_iter().flatten() {
                installed.extend(listed(&text).iter().map(|p| format!("{claude}/{p}")));
            }
            // Of a file the installer took out only the removal is carried: one that stands there again is
            // the person's own.
            for path in gone.iter().map(|p| format!("{claude}/{p}")) {
                if f.top.join(&path).symlink_metadata().is_ok() {
                    installed.remove(&path);
                }
            }
        }
        Ok(Own {
            factory,
            rules,
            installed,
        })
    }

    /// What the file at `path` is, or `None` when it is not one of the factory's own. The human's local
    /// settings never are, whatever names the folder they lie in.
    pub fn kind(&self, path: &str) -> Option<Kind> {
        if path.rsplit('/').next() == Some(LOCAL_SETTINGS) {
            return None;
        }
        let under = |dir: &str| path.strip_prefix(dir).and_then(|r| r.strip_prefix('/'));
        if let Some(rest) = under(&self.factory) {
            return factory_kind(rest);
        }
        if is_rule(&self.factory, &self.rules, path) {
            return Some(Kind::Rules);
        }
        self.installed.contains(path).then_some(Kind::Instructions)
    }

    /// The paths to give git to look at. What lies under them and is not the factory's own is left out by
    /// [`Own::kind`].
    pub fn roots(&self) -> Vec<String> {
        let mut out = vec![self.factory.clone()];
        out.extend(self.rules.iter().cloned());
        out.extend(self.installed.iter().cloned());
        out.sort();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ledger_as_data_is_not_carried_and_the_ledger_is() {
        assert!(factory_kind("data/ledger.json").is_none());
        assert!(factory_kind("spaces/s/intents/i/data/ledger.json").is_none());
        assert!(factory_kind("data/gate-design.json").is_some());
        assert!(factory_kind("ledger.md").is_some());
    }

    #[test]
    fn the_files_of_the_factory_have_their_kind() {
        let k = |p: &str| factory_kind(p);
        assert_eq!(k("records/a.md"), Some(Kind::Record));
        assert_eq!(
            k("spaces/s/intents/i/records/deep/a.md"),
            Some(Kind::Record)
        );
        assert_eq!(k("spaces/s/intents/i/ledger.md"), Some(Kind::Ledger));
        assert_eq!(k("spaces/s/intents/i/jobs/one"), Some(Kind::Job));
        assert_eq!(k("spaces/s/intents/i/handbacks/one"), Some(Kind::HandBack));
        assert_eq!(k("spaces/s/intents/i/from/a.b.jsonl"), Some(Kind::OwnFile));
        assert_eq!(k("spaces/s/intents/i/log/events.jsonl"), Some(Kind::Log));
        assert_eq!(k("spaces/s/intents/i/request.md"), Some(Kind::Other));
        for name in ["x.lock", "x.tmp", "x.swp"] {
            let at = |dir: &str| factory_kind(&format!("spaces/s/intents/i/{dir}/{name}"));
            assert_eq!(at("jobs"), Some(Kind::Job), "{name}");
            assert_eq!(at("handbacks"), Some(Kind::HandBack), "{name}");
            assert_eq!(at("records"), None, "{name}");
            assert_eq!(factory_kind(&format!("jobs/{name}")), Some(Kind::Job));
        }
        assert_eq!(k("spaces/log/events.jsonl"), Some(Kind::Log));
        assert_eq!(k("log/events.jsonl"), Some(Kind::Log));
        assert_eq!(k("policy.toml"), Some(Kind::Rules));
        assert_eq!(k("policy.md"), Some(Kind::Rules));
        assert_eq!(k("spaces/s/rules.md"), Some(Kind::Rules));
        assert_eq!(k("spaces/s/code/app.md"), Some(Kind::Other));
        assert_eq!(k("config.toml"), Some(Kind::Other));
        assert_eq!(k("slowness.md"), Some(Kind::Other));
    }

    #[test]
    fn a_file_the_engine_does_not_keep_is_not_its_own() {
        for p in [
            "notes.txt",
            "key",
            "records",
            "records/.hidden",
            "records/a.md.swp",
            "spaces/s/intents/i/jobs/.hidden",
            "spaces/s/intents/i/jobs/one~",
            "spaces/.s/intents/i/jobs/one",
            "spaces/s/notes.txt",
            "rules.md",
            "spaces/s/rules/team.md",
            "spaces/s/rules/rules.md",
            "spaces/s/intents/i/notes.txt",
        ] {
            assert_eq!(factory_kind(p), None, "{p}");
        }
    }

    #[test]
    fn the_rule_file_of_a_space_names_its_space() {
        let of = |path: &'static str| space_of_rules("a/factory", path);
        assert_eq!(of("a/factory/spaces/s/rules.md"), Some("s"));
        for none in [
            "factory/spaces/s/rules.md",
            "a/factory/spaces/s/policy.toml",
            "a/factory/spaces/s/rules/team.md",
            "a/factory/spaces/log/rules.md",
            "a/factory/rules.md",
            "CLAUDE.md",
        ] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn the_rules_line_names_the_rule_files() {
        assert_eq!(rules_line("title\nsandbox = true\n"), None);
        assert_eq!(
            rules_line("# Policy\nrules: AGENTS.md, docs/rules/ ../x /etc\n## a\n"),
            Some(vec!["AGENTS.md".to_string(), "docs/rules".to_string()])
        );
        assert_eq!(
            rules_line("# rules: A.md\n[exec]\n"),
            Some(vec!["A.md".to_string()])
        );
        assert_eq!(rules_line("[exec]\nrules: A.md\n"), None);
        // One path has one form.
        for odd in [
            "docs/./a.md",
            "docs//a.md",
            "./docs/a.md/",
            ".//docs/././a.md/.",
        ] {
            assert_eq!(
                rules_line(&format!("rules: {odd}\n")),
                Some(vec!["docs/a.md".to_string()]),
                "{odd}"
            );
        }
        for none in [".", "./", "docs/../a.md", "//etc", "a/./.git/x"] {
            assert_eq!(
                rules_line(&format!("rules: {none}\n")),
                Some(vec![]),
                "{none}"
            );
        }
    }

    #[test]
    fn a_path_is_spelled_as_the_disk_spells_it() {
        let of = |real: &str| in_other_case("Docs/A.md", Some(real.to_string()));
        assert_eq!(of("docs/a.md").as_deref(), Some("docs/a.md"));
        assert_eq!(of("other/a.md"), None);
        assert_eq!(in_other_case("Docs/A.md", None), None);
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("docs")).unwrap();
        assert_eq!(spelled(dir.path(), "docs"), "docs");
        assert_eq!(spelled(dir.path(), "gone"), "gone");
        // On a disk that tells the two apart nothing is there under this name.
        let is_same = dir.path().join("Docs").exists();
        assert_eq!(
            spelled(dir.path(), "Docs"),
            if is_same { "docs" } else { "Docs" }
        );
    }

    #[test]
    fn the_humans_local_settings_are_never_carried() {
        let own = Own {
            factory: "factory".to_string(),
            rules: vec![".claude".to_string()],
            installed: BTreeSet::from([".claude/settings.local.json".to_string()]),
        };
        assert_eq!(own.kind(".claude/settings.json"), Some(Kind::Rules));
        assert_eq!(own.kind(".claude/settings.local.json"), None);
    }

    #[test]
    fn the_installers_list_names_files_below_its_folder_only() {
        let text = r#"{"version": "1", "files": [{"path": "agents/a.md", "sha256": "0"},
            {"path": "../x"}, {"path": "settings.local.json"}, {"path": "/y"}]}"#;
        assert_eq!(listed(text), ["agents/a.md"]);
        assert!(listed("no list").is_empty());
    }
}
