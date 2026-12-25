//! What a policy file says that the engine does not take as written: keys it does not know, keys it
//! no longer uses, and values outside the range the code that uses them can handle. Reading a
//! policy never stops for any of this; the range is refused only when a changed file is accepted
//! (`space::accept`), and an unknown or retired key is only named where a person looks at the policy.

use super::{Policy, REPO_SYNC_WORDS};
use crate::strings::t;
use serde_json::{json, Value};
use toml::Table;

/// Sections that older engines read and this one ignores. Each is named once as no longer used.
const RETIRED_SECTIONS: [&str; 14] = [
    "limits",
    "context",
    "disk",
    "tiers",
    "efforts",
    "models",
    "budget",
    "review",
    "unit_checks",
    "ledger",
    "gates",
    "roles",
    "rules",
    "targets",
];

/// The same for single keys of a section that is still read.
const RETIRED: [(&str, &str); 12] = [
    ("exec", "compile_cache"),
    ("evidence", "max_attach_bytes"),
    ("guard", "protected_extra"),
    ("absent", "deny_tools"),
    ("absent", "judge_turns"),
    ("absent", "stop_guard"),
    ("absent", "judge_findings"),
    ("absent", "judge_fix"),
    ("absent", "judge_release_units"),
    ("absent", "judge_release_reviews"),
    ("absent", "judge_release_fixes"),
    ("absent", "judge_releases"),
];

/// The words a field may hold.
struct OneOf(&'static [&'static str]);

/// The range of every field that has one:
/// - `guard.allow` and `human.transcript_match`: the two words each is compared with; any other word
///   reads as the default without a sign.
/// - `repo.sync`: `auto` or `ask`; any other word is read as `ask`, so a typo never lets the engine
///   take a step the human meant to be asked about.
const RULES: [(&str, &str, OneOf); 3] = [
    ("guard", "allow", OneOf(&["abstain", "allow"])),
    ("human", "transcript_match", OneOf(&["soft", "strict"])),
    ("repo", "sync", OneOf(&REPO_SYNC_WORDS)),
];

fn shown(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The range as a person reads it, when the value is outside it. A value of the wrong type is left alone.
fn judge(rule: &OneOf, v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) if !rule.0.contains(&s.as_str()) => Some(t(
            "policy.check.range.one_of",
            &[("list", &rule.0.join(", "))],
        )),
        _ => None,
    }
}

/// One value outside its range.
#[derive(Clone, Debug, PartialEq)]
pub struct OutOfRange {
    pub key: String,
    pub value: String,
    pub range: String,
}

/// What a policy table holds that is not taken as written.
#[derive(Clone, Debug, Default)]
pub struct Findings {
    /// Full names (`section.key`, or the section alone) the engine does not know.
    pub unknown: Vec<String>,
    /// Full names of keys that are no longer used.
    pub retired: Vec<String>,
    pub out_of_range: Vec<OutOfRange>,
}

impl Findings {
    pub fn is_empty(&self) -> bool {
        self.unknown.is_empty() && self.retired.is_empty() && self.out_of_range.is_empty()
    }

    pub fn json(&self) -> Value {
        json!({
            "unknown_keys": self.unknown,
            "retired_keys": self.retired,
            "out_of_range": self.out_of_range.iter()
                .map(|o| json!({"key": o.key, "value": o.value, "range": o.range}))
                .collect::<Vec<_>>(),
        })
    }

    /// The lines a person reads; none when there is nothing to say.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.unknown.is_empty() {
            out.push(t("policy.check.unknown.head", &[]));
            out.extend(self.unknown.iter().map(|k| format!("  {k}")));
        }
        for k in &self.retired {
            out.push(t("policy.check.retired", &[("key", k)]));
        }
        if !self.out_of_range.is_empty() {
            out.push(t("policy.check.range.head", &[]));
            out.extend(self.out_of_range.iter().map(item));
        }
        out
    }
}

/// One out-of-range value as a line.
pub fn item(o: &OutOfRange) -> String {
    t(
        "policy.check.range.item",
        &[("key", &o.key), ("value", &o.value), ("range", &o.range)],
    )
}

