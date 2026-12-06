//! Record kinds, ID prefixes and field validation.

use crate::refusal::{refuse_owned, R};
use crate::strings;
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    Str,
    Int,
    Bool,
    StrList,
    /// A list of IDs; the string names the allowed prefixes ("" = any designed kind).
    Ids(&'static str),
    /// One ID with the allowed prefix.
    Id(&'static str),
    Tables,
    Any,
}

pub struct Field {
    pub name: &'static str,
    pub ty: Ty,
    pub required: bool,
    pub allowed: &'static [&'static str],
}

const fn f(name: &'static str, ty: Ty, required: bool) -> Field {
    Field {
        name,
        ty,
        required,
        allowed: &[],
    }
}
const fn fe(name: &'static str, ty: Ty, required: bool, allowed: &'static [&'static str]) -> Field {
    Field {
        name,
        ty,
        required,
        allowed,
    }
}

pub const LABELS: &[&str] = &["critical", "high", "medium", "low", "core", "main", "minor"];

/// The interface kinds a screen can have.
pub const INTERFACES: &[&str] = &["web", "mobile", "desktop", "terminal", "voice", "api"];
/// Who made a decision: the human, or the agent by itself (D-20).
pub const MAKERS: &[&str] = &["human", "agent"];
/// The stage a decision was made in.
pub const DECISION_STAGES: &[&str] = &[
    "idea",
    "requirements",
    "ui",
    "architecture",
    "plan",
    "build",
];

/// The gates a finding of a review can belong to.
pub const FINDING_GATES: &[&str] = &[
    "idea",
    "requirements",
    "ui",
    "architecture",
    "legal",
    "plan",
];
/// The stages a finding can ask to be redone.
pub const FINDING_ASKS: &[&str] = &[
    "requirements",
    "ui",
    "architecture",
    "legal",
    "plan",
    "security",
];

pub struct Kind {
    pub name: &'static str,
    pub prefix: &'static str,
    pub designed: bool,
    pub fields: &'static [Field],
}

macro_rules! design_fields {
    ($($extra:expr),*) => {
        &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            fe("label", Ty::Str, false, LABELS),
            f("links", Ty::Ids(""), false),
            $($extra),*
        ]
    };
}

