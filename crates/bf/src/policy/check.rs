//! What a policy file says that the engine does not take as written: keys it does not know, keys it
//! no longer uses, and values outside the range the code that uses them can handle. Reading a
//! policy never stops for any of this; the range is refused only when a changed file is accepted
//! (`space::accept`), and an unknown or retired key is only named where a person looks at the policy.

use super::{Policy, REPO_SYNC_WORDS, WORK_KINDS};
use crate::strings::t;
use serde_json::{json, Value};
use toml::Table;

/// Keys that older engines read and this one ignores. Each is named once as no longer used.
const RETIRED: [(&str, &str); 1] = [("review", "scope_review")];

/// Tables whose keys are free-form: a model per kind of work, and the price table.
const FREE_FORM: [(&str, Option<&str>); 2] = [("models", None), ("budget", Some("prices"))];

const TIERS: [&str; 3] = ["cheap", "standard", "strong"];

/// The extra kinds of work that have a tier and an effort but are no directive's kind.
const EXTRA_KINDS: [&str; 3] = ["fix_designer", "knowledge_writer", "rule_proposer"];

enum Rule {
    /// A whole number of at least this much.
    AtLeast(i64),
    /// A number from the first to the second, both included.
    Between(f64, f64),
    /// A finite number that is not below zero.
    NotNegative,
    /// One of these words.
    OneOf(&'static [&'static str]),
}

/// The range of every field that has one, with where the range comes from:
/// - `limits`: a count of rounds, attempts or reviews. With 0, a unit is parked before its first round
///   or attempt (`rounds + 1 > max`), so 1 is the least that lets work happen. `idle_minutes` has no
///   range: 0 makes every running unit stuck at once, which is a working way to force the idle path.
/// - `context.max_share`: a percent of the window, which the saved share (0 to 100) is compared with.
/// - `budget.cap`: 0 means no cap (`cap <= 0` is no cap), so a negative cap would read as none.
/// - tiers: the set the plan schema takes. Efforts have no range: the engine only hands the word on, and
///   the harness has levels beyond low, medium and high.
/// - `guard.allow` and `human.transcript_match`: the two words each is compared with; any other word
///   reads as the default without a sign.
/// - `repo.sync`: `auto` or `ask`; any other word is read as `ask`, so a typo never lets the engine
///   take a step the human meant to be asked about.
fn rules() -> Vec<(String, String, Rule)> {
    let mut v: Vec<(String, String, Rule)> = Vec::new();
    for k in ["max_rounds", "max_attempts", "checkpoint_reviews"] {
        v.push(("limits".into(), k.into(), Rule::AtLeast(1)));
    }
    v.push((
        "context".into(),
        "max_share".into(),
        Rule::Between(0.0, 100.0),
    ));
    v.push(("budget".into(), "cap".into(), Rule::NotNegative));
    v.push((
        "guard".into(),
        "allow".into(),
        Rule::OneOf(&["abstain", "allow"]),
    ));
    v.push((
        "human".into(),
        "transcript_match".into(),
        Rule::OneOf(&["soft", "strict"]),
    ));
    v.push(("repo".into(), "sync".into(), Rule::OneOf(&REPO_SYNC_WORDS)));
    for k in WORK_KINDS.iter().chain(EXTRA_KINDS.iter()) {
        v.push(("tiers".into(), k.to_string(), Rule::OneOf(&TIERS)));
    }
    v
}

fn num(v: &toml::Value) -> Option<f64> {
    match v {
        toml::Value::Integer(i) => Some(*i as f64),
        toml::Value::Float(f) => Some(*f),
        _ => None,
    }
}

