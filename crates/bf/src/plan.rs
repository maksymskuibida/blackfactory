//! The delivery plan: units, handoffs, checkpoints, waves and readiness.

use crate::events::{self, State};
use crate::evidence;
use crate::gitx;
use crate::refusal::{refuse_owned, R};
use crate::schema;
use crate::statecache::{Asks, Cx};
use crate::store::{s, str_list, Project};
use crate::util;
pub mod map;
pub mod standing;
pub mod targets;

use crate::strings;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

pub struct Plan {
    pub units: Vec<Value>,
    pub handoffs: Vec<Value>,
    pub checkpoints: Vec<Value>,
    pub checks: Vec<Value>,
    /// The plan settings record `PL-1`, when the plan holds one (D-59).
    pub settings: Option<Value>,
    /// True when the plan was approved by an engine that did not yet mark its plan gates with the tests
    /// rule (R-62): such a plan reads as today, every unit running the full suite.
    pub approved_before_tests_rule: bool,
    /// Units of an old plan that count as new for the tests rule: added, or changed in `files`, `text` or
    /// `delivers`, by an amendment the human approved with the marker (R-62, D-59).
    pub new_units: HashSet<String>,
    /// Checks that count as new for the plan-target rule (U-56): new, or changed in `command`, by a marked
    /// approval; in an amendment's drafts, every check that differs from the plan.
    pub new_checks: HashSet<String>,
    pub designed: Vec<Value>,
    pub wave: HashMap<String, u32>,
    pub problems: Vec<String>,
    /// Notes that refuse nothing: the plan page shows them.
    pub notes: Vec<String>,
    /// Record files that cannot be read.
    pub bad: Vec<(String, String)>,
}

impl Plan {
    /// This plan with other units, checkpoints and checks (what an amendment's operations would leave),
    /// for pages that draw the plan as it will read. The problems and the waves are not worked out.
    pub fn edited(&self, units: Vec<Value>, checkpoints: Vec<Value>, checks: Vec<Value>) -> Plan {
        Plan {
            units,
            handoffs: self.handoffs.clone(),
            checkpoints,
            checks,
            settings: self.settings.clone(),
            approved_before_tests_rule: self.approved_before_tests_rule,
            new_units: self.new_units.clone(),
            new_checks: self.new_checks.clone(),
            designed: vec![],
            wave: HashMap::new(),
            problems: vec![],
            notes: vec![],
            bad: vec![],
        }
    }
    pub fn unit(&self, id: &str) -> Option<&Value> {
        self.units.iter().find(|u| s(u, "id") == id)
    }
    pub fn checkpoint(&self, id: &str) -> Option<&Value> {
        self.checkpoints.iter().find(|u| s(u, "id") == id)
    }
    pub fn waves(&self) -> BTreeMap<u32, Vec<String>> {
        let mut m: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for u in &self.units {
            let id = s(u, "id").to_string();
            if let Some(w) = self.wave.get(&id) {
                m.entry(*w).or_default().push(id);
            }
        }
        m
    }
    /// The limit of heavy checks at once, when the plan states one (D-59).
    pub fn heavy_limit(&self) -> Option<u64> {
        self.settings
            .as_ref()
            .and_then(|v| v.get("heavy_limit"))
            .and_then(|v| v.as_u64())
            .filter(|n| *n >= 1)
    }
    /// Whether this unit must name its `tests` or say why it runs the full suite: the plan is new, or the
    /// unit is new by an approval that carries the marker. Every other unit reads as today.
    pub fn unit_knows_tests(&self, id: &str) -> bool {
        !self.approved_before_tests_rule || self.new_units.contains(id)
    }
    /// Checks attached to a unit by `unit = U`.
    pub fn unit_checks(&self, unit: &str) -> Vec<&Value> {
        self.checks
            .iter()
            .filter(|c| s(c, "unit") == unit)
            .collect()
    }
}

pub fn load(p: &Project) -> R<Plan> {
    crate::loadstats::bump(crate::loadstats::Kind::PlanLoads, 1);
    let (recs, bad) = p.scan_records(None)?;
    let mut by: HashMap<&str, Vec<Value>> = HashMap::new();
    let mut ids: HashSet<String> = HashSet::new();
    for r in &recs {
        ids.insert(s(r, "id").to_string());
    }
    let ledger_kinds: HashSet<&str> = p.policy.ledger.kinds.iter().map(|x| x.as_str()).collect();
    let mut designed = Vec::new();
    for r in recs.iter() {
        let k = s(r, "kind");
        if ledger_kinds.contains(k) {
            designed.push(r.clone());
        }
    }
    let settings = recs
        .iter()
        .find(|r| s(r, "kind") == "plan_settings")
        .cloned();
    for r in recs {
        let k = match s(&r, "kind") {
            "unit" => "unit",
            "handoff" => "handoff",
            "checkpoint" => "checkpoint",
            "check" => "check",
            _ => continue,
        };
        by.entry(k).or_default().push(r);
    }
    // The loader's own reads of the log: the state and the log, as the helpers below fold them.
    let st = events::replay(p).ok();
    let log = events::load_log(p).ok();
    let mut plan = Plan {
        units: by.remove("unit").unwrap_or_default(),
        handoffs: by.remove("handoff").unwrap_or_default(),
        checkpoints: by.remove("checkpoint").unwrap_or_default(),
        checks: by.remove("check").unwrap_or_default(),
        settings,
        approved_before_tests_rule: approved_before_tests_rule(st.as_ref()),
        new_units: new_units_by_marked_approvals(log.as_ref()),
        new_checks: new_checks_by_marked_approvals(log.as_ref()),
        designed,
        wave: HashMap::new(),
        problems: vec![],
        notes: vec![],
        bad,
    };
    finish_with(p, &mut plan, &ids, &[], st);
    Ok(plan)
}