pub static KINDS: &[Kind] = &[
    Kind {
        name: "requirement",
        prefix: "R",
        designed: true,
        fields: design_fields!(f("acceptance", Ty::StrList, false)),
    },
    Kind {
        name: "component",
        prefix: "C",
        designed: true,
        fields: design_fields!(),
    },
    Kind {
        name: "screen",
        prefix: "S",
        designed: true,
        fields: design_fields!(fe("interface", Ty::Str, false, INTERFACES)),
    },
    Kind {
        name: "journey",
        prefix: "J",
        designed: true,
        fields: design_fields!(f("steps", Ty::StrList, false)),
    },
    Kind {
        name: "target",
        prefix: "T",
        designed: true,
        fields: design_fields!(f("measure", Ty::Str, false)),
    },
    Kind {
        name: "threat",
        prefix: "TH",
        designed: true,
        fields: design_fields!(
            f("protects", Ty::Str, true),
            f("attack", Ty::Str, true),
            f("mitigation", Ty::Str, true)
        ),
    },
    Kind {
        name: "decision",
        prefix: "D",
        designed: true,
        fields: design_fields!(
            f("chosen", Ty::Str, false),
            f("rejected", Ty::Str, false),
            fe("maker", Ty::Str, false, MAKERS),
            fe("stage", Ty::Str, false, DECISION_STAGES)
        ),
    },
    Kind {
        name: "idea",
        prefix: "I",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            f("links", Ty::Ids(""), false),
        ],
    },
    Kind {
        name: "unit",
        prefix: "U",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            f("delivers", Ty::Ids(""), true),
            f("depends_on", Ty::Ids("U"), false),
            f("files", Ty::StrList, true),
            f("repo", Ty::Str, false),
            f("checkpoint", Ty::Id("K"), true),
            f("estimate", Ty::Int, false),
            fe("tier", Ty::Str, false, &["cheap", "standard", "strong"]),
            // R-76: a unit may replace the checks every unit must pass (an empty list means none),
            // with a reason. Each entry is a table with a `name` and a `command`.
            f("own_checks", Ty::Tables, false),
            f("own_checks_reason", Ty::Str, false),
            // D-59: the command that runs the tests the unit's files can affect, in the suite's place; or
            // the sentence that says why the unit runs the whole suite. A unit holds one, never both.
            f("tests", Ty::Str, false),
            f("full_suite", Ty::Str, false),
        ],
    },
    Kind {
        name: "handoff",
        prefix: "H",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("from", Ty::Id("U"), true),
            f("to", Ty::Id("U"), true),
            f("thing", Ty::Str, true),
            f("contract", Ty::Str, false),
        ],
    },
    Kind {
        name: "checkpoint",
        prefix: "K",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            f("after", Ty::Ids("U"), true),
            f("proves", Ty::Ids("+H"), true),
            f("checks", Ty::Ids("X"), false),
            f("human_step", Ty::Str, false),
            fe("on_human_step", Ty::Str, false, &["stop"]),
            f("stop", Ty::Bool, false),
            f("stop_why", Ty::Str, false),
            f("pull_request", Ty::Bool, false),
            // R-76: the checks for the units of this checkpoint, replacing the run's and the project's.
            f("unit_checks", Ty::Tables, false),
            f("unit_checks_reason", Ty::Str, false),
        ],
    },
    Kind {
        name: "check",
        prefix: "X",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            fe("how", Ty::Str, true, &["command", "agent", "human"]),
            f("command", Ty::Any, false),
            f("proves", Ty::Ids("+H"), true),
            fe("scope", Ty::Str, true, &["unit", "checkpoint", "wave"]),
            f("unit", Ty::Id("U"), false),
            f("named", Ty::Str, false),
            // D-59: a check that starts devices, containers or a build of the whole product; and the checks
            // that must have passed on the same content before this one runs.
            f("heavy", Ty::Bool, false),
            f("needs", Ty::StrList, false),
        ],
    },
    Kind {
        name: "plan_settings",
        prefix: "PL",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            f("heavy_limit", Ty::Int, false),
        ],
    },
    Kind {
        name: "finding",
        prefix: "F",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            // Required only when neither `gate` nor `amendment` is given (see `validate`).
            f("unit", Ty::Id("U"), false),
            fe("gate", Ty::Str, false, FINDING_GATES),
            f("amendment", Ty::Id("A"), false),
            fe("asks", Ty::Str, false, FINDING_ASKS),
            fe(
                "severity",
                Ty::Str,
                false,
                &["critical", "high", "medium", "low"],
            ),
            f("where", Ty::Str, false),
            f("action", Ty::Str, false),
            fe("outcome", Ty::Str, false, &["open", "fixed", "accepted"]),
            // The report that filed it, until the event of that report is written (R-34).
            f("report", Ty::Str, false),
        ],
    },
    Kind {
        name: "markets",
        prefix: "M",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            f("markets", Ty::StrList, true),
            f("links", Ty::Ids(""), false),
        ],
    },
    Kind {
        name: "legal",
        prefix: "L",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("text", Ty::Str, false),
            fe(
                "severity",
                Ty::Str,
                false,
                &["critical", "high", "medium", "low"],
            ),
            f("market", Ty::Str, false),
            f("where", Ty::Str, false),
            f("action", Ty::Str, false),
            fe("outcome", Ty::Str, false, &["open", "fixed", "accepted"]),
            f("links", Ty::Ids(""), false),
        ],
    },
    Kind {
        name: "question",
        prefix: "Q",
        designed: false,
        fields: &[
            f("id", Ty::Str, true),
            f("kind", Ty::Str, true),
            f("title", Ty::Str, true),
            f("context", Ty::Str, false),
            fe("answer_kind", Ty::Str, true, &["single", "multi", "text"]),
            f("options", Ty::Tables, false),
            f("stage", Ty::Str, false),
            f("unit", Ty::Str, false),
            f("other", Ty::Bool, false),
            f("answer", Ty::Any, false),
            f("answered_at", Ty::Str, false),
            f("answered_turn", Ty::Int, false),
        ],
    },
];

pub fn kind_by_name(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.name == name)
}

pub fn kind_by_prefix(prefix: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.prefix == prefix)
}

/// Split "TH-12" into ("TH", 12). None when the shape is wrong.
pub fn parse_id(id: &str) -> Option<(&str, u32)> {
    let (p, n) = id.split_once('-')?;
    if p.is_empty() || !p.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    if n.is_empty()
        || n.len() > 9
        || !n.chars().all(|c| c.is_ascii_digit())
        || (n.len() > 1 && n.starts_with('0'))
    {
        return None;
    }
    Some((p, n.parse().ok()?))
}

