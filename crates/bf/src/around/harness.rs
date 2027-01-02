//! The harness check: what is installed in a project's `.claude` folder against what this
//! engine ships. The check changes nothing; updating the harness is the installer's work. The shipped set
//! is handed in as data, so the build can embed it and a test can make its own.

use crate::base::shipped::{an_earlier_release_had, data};
use serde_json::Value;
use std::path::Path;

/// One hook entry the harness is meant to have in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookWant {
    pub event: String,
    pub matcher: String,
    pub command: String,
    /// The time limit in seconds, when the entry names one.
    pub timeout: Option<u64>,
}

/// What the engine ships.
#[derive(Debug, Clone, Default)]
pub struct Shipped {
    /// Files under `.claude`: path relative to it, and the SHA-256 of the content, as hex.
    pub files: Vec<(String, String)>,
    /// The agent files among them with their text. The human sets the model and the effort of a role, so a file that
    /// differs in those lines of its head alone is current.
    pub agents: Vec<(String, String)>,
    pub hooks: Vec<HookWant>,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    /// The status line command, if the harness sets one.
    pub status_line: Option<String>,
    /// Files of an older harness that must no longer be installed: path relative to `.claude`, and the SHA-256
    /// of every content the factory shipped at it.
    pub retired: Vec<(String, Vec<String>)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub missing: Vec<String>,
    pub differs: Vec<String>,
    /// Those of the lists around this one that somebody changed by hand, so that their content is of no release, or deleted
    /// after an install.
    pub by_hand: Vec<String>,
    /// Files changed by hand that the human wants to keep, by the installer's list, while the shipped file is the one
    /// they decided about.
    pub kept: Vec<String>,
    pub retired_present: Vec<String>,
    /// The files of the old panel that are not as the factory wrote them. The installer leaves that whole folder, and the
    /// copy in it wins over the installed plugin.
    pub old_panel: Vec<String>,
    pub hooks_missing: Vec<HookWant>,
    /// Hooks that are wired with a shorter time limit than wanted, each with the limit it has.
    pub hooks_short: Vec<(HookWant, u64)>,
    pub allow_missing: Vec<String>,
    pub deny_missing: Vec<String>,
    pub status_line_missing: bool,
    /// The project has a status line of its own, which the installer keeps.
    pub status_line_kept: bool,
    /// `settings.json` is there and parses; false makes every hook and allow rule missing unless
    /// `settings.local.json` holds them.
    pub settings_readable: bool,
}

impl Report {
    /// Whether everything is as this engine ships it, or as the human wants it.
    pub fn current(&self) -> bool {
        self.old_panel.is_empty() && self.needs_no_update()
    }

    /// Whether the installer has nothing to bring. An old panel that it leaves is not for it to settle.
    pub fn needs_no_update(&self) -> bool {
        self.missing.is_empty()
            && self.differs.is_empty()
            && self.retired_present.is_empty()
            && self.hooks_missing.is_empty()
            && self.hooks_short.is_empty()
            && self.allow_missing.is_empty()
            && self.deny_missing.is_empty()
            && !self.status_line_missing
            && self.settings_readable
    }
}

/// Reads the wanted hooks, allow rules and status line out of the settings fragment the harness ships.
pub fn wants_from_fragment(fragment: &Value) -> (Vec<HookWant>, Vec<String>, Option<String>) {
    let mut hooks = Vec::new();
    for (event, groups) in fragment["hooks"].as_object().into_iter().flatten() {
        for g in groups.as_array().into_iter().flatten() {
            let matcher = g["matcher"].as_str().unwrap_or("").to_string();
            for h in g["hooks"].as_array().into_iter().flatten() {
                if let Some(c) = h["command"].as_str() {
                    hooks.push(HookWant {
                        event: event.clone(),
                        matcher: matcher.clone(),
                        command: c.to_string(),
                        timeout: h["timeout"].as_u64(),
                    });
                }
            }
        }
    }
    let allow = fragment["permissions"]["allow"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(String::from))
        .collect();
    let status = fragment["statusLine"]["command"].as_str().map(String::from);
    (hooks, allow, status)
}

/// The deny rules of the settings fragment.
pub fn denies(fragment: &Value) -> Vec<String> {
    fragment["permissions"]["deny"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(String::from))
        .collect()
}