/// The plan over records already read (the cached records of a command's context, C-49), the state and
/// the marks of the log folded the same way: what `load` gives when the files hold those records and the
/// log those events, with no read of either.
pub fn load_from(
    p: &Project,
    recs: Vec<Value>,
    bad: Vec<(String, String)>,
    st: Option<&State>,
    marks: &NewMarks,
) -> Plan {
    crate::loadstats::bump(crate::loadstats::Kind::PlanLoads, 1);
    let mut by: HashMap<&str, Vec<Value>> = HashMap::new();
    let mut ids: HashSet<String> = HashSet::new();
    for r in &recs {
        ids.insert(s(r, "id").to_string());
    }
    let ledger_kinds: HashSet<&str> = p.policy.ledger.kinds.iter().map(|x| x.as_str()).collect();
    let designed: Vec<Value> = recs
        .iter()
        .filter(|r| ledger_kinds.contains(s(r, "kind")))
        .cloned()
        .collect();
    let settings = recs
        .iter()
        .find(|r| s(r, "kind") == "plan_settings")
        .cloned();
    for r in recs {
        let k = match s(&r, "kind") {
            "unit" => "unit",
            "handoff" => "handoff",
            "checkpoint" => "checkpoint",
            "check" => "check",
            _ => continue,
        };
        by.entry(k).or_default().push(r);
    }
    let mut plan = Plan {
        units: by.remove("unit").unwrap_or_default(),
        handoffs: by.remove("handoff").unwrap_or_default(),
        checkpoints: by.remove("checkpoint").unwrap_or_default(),
        checks: by.remove("check").unwrap_or_default(),
        settings,
        approved_before_tests_rule: st
            .map(|st| {
                st.gates
                    .iter()
                    .rfind(|g| g.kind == "plan" && g.status == "approved")
                    .map(|g| !g.tests_rule)
                    .unwrap_or(false)
            })
            .unwrap_or(false),
        new_units: marks.new_units.clone(),
        new_checks: marks.new_checks.clone(),
        designed,
        wave: HashMap::new(),
        problems: vec![],
        notes: vec![],
        bad,
    };
    finish_with(p, &mut plan, &ids, &[], st.cloned());
    plan
}

/// What the human-approved amendments with the tests-rule marker made new, read from the events as
/// `new_units_by_marked_approvals` and `new_checks_by_marked_approvals` read them from the log, but kept
/// so that a tail of events extends it: a narrowing's changes are held until the approval that names them.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct NewMarks {
    narrowed: BTreeMap<String, Value>,
    pub new_units: HashSet<String>,
    pub new_checks: HashSet<String>,
}

impl NewMarks {
    pub fn of(events: &[Value]) -> NewMarks {
        let mut m = NewMarks::default();
        m.extend(events);
        m
    }