pub fn kind_of_id(id: &str) -> Option<&'static Kind> {
    parse_id(id).and_then(|(p, _)| kind_by_prefix(p))
}

pub fn is_designed_id(id: &str) -> bool {
    kind_of_id(id).map(|k| k.designed).unwrap_or(false)
}

fn id_ok(id: &str, allowed: &str) -> bool {
    match parse_id(id) {
        None => false,
        Some((p, _)) => {
            if allowed.is_empty() {
                kind_by_prefix(p).map(|k| k.designed).unwrap_or(false)
            } else if allowed == "+H" {
                // Designed parts, and the handoffs between units.
                p == "H" || kind_by_prefix(p).map(|k| k.designed).unwrap_or(false)
            } else {
                p == allowed
            }
        }
    }
}

/// Validate a record against its kind. Collects every problem.
pub fn validate(kind: &Kind, rec: &Value) -> Vec<String> {
    let mut bad = Vec::new();
    let Some(obj) = rec.as_object() else {
        return vec![strings::t("sweep_core.schema.validate.1", &[]).into()];
    };
    for fld in kind.fields {
        match obj.get(fld.name) {
            None => {
                if fld.required {
                    bad.push(strings::t(
                        "sweep_core.schema.validate.2",
                        &[("name", &fld.name.to_string())],
                    ));
                }
            }
            Some(v) => check_field(fld, v, &mut bad),
        }
    }
    for k in obj.keys() {
        if !kind.fields.iter().any(|fl| fl.name == k) {
            bad.push(strings::t(
                "sweep_core.schema.validate.3",
                &[("k", &k.to_string()), ("name", &kind.name.to_string())],
            ));
        }
    }
    if let Some(id) = obj.get("id").and_then(|v| v.as_str()) {
        match parse_id(id) {
            Some((p, _)) if p == kind.prefix => {}
            _ => bad.push(strings::t(
                "sweep_core.schema.validate.4",
                &[
                    ("id", &id.to_string()),
                    ("prefix", &kind.prefix.to_string()),
                ],
            )),
        }
    }
    if let Some(k) = obj.get("kind").and_then(|v| v.as_str()) {
        if k != kind.name {
            bad.push(strings::t(
                "sweep_core.schema.validate.5",
                &[("k", &k.to_string()), ("name", &kind.name.to_string())],
            ));
        }
    }
    if kind.name == "check" {
        let how = obj.get("how").and_then(|v| v.as_str()).unwrap_or("");
        if how == "command" && !obj.contains_key("command") {
            bad.push(strings::t("sweep_core.schema.validate.6", &[]).into());
        }
        if obj.get("scope").and_then(|v| v.as_str()) == Some("unit") && !obj.contains_key("unit") {
            bad.push(strings::t("sweep_core.schema.validate.7", &[]).into());
        }
    }
    if kind.name == "check" && obj.get("scope").and_then(|v| v.as_str()) == Some("wave") {
        if obj.get("how").and_then(|v| v.as_str()) != Some("command") {
            bad.push(strings::t("sweep_core.schema.validate.8", &[]).into());
        }
        if obj.contains_key("unit") {
            bad.push(strings::t("sweep_core.schema.validate.9", &[]).into());
        }
    }
    if kind.name == "unit" || kind.name == "checkpoint" {
        let (list, reason) = if kind.name == "unit" {
            ("own_checks", "own_checks_reason")
        } else {
            ("unit_checks", "unit_checks_reason")
        };
        if let Some(a) = obj.get(list).and_then(|v| v.as_array()) {
            for x in a {
                let ok = |k: &str| {
                    x.get(k)
                        .and_then(|v| v.as_str())
                        .map(|t| !t.trim().is_empty())
                        .unwrap_or(false)
                };
                if !ok("name") || !ok("command") {
                    bad.push(strings::t(
                        "sweep_core.schema.validate.10",
                        &[("list", &list.to_string())],
                    ));
                }
            }
            let has_reason = obj
                .get(reason)
                .and_then(|v| v.as_str())
                .map(|t| !t.trim().is_empty())
                .unwrap_or(false);
            if !has_reason {
                bad.push(strings::t(
                    "sweep_core.schema.validate.11",
                    &[("list", &list.to_string()), ("reason", &reason.to_string())],
                ));
            }
        } else if obj.contains_key(reason) {
            bad.push(strings::t(
                "sweep_core.schema.validate.12",
                &[("reason", &reason.to_string()), ("list", &list.to_string())],
            ));
        }
    }
    if kind.name == "check" {
        if let Some(n) = obj.get("named").and_then(|v| v.as_str()) {
            if crate::checks::by_name(n).is_none() {
                bad.push(strings::t(
                    "sweep_core.schema.validate.13",
                    &[("n", &n.to_string())],
                ));
            }
        }
    }
    if kind.name == "checkpoint"
        && obj
            .get("stop_why")
            .and_then(|v| v.as_str())
            .map(|x| x.trim().is_empty())
            .unwrap_or(true)
    {
        bad.push(strings::t("sweep_core.schema.validate.14", &[]).into());
    }
    if kind.name == "finding"
        && !obj.contains_key("unit")
        && !obj.contains_key("gate")
        && !obj.contains_key("amendment")
    {
        bad.push(strings::t("sweep_core.schema.validate.15", &[]).into());
    }
    if kind.name == "finding"
        && !obj.contains_key("unit")
        && obj.get("asks").and_then(|v| v.as_str()) == Some("security")
    {
        bad.push(crate::strings::t(
            "cli.schema.finding.asks_security_unit",
            &[],
        ));
    }
    if kind.name == "plan_settings" {
        if obj.get("id").and_then(|v| v.as_str()) != Some("PL-1") {
            bad.push(crate::strings::t("cli.schema.plan_settings.id", &[]));
        }
        if let Some(n) = obj.get("heavy_limit").and_then(|v| v.as_i64()) {
            if n < 1 {
                bad.push(crate::strings::t(
                    "cli.schema.plan_settings.heavy_limit",
                    &[],
                ));
            }
        }
    }
    if kind.name == "unit" && obj.contains_key("tests") && obj.contains_key("full_suite") {
        bad.push(crate::strings::t(
            "cli.schema.unit.tests_and_full_suite",
            &[],
        ));
    }
    if kind.name == "unit" || kind.name == "checkpoint" {
        let list = if kind.name == "unit" {
            "own_checks"
        } else {
            "unit_checks"
        };
        if let Some(a) = obj.get(list).and_then(|v| v.as_array()) {
            let mut suites = 0;
            for x in a {
                match x.get("kind") {
                    None => {}
                    Some(k) => match k.as_str() {
                        Some("suite") => suites += 1,
                        Some("format" | "lint") => {}
                        _ => bad.push(crate::strings::t(
                            "cli.schema.list.bad_kind",
                            &[("list", list)],
                        )),
                    },
                }
                if x.get("heavy").is_some_and(|h| !h.is_boolean()) {
                    bad.push(crate::strings::t(
                        "cli.schema.list.bad_heavy",
                        &[("list", list)],
                    ));
                }
            }
            if suites > 1 {
                bad.push(crate::strings::t(
                    "cli.schema.list.two_suites",
                    &[("list", list)],
                ));
            }
        }
    }
    if kind.name == "unit" {
        if let Some(a) = obj.get("delivers").and_then(|v| v.as_array()) {
            if a.is_empty() {
                bad.push(strings::t("sweep_core.schema.validate.16", &[]).into());
            }
        }
    }
    bad
}

