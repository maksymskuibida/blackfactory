//! The harness check (spec 7.2): what is installed in a project's `.claude` folder against what this
//! engine ships. The check changes nothing; updating the harness is the installer's work. The shipped set
//! is handed in as data, so the build can embed it and a test can make its own.

use serde_json::Value;
use std::path::Path;

/// One hook entry the harness is meant to have in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookWant {
    pub event: String,
    pub matcher: String,
    pub command: String,
}

/// What the engine ships.
#[derive(Debug, Clone, Default)]
pub struct Shipped {
    /// Files under `.claude`: path relative to it, and the bytes.
    pub files: Vec<(String, Vec<u8>)>,
    pub hooks: Vec<HookWant>,
    pub allow: Vec<String>,
    /// The status line command, if the harness sets one.
    pub status_line: Option<String>,
    /// Files of an older harness that must no longer be installed.
    pub retired: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    pub missing: Vec<String>,
    pub differs: Vec<String>,
    pub retired_present: Vec<String>,
    pub hooks_missing: Vec<HookWant>,
    pub allow_missing: Vec<String>,
    pub status_line_missing: bool,
    /// `settings.json` is there and parses; false makes every hook and allow rule missing.
    pub settings_readable: bool,
}

impl Report {
    pub fn current(&self) -> bool {
        self.missing.is_empty()
            && self.differs.is_empty()
            && self.retired_present.is_empty()
            && self.hooks_missing.is_empty()
            && self.allow_missing.is_empty()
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

/// Compares the installed `.claude` folder with the shipped set.
pub fn check(shipped: &Shipped, claude_dir: &Path) -> Report {
    let mut r = Report::default();
    for (rel, bytes) in &shipped.files {
        match std::fs::read(claude_dir.join(rel)) {
            Ok(have) if &have == bytes => {}
            Ok(_) => r.differs.push(rel.clone()),
            Err(_) => r.missing.push(rel.clone()),
        }
    }
    for rel in &shipped.retired {
        if claude_dir.join(rel).exists() {
            r.retired_present.push(rel.clone());
        }
    }
    let settings: Option<Value> = std::fs::read_to_string(claude_dir.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    r.settings_readable = settings.is_some();
    let empty = Value::Null;
    let s = settings.as_ref().unwrap_or(&empty);
    let (have_hooks, have_allow, have_status) = wants_from_fragment(s);
    for want in &shipped.hooks {
        if !have_hooks.contains(want) {
            r.hooks_missing.push(want.clone());
        }
    }
    for a in &shipped.allow {
        if !have_allow.contains(a) {
            r.allow_missing.push(a.clone());
        }
    }
    r.status_line_missing = shipped.status_line.is_some() && have_status != shipped.status_line;
    r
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
                ("skills/main/SKILL.md".into(), b"main skill".to_vec()),
                ("agents/judge.md".into(), b"judge".to_vec()),
            ],
            hooks,
            allow,
            status_line,
            retired: vec!["skills/factory/SKILL.md".into()],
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
            command: "bf hook ask-answer".into()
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
}