fn shown(v: &toml::Value) -> String {
    match v {
        toml::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn fmt_num(x: f64) -> String {
    if x.fract() == 0.0 {
        format!("{}", x as i64)
    } else {
        x.to_string()
    }
}

/// The range as a person reads it, and whether the value is outside it. A value of the wrong type is
/// left alone: the parse refuses it with its own words.
fn judge(rule: &Rule, v: &toml::Value) -> Option<String> {
    match rule {
        Rule::AtLeast(min) => match v {
            toml::Value::Integer(i) if i < min => Some(t(
                "policy.check.range.at_least",
                &[("min", &min.to_string())],
            )),
            _ => None,
        },
        Rule::Between(lo, hi) => num(v).filter(|x| x.is_nan() || x < lo || x > hi).map(|_| {
            t(
                "policy.check.range.between",
                &[("min", &fmt_num(*lo)), ("max", &fmt_num(*hi))],
            )
        }),
        Rule::NotNegative => num(v)
            .filter(|x| !x.is_finite() || *x < 0.0)
            .map(|_| t("policy.check.range.not_negative", &[])),
        Rule::OneOf(list) => match v {
            toml::Value::String(s) if !list.contains(&s.as_str()) => Some(t(
                "policy.check.range.one_of",
                &[("list", &list.join(", "))],
            )),
            _ => None,
        },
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

/// The standing targets (R-110) that the engine refuses: a name that is not a measure of the list, and a
/// bound that is not a whole number above zero.
fn targets_out_of_range(body: &Table) -> Vec<OutOfRange> {
    let mut out = Vec::new();
    for (key, v) in body {
        let range = if crate::plan::standing::direction_of(key).is_none() {
            t(
                "standing_targets.range.measure",
                &[("list", &crate::plan::standing::measure_names())],
            )
        } else if crate::plan::standing::whole_bound(v).is_none() {
            t("standing_targets.range.whole", &[])
        } else {
            continue;
        };
        out.push(OutOfRange {
            key: format!("targets.{key}"),
            value: shown(v),
            range,
        });
    }
    out
}

/// Examine the parsed table of a policy file.
pub fn examine(table: &Table) -> Findings {
    let known = known();
    let mut f = Findings::default();
    for (section, body) in table {
        if section == "targets" {
            if let toml::Value::Table(body) = body {
                f.out_of_range.extend(targets_out_of_range(body));
            }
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
            if FREE_FORM.contains(&(section.as_str(), None))
                || FREE_FORM.contains(&(section.as_str(), Some(key.as_str())))
            {
                continue;
            }
            if RETIRED.contains(&(section.as_str(), key.as_str())) {
                f.retired.push(full);
            } else if !known_body.contains_key(key) {
                f.unknown.push(full);
            } else if let Some((_, _, rule)) =
                rules().iter().find(|(s, k, _)| s == section && k == key)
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

/// The values of a file that are outside their range and that the accepted copy does not already
/// hold the same way: the ones a change would bring in.
pub fn new_out_of_range(file: &[u8], accepted: Option<&[u8]>) -> Vec<OutOfRange> {
    let old = accepted.map(examine_bytes).unwrap_or_default().out_of_range;
    examine_bytes(file)
        .out_of_range
        .into_iter()
        .filter(|o| !old.contains(o))
        .collect()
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
    fn the_old_project_fixtures_hold_only_the_retired_key() {
        for p in fixtures() {
            let f = examine_bytes(&std::fs::read(&p).unwrap());
            assert!(f.unknown.is_empty(), "{}: {:?}", p.display(), f.unknown);
            assert!(
                f.out_of_range.is_empty(),
                "{}: {:?}",
                p.display(),
                f.out_of_range
            );
            assert_eq!(f.retired, vec!["review.scope_review"], "{}", p.display());
        }
    }

    #[test]
    fn unknown_keys_are_named_in_full_and_free_form_tables_are_not() {
        let f = examine_bytes(
            b"[limits]\nmax_roundz = 2\n[nothing]\nx = 1\n[models.builder]\nclaude = \"m\"\n[budget.prices.m]\ninput = 1.0\n",
        );
        assert_eq!(f.unknown, vec!["limits.max_roundz", "nothing"]);
        assert!(f.retired.is_empty() && f.out_of_range.is_empty());
    }

    #[test]
    fn each_range_is_judged() {
        let bad = examine_bytes(
            b"[limits]\nmax_rounds = 0\n[context]\nmax_share = 101\n[budget]\ncap = -1.0\n[tiers]\nbuilder = \"huge\"\n[guard]\nallow = \"yes\"\n[human]\ntranscript_match = \"hard\"\n[repo]\nsync = \"sometimes\"\n",
        );
        let keys: Vec<&str> = bad.out_of_range.iter().map(|o| o.key.as_str()).collect();
        for k in [
            "limits.max_rounds",
            "context.max_share",
            "budget.cap",
            "tiers.builder",
            "guard.allow",
            "human.transcript_match",
            "repo.sync",
        ] {
            assert!(keys.contains(&k), "{k}: {keys:?}");
        }
        let edge = examine_bytes(
            b"[limits]\nmax_rounds = 1\nidle_minutes = 0\n[efforts]\nbuilder = \"xhigh\"\n[context]\nmax_share = 0\nmax_age_seconds = 0\n[budget]\ncap = 0\nunknown_limit = 0\n[review]\njudge_scope_percent = 500\njudge_chain_waves = 0\n[absent]\njudge_releases = 0\n",
        );
        assert!(edge.is_empty(), "{edge:?}");
    }

    #[test]
    fn a_value_the_accepted_copy_already_holds_is_not_new() {
        let file = b"[limits]\nmax_attempts = 0\n";
        assert!(new_out_of_range(file, Some(file)).is_empty());
        assert_eq!(
            new_out_of_range(file, Some(b"[limits]\nmax_attempts = 5\n")).len(),
            1
        );
        assert_eq!(new_out_of_range(file, None).len(), 1);
    }
}