fn check_field(fld: &Field, v: &Value, bad: &mut Vec<String>) {
    let n = fld.name;
    match fld.ty {
        Ty::Str => match v.as_str() {
            Some(s) if !s.trim().is_empty() => {
                if !fld.allowed.is_empty() && !fld.allowed.contains(&s) {
                    bad.push(strings::t(
                        "sweep_core.schema.check_field.1",
                        &[
                            ("n", &n.to_string()),
                            ("v2", &fld.allowed.join(", ").to_string()),
                        ],
                    ));
                }
            }
            _ => bad.push(strings::t(
                "sweep_core.schema.check_field.2",
                &[("n", &n.to_string())],
            )),
        },
        Ty::Int => {
            if v.as_i64().is_none() {
                bad.push(strings::t(
                    "sweep_core.schema.check_field.3",
                    &[("n", &n.to_string())],
                ));
            }
        }
        Ty::Bool => {
            if !v.is_boolean() {
                bad.push(strings::t(
                    "sweep_core.schema.check_field.4",
                    &[("n", &n.to_string())],
                ));
            }
        }
        Ty::StrList => {
            let ok = v
                .as_array()
                .map(|a| a.iter().all(|x| x.is_string()))
                .unwrap_or(false);
            if !ok {
                bad.push(strings::t(
                    "sweep_core.schema.check_field.5",
                    &[("n", &n.to_string())],
                ));
            }
        }
        Ty::Ids(p) => match v.as_array() {
            Some(a) => {
                for x in a {
                    match x.as_str() {
                        Some(s) if id_ok(s, p) => {}
                        Some(s) if n == "links" && crate::intent_links::form_ok(s) => {}
                        _ => bad.push(strings::t(
                            "sweep_core.schema.check_field.6",
                            &[
                                ("n", &n.to_string()),
                                ("x", &x.to_string()),
                                (
                                    "v3",
                                    &(if p.is_empty() {
                                        "designed-part".to_string()
                                    } else if p == "+H" {
                                        strings::t("sweep_core.schema.check_field.7", &[])
                                            .to_string()
                                    } else {
                                        format!("{p}-<number>")
                                    })
                                    .to_string(),
                                ),
                            ],
                        )),
                    }
                }
            }
            None => bad.push(strings::t(
                "sweep_core.schema.check_field.8",
                &[("n", &n.to_string())],
            )),
        },
        Ty::Id(p) => match v.as_str() {
            Some(s) if id_ok(s, p) => {}
            _ => bad.push(strings::t(
                "sweep_core.schema.check_field.9",
                &[("n", &n.to_string()), ("p", &p.to_string())],
            )),
        },
        Ty::Tables => {
            let ok = v
                .as_array()
                .map(|a| a.iter().all(|x| x.is_object()))
                .unwrap_or(false);
            if !ok {
                bad.push(strings::t(
                    "sweep_core.schema.check_field.10",
                    &[("n", &n.to_string())],
                ));
            }
        }
        Ty::Any => {}
    }
}