    pub fn extend(&mut self, events: &[Value]) {
        for e in events {
            match e["kind"].as_str() {
                Some("amend.narrow") => {
                    if let Some(a) = e["amend"].as_str() {
                        self.narrowed.insert(
                            a.to_string(),
                            e.get("changes").cloned().unwrap_or(Value::Null),
                        );
                    }
                }
                Some("amend.approve") if e["tests_rule"].as_bool() == Some(true) => {
                    let Some(changes) = e["amend"].as_str().and_then(|a| self.narrowed.get(a))
                    else {
                        continue;
                    };
                    for c in changes.as_array().into_iter().flatten() {
                        let rec = &c["record"];
                        let was = &c["was"];
                        match s(rec, "kind") {
                            "unit" => {
                                let new = match c["how"].as_str() {
                                    Some("new") => true,
                                    Some("changed") => ["files", "text", "delivers"]
                                        .iter()
                                        .any(|f| rec.get(*f) != was.get(*f)),
                                    _ => false,
                                };
                                if new {
                                    self.new_units.insert(s(rec, "id").to_string());
                                }
                            }
                            "check" => {
                                let new = match c["how"].as_str() {
                                    Some("new") => true,
                                    Some("changed") => rec.get("command") != was.get("command"),
                                    _ => false,
                                };
                                if new {
                                    self.new_checks.insert(s(rec, "id").to_string());
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

/// The plan gate was approved before gates carried the tests-rule marker, read from the log (F-151).
fn approved_before_tests_rule(st: Option<&State>) -> bool {
    st.map(|st| {
        st.gates
            .iter()
            .rfind(|g| g.kind == "plan" && g.status == "approved")
            .map(|g| !g.tests_rule)
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

/// The units that a human-approved amendment with the tests-rule marker added, or changed in `files`,
/// `text` or `delivers`, read from the log: the narrowing's `changes` and the marker of the approval. A
/// change of `depends_on`, `checkpoint` or `estimate` alone never makes a unit new.
fn new_units_by_marked_approvals(log: Option<&events::Log>) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(log) = log else {
        return out;
    };
    let mut narrowed: HashMap<String, &Value> = HashMap::new();
    for e in &log.events {
        match e["kind"].as_str() {
            Some("amend.narrow") => {
                if let Some(a) = e["amend"].as_str() {
                    narrowed.insert(a.to_string(), e);
                }
            }
            Some("amend.approve") if e["tests_rule"].as_bool() == Some(true) => {
                let Some(n) = e["amend"].as_str().and_then(|a| narrowed.get(a)) else {
                    continue;
                };
                for c in n["changes"].as_array().into_iter().flatten() {
                    let rec = &c["record"];
                    if s(rec, "kind") != "unit" {
                        continue;
                    }
                    let was = &c["was"];
                    let new = match c["how"].as_str() {
                        Some("new") => true,
                        Some("changed") => ["files", "text", "delivers"]
                            .iter()
                            .any(|f| rec.get(*f) != was.get(*f)),
                        _ => false,
                    };
                    if new {
                        out.insert(s(rec, "id").to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The checks that a human-approved amendment with the tests-rule marker added, or changed in `command`.
fn new_checks_by_marked_approvals(log: Option<&events::Log>) -> HashSet<String> {
    let mut out = HashSet::new();
    let Some(log) = log else {
        return out;
    };
    let mut narrowed: HashMap<String, &Value> = HashMap::new();
    for e in &log.events {
        match e["kind"].as_str() {
            Some("amend.narrow") => {
                if let Some(a) = e["amend"].as_str() {
                    narrowed.insert(a.to_string(), e);
                }
            }
            Some("amend.approve") if e["tests_rule"].as_bool() == Some(true) => {
                let Some(n) = e["amend"].as_str().and_then(|a| narrowed.get(a)) else {
                    continue;
                };
                for c in n["changes"].as_array().into_iter().flatten() {
                    let rec = &c["record"];
                    if s(rec, "kind") != "check" {
                        continue;
                    }
                    let new = match c["how"].as_str() {
                        Some("new") => true,
                        Some("changed") => rec.get("command") != c["was"].get("command"),
                        _ => false,
                    };
                    if new {
                        out.insert(s(rec, "id").to_string());
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// The plan problems of a plan the amendment's checkpoint operations would leave: the same check as
/// `load`, on the edited units, handoffs, checkpoints and checks instead of the files (R-64).
/// `reopened` are the units the approval would send back to work: they count as not landed for the
/// clash rule, and no other unit does (the plan in force passes an empty list).
pub fn problems_of_edited_in<A: Asks>(
    p: &Project,
    cx: &mut A,
    base: &Plan,
    units: Vec<Value>,
    checkpoints: Vec<Value>,
    checks: Vec<Value>,
    reopened: &[String],
) -> R<Vec<String>> {
    let mut ids: HashSet<String> = HashSet::new();
    for r in cx.ask_records(None)? {
        ids.insert(s(&r, "id").to_string());
    }
    for r in units.iter().chain(&checkpoints).chain(&checks) {
        ids.insert(s(r, "id").to_string());
    }
    let mut plan = Plan {
        units,
        handoffs: base.handoffs.clone(),
        checkpoints,
        checks: checks.clone(),
        settings: base.settings.clone(),
        approved_before_tests_rule: base.approved_before_tests_rule,
        new_units: base.new_units.clone(),
        new_checks: {
            let mut n = base.new_checks.clone();
            for c in &checks {
                let same = base
                    .checks
                    .iter()
                    .find(|b| s(b, "id") == s(c, "id"))
                    .is_some_and(|b| b.get("command") == c.get("command"));
                if !same {
                    n.insert(s(c, "id").to_string());
                }
            }
            n
        },
        designed: base.designed.clone(),
        wave: HashMap::new(),
        problems: vec![],
        notes: vec![],
        bad: base.bad.clone(),
    };
    let st = cx.ask_state().ok();
    finish_with(p, &mut plan, &ids, reopened, st);
    Ok(plan.problems)
}

/// The thin form of `problems_of_edited_in` for the callers not yet converted (`gates.rs`, `amend.rs`):
/// it builds a context for the one call, cold from the files, and reads and writes no cache part.
pub fn problems_of_edited(
    p: &Project,
    base: &Plan,
    units: Vec<Value>,
    checkpoints: Vec<Value>,
    checks: Vec<Value>,
    reopened: &[String],
) -> R<Vec<String>> {
    let mut cx = Cx::cold_from_files(p)?;
    problems_of_edited_in(p, &mut cx, base, units, checkpoints, checks, reopened)
}

fn finish_with(
    p: &Project,
    plan: &mut Plan,
    ids: &HashSet<String>,
    reopened: &[String],
    st: Option<State>,
) {
    // Landed units are left out of the clash rule; with no log nothing counts as landed.
    let landed: HashSet<String> = match &st {
        Some(st) => plan
            .units
            .iter()
            .map(|u| s(u, "id").to_string())
            .filter(|id| st.unit_state(id) == "landed" && !reopened.contains(id))
            .collect(),
        None => HashSet::new(),
    };
    analyse(p, plan, ids, &landed);
    // A required named check appears in the plan as a check record that names it.
    if let Some(st) = st {
        // Decided means the log says so: a recorded setting for the project default or for a run. A
        // run begun before the engine knew the checks does not decide them.
        let decided = crate::checks::decided(&st);
        let more = crate::enforce::plan_problems(plan, &st, decided);
        plan.problems.extend(more);
        let q = question_problems(plan, &st);
        plan.problems.extend(q);
        let c = close_suite_problems(p, plan, &st);
        plan.problems.extend(c);
        let r = crate::checkrepos::plan_problems(p, plan);
        plan.problems.extend(r);
        // An ID that only a design review proves can never be proven at its checkpoint (FU-141).
        let r = crate::reviewonly::problems(plan, Some(&st));
        plan.problems.extend(r);
    }
}

/// R-62: the full suite runs when the checkpoint closes. A checkpoint that holds a unit naming `tests`
/// lists a command check that runs the suite's command, or it has a problem.
fn close_suite_problems(p: &Project, pl: &Plan, st: &State) -> Vec<String> {
    let mut out = vec![];
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        // Each unit that names its tests, once per suite command and repository: a close check matches
        // when its command words are the suite's and it runs in the unit's repository (its `repos`). The
        // command text is compared as written and never read for a folder.
        let mut seen: Vec<(Vec<String>, String)> = vec![];
        for u in pl
            .units
            .iter()
            .filter(|u| s(u, "checkpoint") == kid && !s(u, "tests").trim().is_empty())
        {
            let Some(suite) = crate::checks::suite_command(p, pl, st, s(u, "id")) else {
                continue;
            };
            let repo = p
                .repo_of_unit(u)
                .map(|r| r.name.clone())
                .unwrap_or_default();
            if seen.contains(&(suite.clone(), repo.clone())) {
                continue;
            }
            seen.push((suite.clone(), repo.clone()));
            let runs = str_list(k, "checks").iter().any(|cid| {
                pl.checks.iter().any(|c| {
                    s(c, "id") == cid
                        && s(c, "how") == "command"
                        && evidence::command_words(c) == suite
                        && crate::checkrepos::repo_names(p, pl, kid, c).contains(&repo)
                })
            });
            if !runs {
                out.push(crate::strings::t(
                    "cli.evidence.plan.close_without_suite",
                    &[
                        ("checkpoint", kid),
                        ("unit", s(u, "id")),
                        ("suite", &suite.join(" ")),
                        ("repo", &repo),
                    ],
                ));
            }
        }
    }
    out
}

/// The questions every run puts to the human at its plan stage (R-61, R-76): which wave checks it uses,
/// and which checks every unit must pass. An active run that has not answered one has a plan problem, so
/// the plan gate does not open. Before a run starts nothing can be answered, so nothing is asked then.
fn question_problems(pl: &Plan, st: &State) -> Vec<String> {
    let Some(run) = st.active_run() else {
        return vec![];
    };
    if pl.units.is_empty() || st.gate_passed("plan", None) {
        return vec![];
    }
    let mut out = vec![];
    if run.wave.is_none() {
        out.push(strings::t("sweep_core.plan.question_problems.1", &[]).to_string());
    }
    if run.unit_checks.is_none() {
        out.push(strings::t("sweep_core.plan.question_problems.2", &[]).to_string());
    }
    out
}

fn analyse(p: &Project, pl: &mut Plan, ids: &HashSet<String>, landed: &HashSet<String>) {
    let mut bad: Vec<String> = Vec::new();
    let unit_ids: HashSet<String> = pl.units.iter().map(|u| s(u, "id").to_string()).collect();
    let cp_ids: HashSet<String> = pl
        .checkpoints
        .iter()
        .map(|u| s(u, "id").to_string())
        .collect();
    let check_ids: HashSet<String> = pl.checks.iter().map(|u| s(u, "id").to_string()).collect();

    // Units: references exist.
    for u in &pl.units {
        let id = s(u, "id");
        for d in str_list(u, "delivers") {
            if !ids.contains(&d) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.1",
                    &[("id", id), ("d", &d.to_string())],
                ));
            }
        }
        for d in str_list(u, "depends_on") {
            if cp_ids.contains(&d) {
                // D-62: only the checkpoint just before the unit's own, which raises no wave.
                if map::previous(pl, s(u, "checkpoint")).as_deref() != Some(d.as_str()) {
                    bad.push(crate::strings::t(
                        "sweep_core.join.plan_prev_checkpoint",
                        &[
                            ("id", id),
                            ("d", &d.to_string()),
                            ("own", s(u, "checkpoint")),
                        ],
                    ));
                }
                continue;
            }
            if !unit_ids.contains(&d) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.2",
                    &[("id", id), ("d", &d.to_string())],
                ));
            }
            if d == id {
                bad.push(strings::t("sweep_core.plan.analyse.3", &[("id", id)]));
            }
        }
        if !cp_ids.contains(s(u, "checkpoint")) {
            bad.push(strings::t(
                "sweep_core.plan.analyse.4",
                &[("id", id), ("v2", s(u, "checkpoint"))],
            ));
        }
    }
    // Cycle detection and waves (Kahn's algorithm on levels).
    let mut deps: HashMap<String, Vec<String>> = HashMap::new();
    for u in &pl.units {
        let d: Vec<String> = str_list(u, "depends_on")
            .into_iter()
            .filter(|x| unit_ids.contains(x) && x != s(u, "id"))
            .collect();
        deps.insert(s(u, "id").to_string(), d);
    }
    let mut wave: HashMap<String, u32> = HashMap::new();
    let mut remaining: Vec<String> = deps.keys().cloned().collect();
    remaining.sort();
    loop {
        let before = remaining.len();
        let mut next = Vec::new();
        for id in &remaining {
            if deps[id].iter().all(|d| wave.contains_key(d)) {
                let w = deps[id].iter().map(|d| wave[d]).max().unwrap_or(0) + 1;
                wave.insert(id.clone(), w);
            } else {
                next.push(id.clone());
            }
        }
        remaining = next;
        if remaining.is_empty() || remaining.len() == before {
            break;
        }
    }
    if !remaining.is_empty() {
        bad.push(strings::t(
            "sweep_core.plan.analyse.5",
            &[("v1", &remaining.join(", ").to_string())],
        ));
    }
    pl.wave = wave;

    // Handoffs.
    for h in &pl.handoffs {
        let id = s(h, "id");
        let (from, to) = (s(h, "from"), s(h, "to"));
        if !unit_ids.contains(from) {
            bad.push(strings::t(
                "sweep_core.plan.analyse.6",
                &[("id", id), ("from", from)],
            ));
        }
        if !unit_ids.contains(to) {
            bad.push(strings::t(
                "sweep_core.plan.analyse.7",
                &[("id", id), ("to", to)],
            ));
        }
        if s(h, "thing").trim().is_empty() {
            bad.push(strings::t("sweep_core.plan.analyse.8", &[("id", id)]));
        }
        if from == to {
            bad.push(strings::t("sweep_core.plan.analyse.9", &[("id", id)]));
        } else if unit_ids.contains(from)
            && unit_ids.contains(to)
            && !depends_transitively(&deps, to, from)
        {
            bad.push(strings::t(
                "sweep_core.plan.analyse.10",
                &[("id", id), ("to", to), ("from", from)],
            ));
        }
    }
    // Every handoff is proved by some check: what one unit hands to another must get done.
    for h in &pl.handoffs {
        let hid = s(h, "id");
        if !pl
            .checks
            .iter()
            .any(|c| str_list(c, "proves").iter().any(|x| x == hid))
        {
            bad.push(strings::t("sweep_core.plan.analyse.11", &[("hid", hid)]));
        } else if !pl.checks.iter().any(|c| {
            str_list(c, "proves").iter().any(|x| x == hid)
                && (unit_ids.contains(s(c, "unit"))
                    || pl
                        .checkpoints
                        .iter()
                        .any(|k| str_list(k, "checks").iter().any(|x| x == s(c, "id"))))
        }) {
            bad.push(strings::t("sweep_core.plan.analyse.12", &[("hid", hid)]));
        }
    }
    // Checks.
    for c in &pl.checks {
        let id = s(c, "id");
        for t in str_list(c, "proves") {
            if !ids.contains(&t) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.13",
                    &[("id", id), ("t", &t.to_string())],
                ));
            }
        }
        let u = s(c, "unit");
        if !u.is_empty() && !unit_ids.contains(u) {
            bad.push(strings::t(
                "sweep_core.plan.analyse.14",
                &[("id", id), ("u", u)],
            ));
        }
        if s(c, "how") == "command" {
            if let Some(w) = crate::evidence::record_operator_word(c) {
                bad.push(crate::evidence::operator_message(id, &w));
            }
        }
    }
    // Checkpoints.
    let check_proves: HashMap<String, HashSet<String>> = pl
        .checks
        .iter()
        .map(|c| {
            (
                s(c, "id").to_string(),
                str_list(c, "proves").into_iter().collect(),
            )
        })
        .collect();
    let mut proved_by_cp: HashSet<String> = HashSet::new();
    for k in &pl.checkpoints {
        let id = s(k, "id");
        let proves = str_list(k, "proves");
        let cp_checks = str_list(k, "checks");
        if proves.is_empty() {
            bad.push(strings::t("sweep_core.plan.analyse.15", &[("id", id)]));
        }
        for t in &proves {
            if !ids.contains(t) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.13",
                    &[("id", id), ("t", &t.to_string())],
                ));
            }
            proved_by_cp.insert(t.clone());
            let covered = cp_checks.iter().any(|cid| {
                check_proves
                    .get(cid)
                    .map(|p| p.contains(t))
                    .unwrap_or(false)
            });
            if !covered {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.16",
                    &[("id", id), ("t", &t.to_string())],
                ));
            }
        }
        for cid in str_list(k, "checks") {
            if !check_ids.contains(&cid) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.17",
                    &[("id", id), ("cid", &cid.to_string())],
                ));
            }
        }
        for u in str_list(k, "after") {
            match pl.units.iter().find(|x| s(x, "id") == u) {
                None => bad.push(strings::t(
                    "sweep_core.plan.analyse.18",
                    &[("id", id), ("u", &u.to_string())],
                )),
                Some(unit) if s(unit, "checkpoint") != id => bad.push(strings::t(
                    "sweep_core.plan.analyse.19",
                    &[
                        ("id", id),
                        ("u", &u.to_string()),
                        ("v3", s(unit, "checkpoint")),
                    ],
                )),
                _ => {}
            }
        }
    }
    // Every unit is listed by its checkpoint, and has a check.
    for u in &pl.units {
        let id = s(u, "id");
        if let Some(k) = pl
            .checkpoints
            .iter()
            .find(|k| s(k, "id") == s(u, "checkpoint"))
        {
            if !str_list(k, "after").iter().any(|x| x == id) {
                bad.push(strings::t(
                    "sweep_core.plan.analyse.20",
                    &[("v1", s(k, "id")), ("id", id)],
                ));
            }
        }
        if pl.unit_checks(id).is_empty() {
            bad.push(strings::t("sweep_core.plan.analyse.21", &[("id", id)]));
        }
    }
    let mut notes: Vec<String> = Vec::new();
    heavy_problems(pl, &mut bad, &mut notes);
    // U-56: a command's test targets and filters are read against the package. A plan of this engine
    // holds a problem; a check of an older plan is a problem only when a marked approval made it new.
    {
        let old = pl.approved_before_tests_rule;
        let fresh = pl.new_checks.clone();
        targets::judge(
            p,
            &pl.units,
            &pl.checks,
            |id| !old || fresh.contains(id),
            &mut bad,
            &mut notes,
        );
    }
    pl.notes = notes;
    // Every designed ID belongs to a unit and to a checkpoint.
    let delivered: HashSet<String> = pl
        .units
        .iter()
        .flat_map(|u| str_list(u, "delivers"))
        .collect();
    for d in &pl.designed {
        let id = s(d, "id");
        if !delivered.contains(id) {
            bad.push(strings::t("sweep_core.plan.analyse.22", &[("id", id)]));
        }
        if !proved_by_cp.contains(id) {
            bad.push(strings::t("sweep_core.plan.analyse.23", &[("id", id)]));
        }
    }
    // Each unit changes one repository: the one it names, or the only one the workspace has.
    for u in &pl.units {
        let named = s(u, "repo");
        if named.is_empty() && p.repos.len() > 1 {
            bad.push(strings::t(
                "sweep_core.plan.analyse.24",
                &[
                    ("v1", s(u, "id")),
                    (
                        "v2",
                        &(p.repos
                            .iter()
                            .map(|r| r.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "))
                        .to_string(),
                    ),
                ],
            ));
        } else if !named.is_empty() && !p.repos.iter().any(|r| r.name == named) {
            bad.push(strings::t(
                "sweep_core.plan.analyse.25",
                &[("v1", s(u, "id")), ("named", named)],
            ));
        } else if p.repos.is_empty() {
            bad.push(strings::t(
                "sweep_core.plan.analyse.26",
                &[("v1", s(u, "id"))],
            ));
        }
    }
    // Units of one checkpoint that can run together share no files of the same repository.
    let scopes: HashMap<String, Vec<(String, String)>> = pl
        .units
        .iter()
        .map(|u| {
            (
                s(u, "id").to_string(),
                str_list(u, "files")
                    .into_iter()
                    .map(|f| (util::norm_scope(&f), f))
                    .collect(),
            )
        })
        .collect();
    let repo_of = |id: &str| -> String {
        pl.units
            .iter()
            .find(|u| s(u, "id") == id)
            .and_then(|u| p.repo_of_unit(u).ok().map(|r| r.name.clone()))
            .unwrap_or_default()
    };
    let deps_of: HashMap<String, Vec<String>> = pl
        .units
        .iter()
        .map(|u| (s(u, "id").to_string(), str_list(u, "depends_on")))
        .collect();
    let mut ids: Vec<String> = deps_of.keys().cloned().collect();
    ids.sort();
    let cp_of = |id: &str| -> String {
        pl.units
            .iter()
            .find(|u| s(u, "id") == id)
            .map(|u| s(u, "checkpoint").to_string())
            .unwrap_or_default()
    };
    for i in 0..ids.len() {
        for j in i + 1..ids.len() {
            let (a, b) = (&ids[i], &ids[j]);
            let cp = cp_of(a);
            if cp.is_empty() || cp != cp_of(b) || repo_of(a) != repo_of(b) {
                continue;
            }
            if landed.contains(a) || landed.contains(b) {
                continue;
            }
            if depends_transitively(&deps_of, a, b) || depends_transitively(&deps_of, b, a) {
                continue;
            }
            for (na, fa) in &scopes[a] {
                for (nb, fb) in &scopes[b] {
                    if util::norm_overlap(na, nb) {
                        bad.push(crate::strings::t(
                            "cli.plan_waves.clash",
                            &[
                                ("checkpoint", &cp),
                                ("a", a),
                                ("b", b),
                                ("fa", fa),
                                ("fb", fb),
                            ],
                        ));
                    }
                }
            }
        }
    }
    for (name, e) in &pl.bad {
        bad.push(strings::t(
            "sweep_core.plan.analyse.27",
            &[("name", &name.to_string()), ("e", &e.to_string())],
        ));
    }
    // Links to records of other intents: each target exists and is approved in its own intent.
    bad.extend(crate::intent_links::problems(p, &pl.designed));
    pl.problems = bad;
}

fn depends_transitively(deps: &HashMap<String, Vec<String>>, unit: &str, on: &str) -> bool {
    let mut stack = vec![unit.to_string()];
    let mut seen = HashSet::new();
    while let Some(u) = stack.pop() {
        if !seen.insert(u.clone()) {
            continue;
        }
        for d in deps.get(&u).into_iter().flatten() {
            if d == on {
                return true;
            }
            stack.push(d.clone());
        }
    }
    false
}

/// `bf plan check`: refuse while the plan has problems.
pub fn check_or_refuse(pl: &Plan) -> R<()> {
    if pl.problems.is_empty() {
        return Ok(());
    }
    let mut steps: Vec<String> = pl
        .problems
        .iter()
        .take(40)
        .map(|x| {
            strings::t(
                "sweep_core.plan.check_or_refuse.4",
                &[("x", &x.to_string())],
            )
        })
        .collect();
    if pl.problems.len() > 40 {
        steps.push(strings::t(
            "sweep_core.plan.check_or_refuse.5",
            &[("v1", &(pl.problems.len() - 40).to_string())],
        ));
    }
    steps.push(strings::t("sweep_core.plan.check_or_refuse.6", &[]));
    Err(refuse_owned(
        strings::t("sweep_core.plan.check_or_refuse.1", &[]),
        strings::t(
            "sweep_core.plan.check_or_refuse.2",
            &[("len", &pl.problems.len().to_string())],
        ),
        steps,
        strings::t("sweep_core.plan.check_or_refuse.3", &[]),
    ))
}

/// Why a unit cannot start yet, or None when it is ready.
pub fn not_ready(
    p: &Project,
    pl: &Plan,
    st: &State,
    unit: &str,
    receipts: &[evidence::Receipt],
) -> Option<String> {
    let u = pl.unit(unit)?;
    for d in str_list(u, "depends_on") {
        // A checkpoint in `depends_on` is met once it is closed (D-62).
        if pl.checkpoint(&d).is_some() {
            if !st.closed.contains_key(&d) {
                return Some(crate::strings::t(
                    "sweep_core.join.not_closed_yet",
                    &[("d", &d.to_string())],
                ));
            }
            continue;
        }
        if st.unit_state(&d) != "landed" {
            return Some(strings::t(
                "sweep_core.plan.not_ready.1",
                &[("d", &d.to_string())],
            ));
        }
    }
    // An order of the run log (A-73) holds a unit back like a dependency: the asker lands first.
    for o in st.orders.iter().filter(|o| s(o, "unit") == unit) {
        let asker = s(o, "after");
        // `order::after` leaves out an order the records overrule, so no cycle can hold a unit back.
        if st.unit_state(asker) != "landed" && crate::scope::order::after(pl, st, unit, asker) {
            return Some(strings::t(
                "sweep_core.plan.not_ready.2",
                &[
                    ("asker", asker),
                    ("v2", s(o, "path")),
                    ("v3", &o["seq"].as_u64().unwrap_or(0).to_string()),
                ],
            ));
        }
    }
    for h in &pl.handoffs {
        if s(h, "to") != unit {
            continue;
        }
        let hid = s(h, "id");
        if st.unit_state(s(h, "from")) != "landed" {
            return Some(strings::t(
                "sweep_core.plan.not_ready.3",
                &[("hid", hid), ("v2", s(h, "from"))],
            ));
        }
        // The sender's own checks that prove the handoff need a sealed passing receipt before the
        // receiver starts. (A checkpoint check runs after the receiver, so it cannot be waited for.)
        for c in pl.checks.iter().filter(|c| {
            str_list(c, "proves").iter().any(|x| x == hid)
                && s(c, "scope") == "unit"
                && s(c, "unit") == s(h, "from")
        }) {
            if !receipts
                .iter()
                .any(|r| r.check() == s(c, "id") && r.passes())
            {
                return Some(strings::t(
                    "sweep_core.plan.not_ready.4",
                    &[("hid", hid), ("v2", s(c, "id"))],
                ));
            }
        }
    }
    // A checkpoint builds on the one before it in plan order: its first unit waits until that one is
    // closed, so the branch can be cut from it.
    let k = s(u, "checkpoint");
    if !k.is_empty() {
        if let Some(prev) = crate::run::previous_checkpoint(pl, k) {
            if !st.closed.contains_key(&prev)
                && p.repo_of_unit(u)
                    .map(|r| !gitx::branch_exists(&r.path, &p.checkpoint_branch(k)))
                    .unwrap_or(false)
            {
                return Some(strings::t(
                    "sweep_core.plan.not_ready.5",
                    &[("k", k), ("prev", &prev.to_string())],
                ));
            }
        }
    }
    None
}

/// D-59: a unit that is new by the plan or by a marked approval names its tests or says why it runs the
/// full suite, and a plan that holds a heavy check states the limit. A plan of an older engine is read as today.
fn heavy_problems(pl: &Plan, bad: &mut Vec<String>, notes: &mut Vec<String>) {
    for u in &pl.units {
        if pl.unit_knows_tests(s(u, "id"))
            && u.get("tests").is_none()
            && u.get("full_suite").is_none()
        {
            bad.push(crate::strings::t(
                "cli.evidence.plan.unit_without_tests",
                &[("unit", s(u, "id"))],
            ));
        }
    }
    // A later check of a unit that names no `needs` is told, not refused.
    for u in &pl.units {
        let id = s(u, "id");
        if !pl.unit_knows_tests(id) {
            continue;
        }
        for c in pl.unit_checks(id).into_iter().skip(1) {
            if crate::checks::check_needs(c).is_empty() {
                notes.push(crate::strings::t(
                    "cli.evidence.plan.later_without_needs",
                    &[("check", s(c, "id")), ("unit", id)],
                ));
            }
        }
    }
    // D-59/D-60: an entry of `needs` shaped like a check ID must name a check of the plan.
    for c in &pl.checks {
        for e in crate::checks::check_needs(c) {
            if !pl.checks.iter().any(|x| s(x, "id") == e) {
                bad.push(crate::strings::t(
                    "briefs_roles.plan.needs_unknown",
                    &[("check", s(c, "id")), ("entry", &e)],
                ));
            }
        }
    }
    // D-60: a check of a later checkpoint that names no path in `needs` is listed in no review's or
    // fix's brief of an earlier checkpoint. Told, not refused.
    for k in pl.checkpoints.iter().skip(1) {
        // The checkpoint's own checks and the checks of its units, as the briefs list them.
        let mut ids = str_list(k, "checks");
        for u in pl.units.iter().filter(|u| s(u, "checkpoint") == s(k, "id")) {
            ids.extend(
                pl.unit_checks(s(u, "id"))
                    .iter()
                    .map(|c| s(c, "id").to_string()),
            );
        }
        ids.sort();
        ids.dedup();
        for cid in ids {
            let Some(c) = pl.checks.iter().find(|c| s(c, "id") == cid) else {
                continue;
            };
            if crate::checks::path_needs(c).is_empty() {
                notes.push(crate::strings::t(
                    "briefs_roles.plan.later_without_paths",
                    &[("check", &cid), ("checkpoint", s(k, "id"))],
                ));
            }
        }
    }
    // A unit's `tests` is a command in the form a check's command has: no shell operator.
    for u in &pl.units {
        let t = s(u, "tests").trim();
        if !t.is_empty() {
            let probe = serde_json::json!({"command": t});
            if let Some(w) = evidence::record_operator_word(&probe) {
                bad.push(crate::strings::t(
                    "cli.evidence.plan.tests_operator",
                    &[("unit", s(u, "id")), ("word", &w)],
                ));
            }
        }
    }
    bad.extend(heavy_limit_problem(pl));
}

/// The problem of a plan that marks a check heavy and states no limit, in its words (R-63): the same text
/// whoever asks, so a page can tell that the plan already holds it without reading its wording.
pub fn heavy_limit_problem(pl: &Plan) -> Option<String> {
    let heavy_entry = |v: &Value, list: &str| {
        v.get(list)
            .and_then(|a| a.as_array())
            .map(|a| a.iter().any(|x| x["heavy"].as_bool() == Some(true)))
            .unwrap_or(false)
    };
    let mut heavy: Vec<String> = pl
        .checks
        .iter()
        .filter(|c| c["heavy"].as_bool() == Some(true))
        .map(|c| s(c, "id").to_string())
        .collect();
    heavy.extend(
        pl.units
            .iter()
            .filter(|u| heavy_entry(u, "own_checks"))
            .map(|u| s(u, "id").to_string()),
    );
    heavy.extend(
        pl.checkpoints
            .iter()
            .filter(|k| heavy_entry(k, "unit_checks"))
            .map(|k| s(k, "id").to_string()),
    );
    if !heavy.is_empty() && pl.heavy_limit().is_none() {
        return Some(crate::strings::t(
            "cli.evidence.plan.heavy_without_limit",
            &[("checks", &heavy.join(", "))],
        ));
    }
    None
}

pub fn designed_kinds() -> Vec<&'static str> {
    schema::KINDS
        .iter()
        .filter(|k| k.designed)
        .map(|k| k.name)
        .collect()
}