/// The entries of the installer's list for the files that it wrote or left.
fn listed(claude_dir: &Path) -> Vec<Value> {
    let list: Value = std::fs::read_to_string(claude_dir.join(".bf-harness"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let all = list["files"].as_array().into_iter().flatten();
    all.filter(|e| e["sha256"].is_string()).cloned().collect()
}

/// The hash by which the content of a file is known: the model and the effort of an agent file do not count.
fn known_by(rel: &str, have: &[u8]) -> String {
    use crate::context::caller::judge::without_settings;
    match rel.starts_with("agents/") {
        true => {
            let text = without_settings(&String::from_utf8_lossy(have));
            crate::util::sha256_hex(text.as_bytes())
        }
        false => crate::util::sha256_hex(have),
    }
}

/// Whether a folder on the way from `.claude` to the file is a link. What lies behind it is not the factory's.
fn behind_a_link(claude_dir: &Path, rel: &str) -> bool {
    let above = Path::new(rel).ancestors().skip(1);
    above
        .filter(|dir| !dir.as_os_str().is_empty())
        .any(|dir| claude_dir.join(dir).is_symlink())
}

/// The bytes of a file. Anything else, such as a named pipe, is never opened: that would wait for a writer.
fn file_at(path: &Path) -> Option<Vec<u8>> {
    path.is_file().then(|| std::fs::read(path).ok()).flatten()
}

/// Where the installer put the panel before it was a plugin.
const OLD_PANEL: &str = "skills/factory-panel";

/// What the folder of the old panel holds that is not as the factory wrote it: a changed file, a link or a named pipe. The installer then
/// leaves the whole folder, so nothing in it waits for an update. A copy that the installer kept does not count.
fn changed_in_old_panel(shipped: &Shipped, claude_dir: &Path) -> Vec<String> {
    let mut changed = Vec::new();
    let is_copy = |name: &str| {
        let numbered = name
            .rsplit_once('.')
            .filter(|(_, n)| n.bytes().all(|b| b.is_ascii_digit()));
        name.ends_with(".bak") || numbered.is_some_and(|(rest, _)| rest.ends_with(".bak"))
    };
    let mut stack = vec![OLD_PANEL.to_string()];
    while let Some(rel) = stack.pop() {
        let path = claude_dir.join(&rel);
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            let inside = std::fs::read_dir(&path).into_iter().flatten().flatten();
            stack.extend(inside.map(|e| format!("{rel}/{}", e.file_name().to_string_lossy())));
            continue;
        }
        let name = rel.rsplit('/').next().unwrap_or_default();
        if !meta.is_symlink() && (name == ".DS_Store" || is_copy(name)) {
            continue;
        }
        let Some(have) = file_at(&path) else {
            changed.push(rel);
            continue;
        };
        let hash = crate::util::sha256_hex(&have);
        let mut retired = shipped.retired.iter();
        let is_shipped = retired.any(|(p, hashes)| *p == rel && hashes.contains(&hash))
            || an_earlier_release_had(&rel, &hash);
        if meta.is_symlink() || !is_shipped {
            changed.push(rel);
        }
    }
    changed.sort();
    changed
}

/// A settings file as JSON. An editor may have put a byte order mark before it, which is no part of the text.
fn settings_at(file: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Whether the settings of the folder run a hook of `bf`.
pub fn runs_a_bf_hook(claude_dir: &Path) -> bool {
    ["settings.json", "settings.local.json"].iter().any(|name| {
        let settings = settings_at(&claude_dir.join(name)).unwrap_or_default();
        wants_from_fragment(&settings).0.iter().any(|h| {
            let program = h.command.split_whitespace().next().unwrap_or("");
            Path::new(program).file_name().is_some_and(|n| n == "bf")
        })
    })
}

/// Whether an installed agent file differs from the shipped one only in what the human sets.
fn only_set_by_the_human(shipped: &Shipped, rel: &str, have: &[u8]) -> bool {
    use crate::context::caller::judge::without_settings;
    let have = String::from_utf8_lossy(have);
    let of_role = shipped.agents.iter().find(|(p, _)| p == rel);
    of_role.is_some_and(|(_, text)| without_settings(text) == without_settings(&have))
}

/// Compares the installed `.claude` folder with the shipped set.
pub fn check(shipped: &Shipped, claude_dir: &Path) -> Report {
    let mut r = Report::default();
    let listed = listed(claude_dir);
    // The human decided to keep this very text in place of this very shipped one.
    let is_kept = |rel: &str, hash: &str, have: Option<&[u8]>| {
        let of_role = shipped.agents.iter().find(|(p, _)| p == rel);
        let hash = of_role.map_or(hash.to_string(), |(_, text)| known_by(rel, text.as_bytes()));
        let have = have.map_or(String::new(), |have| known_by(rel, have));
        let mut all = listed.iter().filter(|e| e["path"] == rel);
        all.any(|e| e["kept"] == hash.as_str() && e["kept_text"] == have.as_str())
    };
    for (rel, hash) in &shipped.files {
        match file_at(&claude_dir.join(rel)) {
            Some(have) if &crate::util::sha256_hex(&have) == hash => {}
            Some(have) if only_set_by_the_human(shipped, rel, &have) => {}
            Some(have) if is_kept(rel, hash, Some(&have)) => r.kept.push(rel.clone()),
            Some(have) => {
                if !an_earlier_release_had(rel, &known_by(rel, &have)) {
                    r.by_hand.push(rel.clone());
                }
                r.differs.push(rel.clone());
            }
            None if is_kept(rel, hash, None) => r.kept.push(rel.clone()),
            None => {
                // The installer put it there, so somebody deleted it.
                if listed.iter().any(|e| e["path"] == rel.as_str()) {
                    r.by_hand.push(rel.clone());
                }
                r.missing.push(rel.clone());
            }
        }
    }
    // A file at the path of an older harness is the factory's only when the installer says it wrote it, or its
    // content is one the factory shipped. Any other is the project's own.
    r.old_panel = changed_in_old_panel(shipped, claude_dir);
    for (rel, hashes) in &shipped.retired {
        if !r.old_panel.is_empty() && Path::new(rel).starts_with(OLD_PANEL) {
            continue;
        }
        let Some(have) = file_at(&claude_dir.join(rel)) else {
            continue;
        };
        if behind_a_link(claude_dir, rel) {
            continue;
        }
        // An agent file is still the factory's when the human set nothing in it but the model or the effort.
        let is_shipped = hashes.contains(&crate::util::sha256_hex(&have))
            || an_earlier_release_had(rel, &known_by(rel, &have));
        if is_shipped || listed.iter().any(|e| e["path"] == rel.as_str()) {
            r.retired_present.push(rel.clone());
            if !is_shipped {
                r.by_hand.push(rel.clone());
            }
        }
    }
    let read = |name: &str| settings_at(&claude_dir.join(name));
    let settings = read("settings.json");
    r.settings_readable = settings.is_some();
    // What the project's own `settings.local.json` wires counts as installed too.
    let local = read("settings.local.json");
    let mut have_hooks = Vec::new();
    let mut have_allow = Vec::new();
    let mut have_status: Vec<String> = Vec::new();
    let mut have_deny = Vec::new();
    for s in [settings.as_ref(), local.as_ref()].into_iter().flatten() {
        let (h, a, st) = wants_from_fragment(s);
        have_deny.extend(denies(s));
        have_hooks.extend(h);
        have_allow.extend(a);
        have_status.extend(st);
    }
    for want in &shipped.hooks {
        let wired: Vec<&HookWant> = have_hooks
            .iter()
            .filter(|h| {
                (&h.event, &h.matcher, &h.command) == (&want.event, &want.matcher, &want.command)
            })
            .collect();
        // An entry that names no limit has the harness's own, which is long.
        let short = |h: &HookWant| want.timeout.zip(h.timeout).filter(|(w, t)| t < w);
        if wired.is_empty() {
            r.hooks_missing.push(want.clone());
        } else if wired.iter().all(|h| short(h).is_some()) {
            let have = wired.iter().filter_map(|h| h.timeout).max().unwrap_or(0);
            r.hooks_short.push((want.clone(), have));
        }
    }
    for a in &shipped.allow {
        if !have_allow.contains(a) {
            r.allow_missing.push(a.clone());
        }
    }
    for d in &shipped.deny {
        if !have_deny.contains(d) {
            r.deny_missing.push(d.clone());
        }
    }
    let wanted = shipped
        .status_line
        .as_ref()
        .is_some_and(|want| !have_status.contains(want));
    r.status_line_kept = wanted && !have_status.is_empty();
    r.status_line_missing = wanted && have_status.is_empty();
    // What the human keeps in the settings is no gap, entry by entry and with the very value they kept.
    let of_settings = listed.iter().find(|e| e["path"] == "settings.json");
    let decided: Vec<Vec<&str>> = of_settings
        .and_then(|e| e["kept_entries"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.as_array()?.iter().filter_map(Value::as_str).collect()))
        .collect();
    let is_decided = |name: &[&str]| decided.iter().any(|d| d == name);
    let gaps = |r: &Report| {
        r.hooks_missing.len()
            + r.hooks_short.len()
            + r.allow_missing.len()
            + r.deny_missing.len()
            + usize::from(r.status_line_missing)
    };
    let before = gaps(&r);
    r.hooks_missing.retain(|want| {
        let (event, command) = (want.event.as_str(), want.command.as_str());
        // A changed matcher or command counts only while the hook is still there as it was kept.
        let still_there = have_hooks
            .iter()
            .filter(|h| h.event == want.event)
            .any(|h| {
                let same = h.command == want.command;
                let matcher = is_decided(&["matcher", event, command, &h.matcher]);
                let other = is_decided(&["command", event, command, &h.command]);
                (same && matcher) || (other && (matcher || h.matcher == want.matcher))
            });
        !still_there && !is_decided(&["hook", event, command])
    });
    r.hooks_short.retain(|(want, have)| {
        !is_decided(&["timeout", &want.event, &want.command, &have.to_string()])
    });
    r.allow_missing.retain(|rule| !is_decided(&["allow", rule]));
    r.deny_missing.retain(|rule| !is_decided(&["deny", rule]));
    r.status_line_missing &= !is_decided(&["statusLine"]);
    if !decided.is_empty() && !claude_dir.join("settings.json").exists() {
        r.settings_readable = true;
    }
    if gaps(&r) < before {
        r.kept.push("settings.json".into());
    }
    r
}

/// The set this binary ships, as the build listed it.
pub(crate) fn shipped() -> Shipped {
    let fragment: serde_json::Value = serde_json::from_str(data::FRAGMENT).unwrap_or_default();
    let (hooks, allow, status_line) = wants_from_fragment(&fragment);
    Shipped {
        files: data::FILES
            .iter()
            .map(|(p, h)| (p.to_string(), h.to_string()))
            .collect(),
        agents: data::AGENTS
            .iter()
            .map(|(p, text)| (p.to_string(), text.to_string()))
            .collect(),
        hooks,
        allow,
        deny: denies(&fragment),
        status_line,
        retired: data::RETIRED
            .iter()
            .map(|(p, hs)| (p.to_string(), hs.iter().map(|h| h.to_string()).collect()))
            .collect(),
    }
}

/// Whether the harness under `root` is behind what this engine ships. A harness is installed there when the
/// installer left its list, when the settings run a hook of `bf`, or when a file of an older harness is there.
/// Any other folder has no harness to be behind.
pub(crate) fn out_of_date(root: &std::path::Path) -> bool {
    let dir = root.join(".claude");
    let report = check(&shipped(), &dir);
    let installed = dir.join(".bf-harness").is_file()
        || runs_a_bf_hook(&dir)
        || !report.retired_present.is_empty();
    installed && !report.needs_no_update()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("bf-harness-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn fragment() -> Value {
        json!({
            "statusLine": {"type": "command", "command": "bf progress"},
            "permissions": {"allow": ["Bash(bf status *)", "Bash(bf next *)"]},
            "hooks": {
                "Stop": [{"hooks": [{"type": "command", "command": "bf hook stop"}]}],
                "PostToolUse": [{"matcher": "AskUserQuestion", "hooks": [{"command": "bf hook ask-answer"}]}]
            }
        })
    }

    fn shipped() -> Shipped {
        let (hooks, allow, status_line) = wants_from_fragment(&fragment());
        Shipped {
            files: vec![
                (
                    "skills/main/SKILL.md".into(),
                    crate::util::sha256_hex(b"main skill"),
                ),
                ("agents/judge.md".into(), crate::util::sha256_hex(b"judge")),
            ],
            agents: vec![("agents/judge.md".into(), "judge".into())],
            hooks,
            allow,
            deny: denies(&fragment()),
            status_line,
            retired: vec![(
                "skills/factory/SKILL.md".into(),
                vec![crate::util::sha256_hex(b"old")],
            )],
        }
    }

    fn install(d: &Path, settings: &Value) {
        std::fs::create_dir_all(d.join("skills/main")).unwrap();
        std::fs::create_dir_all(d.join("agents")).unwrap();
        std::fs::write(d.join("skills/main/SKILL.md"), "main skill").unwrap();
        std::fs::write(d.join("agents/judge.md"), "judge").unwrap();
        std::fs::write(d.join("settings.json"), settings.to_string()).unwrap();
    }

    #[test]
    fn the_wants_are_read_from_the_fragment() {
        let (hooks, allow, status) = wants_from_fragment(&fragment());
        assert_eq!(hooks.len(), 2);
        assert!(hooks.contains(&HookWant {
            event: "PostToolUse".into(),
            matcher: "AskUserQuestion".into(),
            command: "bf hook ask-answer".into(),
            timeout: None,
        }));
        assert_eq!(allow.len(), 2);
        assert_eq!(status.as_deref(), Some("bf progress"));
    }

    #[test]
    fn a_folder_that_holds_all_of_it_is_current() {
        let d = dir("current");
        install(&d, &fragment());
        let r = check(&shipped(), &d);
        assert!(r.current(), "{r:?}");
    }

    #[test]
    fn a_missing_a_changed_and_a_retired_file_are_named() {
        let d = dir("files");
        install(&d, &fragment());
        std::fs::remove_file(d.join("agents/judge.md")).unwrap();
        std::fs::write(d.join("skills/main/SKILL.md"), "edited").unwrap();
        std::fs::create_dir_all(d.join("skills/factory")).unwrap();
        std::fs::write(d.join("skills/factory/SKILL.md"), "old").unwrap();
        let r = check(&shipped(), &d);
        assert_eq!(r.missing, vec!["agents/judge.md"]);
        assert_eq!(r.differs, vec!["skills/main/SKILL.md"]);
        assert_eq!(r.retired_present, vec!["skills/factory/SKILL.md"]);
        assert!(!r.current());
    }

    #[test]
    fn a_hook_a_rule_and_a_status_line_missing_from_the_settings_are_named() {
        let d = dir("settings");
        install(
            &d,
            &json!({"permissions": {"allow": ["Bash(bf status *)"]},
                    "hooks": {"Stop": [{"hooks": [{"command": "bf hook stop"}]}]}}),
        );
        let r = check(&shipped(), &d);
        assert_eq!(r.hooks_missing.len(), 1);
        assert_eq!(r.hooks_missing[0].event, "PostToolUse");
        assert_eq!(r.allow_missing, vec!["Bash(bf next *)"]);
        assert!(r.status_line_missing);
    }

    #[test]
    fn a_hook_with_another_matcher_is_not_the_same_hook() {
        let d = dir("matcher");
        let mut f = fragment();
        f["hooks"]["PostToolUse"][0]["matcher"] = json!("Other");
        install(&d, &f);
        let r = check(&shipped(), &d);
        assert_eq!(r.hooks_missing.len(), 1);
    }

    #[test]
    fn no_folder_and_no_settings_are_reported_not_a_failure() {
        let d = dir("none").join("nothing");
        let r = check(&shipped(), &d);
        assert_eq!(r.missing.len(), 2);
        assert!(!r.settings_readable);
        assert_eq!(r.hooks_missing.len(), 2);
        assert!(!r.current());
        let d2 = dir("broken");
        std::fs::write(d2.join("settings.json"), "{ not json").unwrap();
        assert!(!check(&shipped(), &d2).settings_readable);
    }

    #[test]
    fn a_hook_wired_in_the_local_settings_counts() {
        let d = dir("local");
        install(&d, &json!({}));
        std::fs::write(d.join("settings.local.json"), fragment().to_string()).unwrap();
        let r = check(&shipped(), &d);
        assert!(r.current(), "{r:?}");
    }

    #[test]
    fn a_status_line_of_the_projects_own_is_a_note_and_a_lost_deny_rule_is_named() {
        let d = dir("own-line");
        let mut f = fragment();
        f["statusLine"]["command"] = json!("my-line");
        install(&d, &f);
        let mut want = shipped();
        let r = check(&want, &d);
        assert!(r.current() && r.status_line_kept, "{r:?}");
        want.deny = vec!["Read(/x/**)".into()];
        let r = check(&want, &d);
        assert_eq!(r.deny_missing, ["Read(/x/**)"]);
        assert!(!r.current());
    }
}