/// Validate or return a refusal naming every problem.
pub fn validate_or_refuse(kind: &Kind, rec: &Value) -> R<()> {
    let bad = validate(kind, rec);
    if bad.is_empty() {
        return Ok(());
    }
    let mut steps: Vec<String> = bad
        .iter()
        .map(|b| {
            strings::t(
                "sweep_core.schema.validate_or_refuse.4",
                &[("b", &b.to_string())],
            )
        })
        .collect();
    steps.push(strings::t("sweep_core.schema.validate_or_refuse.5", &[]).into());
    Err(refuse_owned(
        strings::t(
            "sweep_core.schema.validate_or_refuse.1",
            &[("name", &kind.name.to_string())],
        ),
        strings::t(
            "sweep_core.schema.validate_or_refuse.2",
            &[
                ("name", &kind.name.to_string()),
                ("len", &bad.len().to_string()),
            ],
        ),
        steps,
        &strings::t("sweep_core.schema.validate_or_refuse.3", &[]),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn ids() {
        assert_eq!(parse_id("TH-12"), Some(("TH", 12)));
        assert_eq!(parse_id("R-1"), Some(("R", 1)));
        assert_eq!(parse_id("r-1"), None);
        assert_eq!(parse_id("R-"), None);
        assert_eq!(parse_id("R-1x"), None);
        assert_eq!(kind_of_id("U-3").unwrap().name, "unit");
        assert!(is_designed_id("D-1") && !is_designed_id("U-1"));
    }

    #[test]
    fn requirement_validates() {
        let k = kind_by_name("requirement").unwrap();
        let ok = json!({"id":"R-1","kind":"requirement","title":"Does a thing","acceptance":["a"]});
        assert!(validate(k, &ok).is_empty());
        let bad = json!({"id":"U-1","kind":"requirement","title":"","extra":1});
        let p = validate(k, &bad);
        assert!(p.len() >= 3, "{p:?}");
    }

    #[test]
    fn unit_needs_scope_and_delivery() {
        let k = kind_by_name("unit").unwrap();
        let bad = json!({"id":"U-1","kind":"unit","title":"x","delivers":[],"files":["a"],"checkpoint":"K-1"});
        assert!(validate(k, &bad).iter().any(|p| p.contains("delivers")));
        let bad2 = json!({"id":"U-1","kind":"unit","title":"x","delivers":["U-2"],"files":["a"],"checkpoint":"K-1"});
        assert!(!validate(k, &bad2).is_empty());
    }

    #[test]
    fn check_rules() {
        let k = kind_by_name("check").unwrap();
        let bad = json!({"id":"X-1","kind":"check","title":"t","how":"command","proves":["R-1"],"scope":"unit"});
        let p = validate(k, &bad);
        assert!(
            p.iter().any(|x| x.contains("command")) && p.iter().any(|x| x.contains("unit")),
            "{p:?}"
        );
    }
}