/// The keys the engine knows: those a default policy serializes to.
fn known() -> Table {
    toml::Value::try_from(Policy::default())
        .ok()
        .and_then(|v| match v {
            toml::Value::Table(t) => Some(t),
            _ => None,
        })
        .unwrap_or_default()
}

/// Examine the parsed table of a policy file.
pub fn examine(table: &Table) -> Findings {
    let known = known();
    let mut f = Findings::default();
    for (section, body) in table {
        if RETIRED_SECTIONS.contains(&section.as_str()) {
            f.retired.push(section.clone());
            continue;
        }
        let Some(known_body) = known.get(section) else {
            f.unknown.push(section.clone());
            continue;
        };
        let (toml::Value::Table(body), toml::Value::Table(known_body)) = (body, known_body) else {
            continue;
        };
        for (key, v) in body {
            let full = format!("{section}.{key}");
            if RETIRED.contains(&(section.as_str(), key.as_str())) {
                f.retired.push(full);
            } else if !known_body.contains_key(key) {
                f.unknown.push(full);
            } else if let Some((_, _, rule)) =
                RULES.iter().find(|(s, k, _)| s == section && k == key)
            {
                if let Some(range) = judge(rule, v) {
                    f.out_of_range.push(OutOfRange {
                        key: full,
                        value: shown(v),
                        range,
                    });
                }
            }
        }
    }
    f
}

/// Parse and examine the bytes of a file; nothing for a file that is not a table.
pub fn examine_bytes(b: &[u8]) -> Findings {
    toml::from_str::<Table>(&String::from_utf8_lossy(b))
        .map(|t| examine(&t))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> Vec<std::path::PathBuf> {
        let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        let mut v = Vec::new();
        for d in ["old_project", "old_project_fix", "old_project_flight"] {
            let d = base.join(d);
            v.push(d.join("project/factory/policy.toml"));
            for e in std::fs::read_dir(d.join("state")).unwrap() {
                v.push(e.unwrap().path().join("policy.accepted.toml"));
            }
        }
        v
    }

    #[test]
    fn the_shipped_default_is_clean() {
        let f =
            examine_bytes(super::super::default_policy_text("/usr/bin", "/usr/bin/git").as_bytes());
        assert!(f.is_empty(), "{f:?}");
    }

    #[test]
    fn the_old_project_fixtures_hold_only_keys_that_are_known_or_retired() {
        for p in fixtures() {
            let f = examine_bytes(&std::fs::read(&p).unwrap());
            assert!(f.unknown.is_empty(), "{}: {:?}", p.display(), f.unknown);
            assert!(
                f.out_of_range.is_empty(),
                "{}: {:?}",
                p.display(),
                f.out_of_range
            );
            for k in ["limits", "roles", "review", "evidence.max_attach_bytes"] {
                assert!(f.retired.iter().any(|r| r == k), "{}: {k}", p.display());
            }
        }
    }

    #[test]
    fn unknown_keys_are_named_in_full_and_a_section_of_before_is_named_once() {
        let f = examine_bytes(
            b"[human]\nsession = []\n[nothing]\nx = 1\n[limits]\nmax_rounds = 0\n[absent]\ndeny_tools = [\"Bash\"]\njudge_fix = true\n",
        );
        assert_eq!(f.unknown, vec!["human.session", "nothing"]);
        assert_eq!(
            f.retired,
            vec!["absent.deny_tools", "absent.judge_fix", "limits"]
        );
        assert!(f.out_of_range.is_empty());
    }

    #[test]
    fn each_range_is_judged() {
        let bad = examine_bytes(
            b"[guard]\nallow = \"yes\"\n[human]\ntranscript_match = \"hard\"\n[repo]\nsync = \"sometimes\"\n",
        );
        let keys: Vec<&str> = bad.out_of_range.iter().map(|o| o.key.as_str()).collect();
        assert_eq!(keys, ["guard.allow", "human.transcript_match", "repo.sync"]);
    }
}
