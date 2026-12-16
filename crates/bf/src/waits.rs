//! The wait registry (component: the wait registry, C-10, D-61): the one list of the kinds of step the
//! engine asks of the human, the only functions that build such a step or a hold, the entries of one
//! intent, the holds of a space, and the list across the workspace that `bf waiting` prints.
//!
//! The words and sentences of a kind are keys of the strings (`cli.waits.kind.<kind>`,
//! `cli.waits.step.<kind>`); the build fails for a kind or a variant with no sentence.

use crate::events::{self, State};
use crate::intents::{Registry, State as IState};
use crate::refusal::{from_key, Fail, R};
use crate::store::Project;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// The kinds of step the engine asks of the human (D-61). No other module holds a list of kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Gate,
    Questions,
    WorkerQuestion,
    PlanQuestions,
    Unit,
    Check,
    SyncParked,
    FixParked,
    ReviewParked,
    Findings,
    FixDesign,
    Amendment,
    Policy,
    BudgetCap,
    Head,
    /// A kind only a build with the test seam has: the test that adds a kind reads the three outputs
    /// and finds it listed with no change of any screen (T-14).
    #[cfg(feature = "test_seam")]
    TestProbe,
}

/// The names of the kinds, in the order of `Kind::ALL`. The build reads this list.
pub const NAMES: &[&str] = &[
    "gate",
    "questions",
    "worker_question",
    "plan_questions",
    "unit",
    "check",
    "sync_parked",
    "fix_parked",
    "review_parked",
    "findings",
    "fix_design",
    "amendment",
    "policy",
    "budget_cap",
    "head",
];

/// The keys under `cli.waits.step.` that must have a text: every kind and every variant that has a
/// sentence of its own. The build fails for one with no text (T-8).
pub const SENTENCES: &[&str] = &[
    "gate",
    "gate_open",
    "questions",
    "worker_question",
    "plan_questions",
    "plan_questions_wave",
    "plan_questions_unit",
    "unit",
    "unit_parked",
    "unit_blocked",
    "check",
    "check_failed",
    "check_unreachable",
    "check_stuck",
    "sync_parked",
    "sync_parked_stalled",
    "fix_parked",
    "fix_parked_gap",
    "review_parked",
    "findings",
    "findings_low",
    "findings_open",
    "findings_waiting",
    "fix_design",
    "amendment",
    "amendment_repair",
    "amendment_seen",
    "policy",
    "budget_cap",
    "budget_cap_unknown",
    "head",
    "head_main",
    "head_log",
];

impl Kind {
    pub const ALL: [Kind; 15] = [
        Kind::Gate,
        Kind::Questions,
        Kind::WorkerQuestion,
        Kind::PlanQuestions,
        Kind::Unit,
        Kind::Check,
        Kind::SyncParked,
        Kind::FixParked,
        Kind::ReviewParked,
        Kind::Findings,
        Kind::FixDesign,
        Kind::Amendment,
        Kind::Policy,
        Kind::BudgetCap,
        Kind::Head,
    ];

    /// The kind's name, as the data and the keys carry it.
    pub fn name(self) -> &'static str {
        #[cfg(feature = "test_seam")]
        if self == Kind::TestProbe {
            return "test_probe";
        }
        NAMES[self as usize]
    }

    pub fn from_name(n: &str) -> Option<Kind> {
        #[cfg(feature = "test_seam")]
        if n == "test_probe" {
            return Some(Kind::TestProbe);
        }
        Kind::ALL.iter().copied().find(|k| k.name() == n)
    }

    /// The word of the kind: empty when its key has no text.
    pub fn word(self) -> String {
        crate::strings::t(&format!("cli.waits.kind.{}", self.name()), &[])
    }

    /// The key of the kind's word on the pages.
    pub fn page_word_key(self) -> String {
        // A test seam: the probe's word on the pages has no text (T-14, S-1 state `unknown-kind`).
        #[cfg(feature = "test_seam")]
        if self == Kind::TestProbe && std::env::var_os("BF_TEST_NO_PAGE_WORD").is_some() {
            return "page.waits.kind.test_probe_without_text".to_string();
        }
        format!("page.waits.kind.{}", self.name())
    }
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The sentence of a step: the key of its kind, or of its kind and variant, with the named places
/// filled from the thing, the command and the scalar fields. Every value is text; control characters
/// are stripped by the fill.
pub fn sentence(kind: Kind, variant: &str, thing: &str, command: &str, fields: &Value) -> String {
    let base = format!("cli.waits.step.{}", kind.name());
    let key = if variant.is_empty() {
        base
    } else {
        let k = format!("{base}_{variant}");
        if crate::strings::raw(&k).is_some() {
            k
        } else {
            base
        }
    };
    let mut vals: Vec<(String, String)> = vec![
        ("thing".into(), thing.into()),
        ("command".into(), command.into()),
    ];
    let mut count = 0usize;
    if let Some(o) = fields.as_object() {
        for (k, v) in o {
            if let Some(t) = scalar(v) {
                vals.push((k.clone(), t));
            } else if let Some(a) = v.as_array() {
                count = count.max(a.len());
            }
        }
    }
    if !vals.iter().any(|(k, _)| k == "count") {
        vals.push(("count".into(), count.to_string()));
    }
    let refs: Vec<(&str, &str)> = vals.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    crate::strings::t(&key, &refs)
}

/// The hash of what the human is shown for a step: the kind, the variant, the thing and the text of the
/// sentence's key. It depends on nothing but those, so the event that begins the wait and the entry
/// read later hold the same value, and the decisions module can compare it (TH-6, D-52).
pub fn shown_hash_of(kind: Kind, variant: &str, thing: &str) -> String {
    let base = format!("cli.waits.step.{}", kind.name());
    let key = if variant.is_empty() {
        base
    } else {
        let k = format!("{base}_{variant}");
        if crate::strings::raw(&k).is_some() {
            k
        } else {
            base
        }
    };
    let text = crate::strings::raw(&key).unwrap_or("");
    crate::util::sha256_hex(format!("{}\n{variant}\n{thing}\n{text}", kind.name()).as_bytes())
}

/// The hash an event that begins a wait records, from the event's kind and data: `None` for an event
/// that begins no wait. The append writes it as the field `shown_hash` of the event (C-10, TH-6).
pub fn begin_hash(event: &str, data: &Value) -> Option<String> {
    let s = |k: &str| data[k].as_str().unwrap_or("").to_string();
    let (kind, variant, thing) = match event {
        "gate.open" => (Kind::Gate, "", s("gate")),
        "question.asked" => (Kind::WorkerQuestion, "", s("question")),
        "unit.park" => (Kind::Unit, "parked", s("unit")),
        "unit.scope.refused" => (Kind::Unit, "blocked", s("unit")),
        "evidence.outcome" => (
            Kind::Check,
            if s("outcome") == "unreachable" {
                "unreachable"
            } else {
                "failed"
            },
            s("check"),
        ),
        "wave.check.run" if data["state"] == "failed" => (Kind::Check, "failed", s("checkpoint")),
        "checkpoint.sync.park" => (Kind::SyncParked, "", s("checkpoint")),
        "checkpoint.fix.park" => (Kind::FixParked, "", s("checkpoint")),
        "checkpoint.fix.gap" => (Kind::FixParked, "gap", s("checkpoint")),
        "amend.open" => (
            Kind::Amendment,
            if data["repair"].as_bool() == Some(true) {
                "repair"
            } else {
                ""
            },
            s("amend"),
        ),
        _ => return None,
    };
    Some(shown_hash_of(kind, variant, &thing))
}

fn build_directive(kind: Kind, variant: &str, thing: &str, command: &str, mut d: Value) -> Value {
    d["role"] = json!("human");
    d["wait_kind"] = json!(kind.name());
    d["wait_variant"] = json!(variant);
    d["wait_thing"] = json!(thing);
    if d["command"].is_null() && !command.is_empty() {
        d["command"] = json!(command);
    }
    let step = sentence(kind, variant, thing, command, &d);
    d["step"] = json!(step);
    d
}

/// A directive for the human, built under a kind (D-61). The only function that builds one: no
/// other module writes the role `human` into a directive.
pub fn directive(kind: Kind, variant: &str, thing: &str, command: &str, d: Value) -> Value {
    build_directive(kind, variant, thing, command, d)
}

/// A line for the human that is information and asks no step: the same builder, marked `info`.
pub fn info_directive(kind: Kind, variant: &str, thing: &str, command: &str, d: Value) -> Value {
    let mut v = build_directive(kind, variant, thing, command, d);
    v["info"] = json!(true);
    v
}

/// What stops a space at its budget cap, by the one rule of the registry (D-58, R-17).
#[derive(Clone, Debug, PartialEq)]
pub struct CapStop {
    /// Empty for a cap that is reached, `unknown` for too many spends of unknown cost.
    pub variant: &'static str,
    pub spend: f64,
    pub cap: f64,
    pub unknown: u64,
    pub limit: u64,
    pub unit: String,
}

/// The one rule of the hold of the kind `budget_cap`: the space's spend against its cap, or more spends
/// of unknown cost than the limit of its policy. A space with no cap holds nothing.
pub fn cap_rule(cap: f64, limit: u64, unit: &str, spend: f64, unknown: u64) -> Option<CapStop> {
    if cap <= 0.0 {
        return None;
    }
    let variant = if spend >= cap {
        ""
    } else if unknown > limit {
        "unknown"
    } else {
        return None;
    };
    Some(CapStop {
        variant,
        spend,
        cap,
        unknown,
        limit,
        unit: unit.into(),
    })
}

/// The spend and the spends of unknown cost of the space of `p`: the intent in hand from its live
/// state, the others from their sealed summaries (so no other log is read).
fn space_totals(p: &Project, own: &State) -> (f64, u64) {
    let mut spend = own.cost;
    let mut unknown = own.unknown_costs;
    if let Ok(reg) = Registry::load(p) {
        for (space, name) in reg.intents.keys() {
            if space == p.space() && name != p.intent() {
                if let Ok((c, u)) = crate::summary::totals(p, space, name) {
                    spend += c;
                    unknown += u;
                }
            }
        }
    }
    // The work of the space itself and its sessions outside any intent count too (D-58, D-65).
    let (wc, wu) = crate::cost::workspace_totals(p, p.space());
    (spend + wc, unknown + wu)
}

/// The cap hold that stops the intent in hand, by the rule the list of what waits uses too (F-963).
pub fn cap_stop(p: &Project, own: &State) -> Option<CapStop> {
    let b = &p.policy.budget;
    if b.cap <= 0.0 {
        return None;
    }
    let (spend, unknown) = space_totals(p, own);
    cap_rule(b.cap, b.unknown_limit as u64, &b.unit, spend, unknown)
}

/// The refusal of `bf next` while a cap hold lasts: the hold of the kind `budget_cap`.
pub fn budget_cap_refusal(stop: &CapStop) -> Fail {
    let stem = if stop.variant == "unknown" {
        "cli.waits.hold.budget_cap_unknown"
    } else {
        "cli.waits.hold.budget_cap"
    };
    from_key(
        stem,
        &[
            ("spend", &format!("{:.2}", stop.spend)),
            ("cap", &format!("{:.2}", stop.cap)),
            ("unit", &stop.unit),
            ("unknown", &stop.unknown.to_string()),
            ("limit", &stop.limit.to_string()),
        ],
    )
}

/// The refusal of every command that works while the policy of the space waits to be accepted: the hold
/// of the kind `policy`, built here and nowhere else (D-61). `None` when the policy is accepted.
pub fn policy_refusal(p: &Project) -> Option<Fail> {
    use crate::store::PolicyState::*;
    let key = match p.policy_state {
        Accepted => return None,
        Changed if p.space() != crate::store::layout::DEFAULT_SPACE => {
            "policy.space.in_force_changed"
        }
        NeverAccepted => "policy.state.never",
        Changed => "policy.state.changed",
        CopyDamaged => "policy.state.damaged",
    };
    Some(from_key(key, &[("space", p.space())]))
}

/// One step the human is asked for in one intent.
#[derive(Clone, Debug)]
pub struct Entry {
    pub space: String,
    pub intent: String,
    pub kind: Kind,
    pub variant: String,
    pub thing: String,
    /// The recorded time the wait began, empty when the entry has no event (the kind `head`).
    pub since: String,
    pub command: String,
    pub link: String,
    pub fields: Value,
}

impl Entry {
    pub fn sentence(&self) -> String {
        sentence(
            self.kind,
            &self.variant,
            &self.thing,
            &self.command,
            &self.fields,
        )
    }

    /// The entry as data: every value a text, the kind a text with no list of allowed values.
    /// The hash of what the human is shown for this step: the kind, the thing and the sentence. The
    /// decisions module compares it with the hash of what the words answered (TH-6, D-52).
    pub fn shown_hash(&self) -> String {
        shown_hash_of(self.kind, &self.variant, &self.thing)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "space": self.space, "intent": self.intent,
            "kind": self.kind.name(), "variant": self.variant,
            "word_key": format!("cli.waits.kind.{}", self.kind.name()),
            "word": self.kind.word(),
            "sentence": self.sentence(),
            "thing": self.thing, "since": self.since, "command": self.command,
            "link": self.link, "fields": self.fields,
            "shown_hash": self.shown_hash(),
        })
    }

    /// The entry back from its data form, as the summary holds it. `None` for a kind this build does not
    /// know.
    pub fn from_json(v: &Value) -> Option<Entry> {
        let t = |k: &str| v[k].as_str().unwrap_or("").to_string();
        Some(Entry {
            space: t("space"),
            intent: t("intent"),
            kind: Kind::from_name(v["kind"].as_str()?)?,
            variant: t("variant"),
            thing: t("thing"),
            since: t("since"),
            command: t("command"),
            link: t("link"),
            fields: v["fields"].clone(),
        })
    }

    fn key(&self) -> (Kind, String, String) {
        (self.kind, self.variant.clone(), self.thing.clone())
    }
}

fn page_names(kind: Kind, d: &Value) -> Vec<String> {
    match (kind, d["action"].as_str().unwrap_or("")) {
        (Kind::Gate, _) => d["gate"]
            .as_str()
            .map(|g| format!("gate-{g}"))
            .into_iter()
            .collect(),
        (Kind::Questions, _) => d["stage"]
            .as_str()
            .map(|s| vec![format!("questions-{s}"), "questions".to_string()])
            .unwrap_or_default(),
        (Kind::WorkerQuestion, _) => d["unit"]
            .as_str()
            .map(|u| vec![format!("questions-{u}")])
            .unwrap_or_default(),
        (Kind::FixDesign, _) => d["checkpoint"]
            .as_str()
            .map(|k| vec![format!("checkpoint-{k}")])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The entry of a directive for the human that `bf next` builds, or none for a directive that is
/// no step of the human (an information line, or a directive of the conductor).
pub fn entry_of_directive(space: &str, intent: &str, st: &State, d: &Value) -> Option<Entry> {
    if d["role"] != "human" || d["info"] == true {
        return None;
    }
    let kind = Kind::from_name(d["wait_kind"].as_str()?)?;
    let mut fields = d.clone();
    if let Some(o) = fields.as_object_mut() {
        for k in [
            "role",
            "wait_kind",
            "wait_variant",
            "wait_thing",
            "step",
            "note",
            "waits",
        ] {
            o.remove(k);
        }
    }
    let link = page_names(kind, d)
        .iter()
        .find_map(|n| st.pages.get(n).map(|(u, _)| u.clone()))
        .unwrap_or_default();
    Some(Entry {
        space: space.into(),
        intent: intent.into(),
        kind,
        variant: d["wait_variant"].as_str().unwrap_or("").into(),
        thing: d["wait_thing"].as_str().unwrap_or("").into(),
        since: d["since"].as_str().unwrap_or("").into(),
        command: d["command"].as_str().unwrap_or("").into(),
        link,
        fields,
    })
}

/// The entries of one intent that its state alone gives: open gates, a parked sync, parked and
/// blocked units, a parked fix and amendments that wait. No record is read, so the summary of the
/// intent can hold them (C-11).
pub fn state_entries(space: &str, intent: &str, st: &State) -> Vec<Entry> {
    let mut out = Vec::new();
    let mk =
        |kind: Kind, variant: &str, thing: &str, since: &str, command: &str, fields: Value| Entry {
            space: space.into(),
            intent: intent.into(),
            kind,
            variant: variant.into(),
            thing: thing.into(),
            since: since.into(),
            command: command.into(),
            link: st
                .pages
                .get(&format!("gate-{thing}"))
                .map(|(u, _)| u.clone())
                .unwrap_or_default(),
            fields,
        };
    // A round is the human's step only once its page is recorded; before that the conductor publishes it.
    for g in st
        .gates
        .iter()
        .filter(|g| g.status == "open" && st.pages.contains_key(&format!("gate-{}", g.id)))
    {
        out.push(mk(
            Kind::Gate,
            "",
            &g.id,
            &g.open_at,
            "",
            json!({"gate": g.id, "gate_kind": g.kind, "decides_merge": g.kind == "checkpoint-step"}),
        ));
    }
    if let Some(so) = &st.sync_open {
        if !matches!(so.phase.as_str(), "resolve" | "review" | "blocked") {
            let release = format!(
                "bf checkpoint sync {} --release --quote \"<the human's words>\"",
                so.checkpoint
            );
            out.push(mk(
                Kind::SyncParked,
                "",
                &so.checkpoint,
                "",
                &release,
                json!({"checkpoint": so.checkpoint, "reason": so.reason}),
            ));
        }
    }
    for (id, u) in &st.units {
        if matches!(u.state.as_str(), "parked" | "blocked") {
            out.push(mk(
                Kind::Unit,
                &u.state,
                id,
                &u.last_at,
                "",
                json!({"unit": id, "state": u.state}),
            ));
        }
    }
    if let Some(f) = &st.ck_fix {
        if f.phase == "gap" {
            out.push(mk(
                Kind::FixParked,
                "gap",
                &f.checkpoint,
                "",
                "",
                json!({"checkpoint": f.checkpoint, "missing": f.missing.join("; ")}),
            ));
        } else if !matches!(f.phase.as_str(), "fix" | "scope" | "review" | "low") {
            out.push(mk(
                Kind::FixParked,
                "",
                &f.checkpoint,
                "",
                "",
                json!({"checkpoint": f.checkpoint, "reason": f.reason}),
            ));
        }
    }
    for a in &st.amends {
        if matches!(a.status.as_str(), "open" | "narrowed") && !crate::amend::is_repair(a) {
            out.push(mk(
                Kind::Amendment,
                "",
                &a.id,
                "",
                "",
                json!({"amendment": a.id, "ids": a.ids.join(", ")}),
            ));
        }
    }
    out
}

/// The entries of one intent: one for each directive for the human that `bf next` gives in the same
/// state (the same function builds them), the steps its state alone gives, and the two entries of the
/// kind `head` that begin outside the log, computed now (D-63). `q` is the project at the intent.
pub fn entries_of_intent(q: &Project, st: &State) -> Vec<Entry> {
    entries_with_main(q, st, None, true)
}

/// What the position of the main branch is, when the caller read it already: `None` for a branch
/// that holds, `Some((repository, detail))` for one that differs from its note.
pub type MainRead = Option<(String, String)>;

/// The steps of the intent that its state and its records give, with no entry of the kind `head`: the
/// directives for the human of `bf next` first, then what the state alone adds (D-61, one entry, two
/// readers).
fn body_entries(q: &Project, st: &State) -> Vec<Entry> {
    let (space, intent) = (q.space().to_string(), q.intent().to_string());
    let mut out: Vec<Entry> = Vec::new();
    for d in crate::run::human_directives(q, st).unwrap_or_default() {
        if let Some(e) = entry_of_directive(&space, &intent, st, &d) {
            if !out.iter().any(|x| x.key() == e.key()) {
                out.push(e);
            }
        }
    }
    for e in state_entries(&space, &intent, st) {
        if !out.iter().any(|x| x.key() == e.key()) {
            out.push(e);
        }
    }
    out
}

/// The same, with the position of the main branch given by a caller that read it already, so no git
/// call is made twice (`bf status` makes at most two). `body` is false for an intent that a hold of its
/// space stops: the steps the engine withholds because of the hold are not listed (R-17).
pub fn entries_with_main(
    q: &Project,
    st: &State,
    main: Option<MainRead>,
    body: bool,
) -> Vec<Entry> {
    let mut out = if body {
        body_entries(q, st)
    } else {
        state_entries(q.space(), q.intent(), st)
    };
    out.extend(head_entries(q, st, main));
    out
}

thread_local! {
    /// Set while the entries of a summary are built, so a summary read inside it builds no second set.
    static BUSY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The entries the intent's summary holds, as data: the same as `bf next` gives and `bf waiting` lists,
/// without the entries of the kind `head`, which are computed at every read (C-10, D-63). A step that
/// cannot be worked out leaves the steps of the state alone.
pub fn summary_entries(q: &Project, st: &State) -> Vec<Value> {
    let list = if BUSY.with(|b| b.get()) {
        state_entries(q.space(), q.intent(), st)
    } else {
        BUSY.with(|b| b.set(true));
        let e = body_entries(q, st);
        BUSY.with(|b| b.set(false));
        e
    };
    list.iter().map(Entry::to_json).collect()
}

/// The two entries of the kind `head`, computed at every read: a log that does not match its head,
/// and a main branch that differs from its note (D-63).
pub fn head_entries(q: &Project, st: &State, main: Option<MainRead>) -> Vec<Entry> {
    let mk = |variant: &str, thing: &str, reason: &str| Entry {
        space: q.space().into(),
        intent: q.intent().into(),
        kind: Kind::Head,
        variant: variant.into(),
        thing: thing.into(),
        since: String::new(),
        command: String::new(),
        link: String::new(),
        fields: json!({"reason": reason}),
    };
    let mut out = Vec::new();
    if !st.chain_ok {
        out.push(mk("log", "log", ""));
    }
    let read = match main {
        Some(m) => m,
        None if q.repos.is_empty() => None,
        None => crate::run::main_position(q, st)
            .ok()
            .filter(|m| m.moved)
            .map(|m| (m.repo, m.detail)),
    };
    if let Some((repo, detail)) = read {
        out.push(mk("main", &repo, &detail));
    }
    out
}

/// A hold of a space with the intents it stops (D-32). Drawn once for the space.
#[derive(Clone, Debug)]
pub struct Hold {
    pub space: String,
    pub kind: Kind,
    pub variant: String,
    pub spend: Option<f64>,
    pub cap: f64,
    pub unit: String,
    /// For a cap held by unknown costs: their number and the limit of the space's policy.
    pub unknown: u64,
    pub limit: u64,
    /// The intents it stops, by name and state word.
    pub intents: Vec<(String, String)>,
}

impl Hold {
    /// The fields the sentence and the data carry, every value a text. `cause` says whether the cap was
    /// reached or unknown costs caused the hold (D-58, TH-12).
    fn fields(&self, state: Option<&str>) -> Value {
        let mut f = json!({"space": self.space,
            "spend": format!("{:.2}", self.spend.unwrap_or(0.0)),
            "cap": format!("{:.2}", self.cap), "unit": self.unit,
            "unknown": self.unknown.to_string(), "limit": self.limit.to_string(),
            "cause": if self.variant == "unknown" { "unknown" } else { "reached" }});
        if let Some(s) = state {
            f["state"] = json!(s);
        }
        f
    }

    pub fn sentence(&self) -> String {
        sentence(
            self.kind,
            &self.variant,
            &self.space,
            "",
            &self.fields(None),
        )
    }

    pub fn to_json(&self) -> Value {
        let mut v = json!({
            "space": self.space, "kind": self.kind.name(), "variant": self.variant,
            "word_key": format!("cli.waits.kind.{}", self.kind.name()),
            "word": self.kind.word(),
            "sentence": self.sentence(),
            "spend": self.spend, "cap": self.cap,
            "intents": self.intents.iter().map(|(n, s)| json!({"intent": n, "state": s})).collect::<Vec<_>>(),
        });
        if self.kind == Kind::BudgetCap {
            v["cause"] = json!(if self.variant == "unknown" {
                "unknown"
            } else {
                "reached"
            });
            v["unknown"] = json!(self.unknown);
            v["limit"] = json!(self.limit);
        }
        v
    }

    /// The entry the hold is for one intent it stops.
    pub fn entry_for(&self, intent: &str, state: &str) -> Entry {
        Entry {
            space: self.space.clone(),
            intent: intent.into(),
            kind: self.kind,
            variant: self.variant.clone(),
            thing: self.space.clone(),
            since: String::new(),
            command: String::new(),
            link: String::new(),
            fields: self.fields(Some(state)),
        }
    }
}

/// What a hold of a space needs of each intent of it.
struct Row {
    space: String,
    intent: String,
    archived: bool,
    state: IState,
    spend: Option<f64>,
    unknown: u64,
    amendment_open: bool,
}

fn rows(p: &Project) -> R<Vec<Row>> {
    let reg = Registry::load(p)?;
    let mut out = Vec::new();
    for ((space, name), info) in &reg.intents {
        // An intent whose log cannot be read is listed by its own entry of the kind `head`, and the
        // holds of its space go on without it.
        let Ok(s) = crate::summary::read_state(p, space, name) else {
            continue;
        };
        out.push(Row {
            space: space.clone(),
            intent: name.clone(),
            archived: info.archived,
            state: s.state(),
            spend: s.spend,
            unknown: s.unknown,
            amendment_open: s.waits.iter().any(|w| w["kind"] == Kind::Amendment.name()),
        });
    }
    Ok(out)
}

/// The holds `policy` and `budget_cap` of every space, computed live, each with the intents it stops
/// by the rule of D-32: those in design, those that build and a complete intent with an open
/// amendment; a complete intent with nothing open and an archived intent are not stopped.
pub fn holds(p: &Project) -> R<Vec<Hold>> {
    let rs = rows(p)?;
    let spaces: BTreeSet<&str> = rs.iter().map(|r| r.space.as_str()).collect();
    let mut out = Vec::new();
    for space in spaces {
        let mine: Vec<&Row> = rs.iter().filter(|r| r.space == space).collect();
        let stopped: Vec<(String, String)> = mine
            .iter()
            .filter(|r| !r.archived && (r.state != IState::Complete || r.amendment_open))
            .map(|r| (r.intent.clone(), r.state.word().to_string()))
            .collect();
        if stopped.is_empty() {
            continue;
        }
        let Some(first) = mine.iter().find(|r| !r.archived) else {
            continue;
        };
        let Ok(mut q) = p.clone().with_intent(space, &first.intent) else {
            continue;
        };
        if q.reload_policy().is_err() {
            continue;
        }
        if q.policy_state != crate::store::PolicyState::Accepted {
            out.push(Hold {
                space: space.into(),
                kind: Kind::Policy,
                variant: String::new(),
                spend: None,
                cap: 0.0,
                unit: q.policy.budget.unit.clone(),
                unknown: 0,
                limit: 0,
                intents: stopped.clone(),
            });
        }
        let b = &q.policy.budget;
        let (wc, wu) = crate::cost::workspace_totals(p, space);
        let spend: f64 = mine.iter().filter_map(|r| r.spend).sum::<f64>() + wc;
        let unknown: u64 = mine.iter().map(|r| r.unknown).sum::<u64>() + wu;
        if let Some(stop) = cap_rule(b.cap, b.unknown_limit as u64, &b.unit, spend, unknown) {
            out.push(Hold {
                space: space.into(),
                kind: Kind::BudgetCap,
                variant: stop.variant.into(),
                spend: Some(stop.spend),
                cap: stop.cap,
                unit: stop.unit,
                unknown: stop.unknown,
                limit: stop.limit,
                intents: stopped,
            });
        }
    }
    Ok(out)
}

/// Everything `bf waiting` lists.
#[derive(Clone, Debug, Default)]
pub struct Waiting {
    /// One entry for each step of the human in each intent, the stops of a hold of a space included.
    pub entries: Vec<Entry>,
    /// The holds of the spaces, each once.
    pub holds: Vec<Hold>,
    /// The spaces with proposed rules that wait, with their number and the link.
    pub proposals: Vec<Value>,
    /// The changes of a space's files that wait: space, number of files, time, link.
    pub space_changes: Vec<Value>,
    /// The checks that waited longer than ten minutes for a place of the heavy checks: information.
    pub heavy: Vec<crate::evidence::HeavyWait>,
}

/// The line of a check that has waited long for a place of the heavy checks, told as information with
/// its space, its intent and the holders (`cli.waiting.note.heavy_wait`, S-15).
pub fn heavy_line(w: &crate::evidence::HeavyWait) -> String {
    crate::strings::info(&crate::strings::t(
        "cli.waiting.note.heavy_wait",
        &[
            ("space", &w.space),
            ("intent", &w.intent),
            ("check", &w.check),
            ("waited", &(w.waited_seconds / 60).to_string()),
            ("limit", &(w.limit_seconds / 60).to_string()),
            ("holders", &w.holder_text()),
        ],
    ))
}

/// The same line as `bf status` tells it for the intent in hand (`cli.status.note.heavy_wait`).
pub fn heavy_status_line(w: &crate::evidence::HeavyWait) -> String {
    crate::strings::info(&crate::strings::t(
        "cli.status.note.heavy_wait",
        &[
            ("check", &w.check),
            ("waited", &(w.waited_seconds / 60).to_string()),
            ("limit", &(w.limit_seconds / 60).to_string()),
            ("holders", &w.holder_text()),
        ],
    ))
}

/// The line `bf doctor` prints for a check that has waited long, for any intent of the workspace
/// (`cli.doctor.heavy_wait`): the words of the line of `bf status` with the space and the intent of the
/// ticket first, or those words alone when the ticket names neither.
pub fn heavy_doctor_line(w: &crate::evidence::HeavyWait) -> String {
    if w.space.is_empty() && w.intent.is_empty() {
        return heavy_status_line(w);
    }
    crate::strings::info(&crate::strings::t(
        "cli.doctor.heavy_wait",
        &[
            ("space", &w.space),
            ("intent", &w.intent),
            ("check", &w.check),
            ("waited", &(w.waited_seconds / 60).to_string()),
            ("limit", &(w.limit_seconds / 60).to_string()),
            ("holders", &w.holder_text()),
        ],
    ))
}

impl Waiting {
    /// The number of intents that wait.
    pub fn intents_waiting(&self) -> usize {
        self.entries
            .iter()
            .map(|e| (e.space.clone(), e.intent.clone()))
            .collect::<BTreeSet<_>>()
            .len()
    }

    /// True only for an empty list built from current summaries and live holds (TH-16): no entry, no
    /// hold, no proposal and no change of a space's files waits.
    pub fn nothing(&self) -> bool {
        self.entries.is_empty()
            && self.holds.is_empty()
            && self.proposals.is_empty()
            && self.space_changes.is_empty()
    }

    pub fn to_json(&self) -> Value {
        json!({
            "entries": self.entries.iter().map(Entry::to_json).collect::<Vec<_>>(),
            "holds": self.holds.iter().map(Hold::to_json).collect::<Vec<_>>(),
            "proposals": self.proposals,
            "space_changes": self.space_changes,
            "heavy_waits": self.heavy.iter().map(|w| w.to_json()).collect::<Vec<_>>(),
            "count": {"entries": self.entries.len(), "intents": self.intents_waiting()},
            "nothing_waits": self.nothing(),
        })
    }
}

/// True when the main branch of every repository of `q` stands where the head records it, from one read
/// of the branches and no replay: only an intent where this is false needs its log read for the entry
/// of the kind `head` that names the main branch (D-63).
fn main_holds(q: &Project) -> bool {
    let head = events::read_head(q);
    q.repos.iter().all(|r| {
        let h = crate::gitx::heads(&r.path);
        let recorded = head.as_ref().and_then(|h| h.commit_of(&r.name));
        if h.has(&r.branch) {
            recorded.as_deref() == h.tip(&r.branch).as_deref()
        } else {
            recorded.is_none()
        }
    })
}

/// The entry of the kind `head` for a log that does not match its head (D-63).
fn log_head_entry(space: &str, name: &str) -> Entry {
    Entry {
        space: space.into(),
        intent: name.into(),
        kind: Kind::Head,
        variant: "log".into(),
        thing: "log".into(),
        since: String::new(),
        command: String::new(),
        link: String::new(),
        fields: json!({"reason": ""}),
    }
}

/// True when the last line of the intent's log is the event the head names (its count and its hash),
/// from one read of the file and no replay: a log cut or grown outside the engine does not match.
fn log_matches_head(q: &Project) -> bool {
    let Some(head) = events::read_head(q) else {
        return true;
    };
    let Ok(text) = std::fs::read_to_string(events::Place::Intent.log_path(q)) else {
        return head.count == 0;
    };
    let last: Value = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .and_then(|l| serde_json::from_str(l).ok())
        .unwrap_or(Value::Null);
    last["seq"].as_u64().unwrap_or(0) == head.count
        && last["h"].as_str().unwrap_or("") == head.last_hash
}

/// The page links of the intents of a space, by page name, read from the logs of that space only.
fn space_pages(p: &Project, reg: &Registry, space: &str) -> BTreeMap<String, String> {
    let mut pages = BTreeMap::new();
    for (sp, name) in reg.intents.keys() {
        if sp != space {
            continue;
        }
        if let Ok(q) = p.clone().with_intent(sp, name) {
            if let Ok(st) = events::replay(&q) {
                for (n, (url, _)) in &st.pages {
                    pages.entry(n.clone()).or_insert(url.clone());
                }
            }
        }
    }
    pages
}

/// The list across the workspace: the entries of every intent from its sealed summary (rebuilt from the
/// log when it is stale, TH-16), the entries of the kind `head` computed now, the holds of the spaces
/// computed live, a hold of a space drawn once (S-15). A log is replayed only for an intent whose main
/// branch differs from its note, and for the page links of a space that holds a change or a proposal.
pub fn list(p: &Project) -> R<Waiting> {
    let reg = Registry::load(p)?;
    let hs = holds(p)?;
    let mut w = Waiting {
        holds: hs.clone(),
        ..Default::default()
    };
    for ((space, name), info) in &reg.intents {
        if info.archived {
            continue;
        }
        let q = p.clone().with_intent(space, name)?;
        let stopped = hs
            .iter()
            .any(|h| &h.space == space && h.intents.iter().any(|(n, _)| n == name));
        match crate::summary::read(p, space, name) {
            Ok(s) => {
                for v in &s.waits {
                    let Some(e) = Entry::from_json(v) else {
                        continue;
                    };
                    // A step the engine withholds because of a hold of the space has no row (R-17).
                    let kept = !stopped
                        || matches!(
                            e.kind,
                            Kind::Gate | Kind::SyncParked | Kind::Unit | Kind::FixParked
                        )
                        || (e.kind == Kind::Amendment && e.variant.is_empty());
                    if kept {
                        w.entries.push(e);
                    }
                }
                if !log_matches_head(&q) {
                    w.entries.push(log_head_entry(space, name));
                } else if !q.repos.is_empty() && !main_holds(&q) {
                    if let Ok(st) = events::replay(&q) {
                        w.entries.extend(head_entries(&q, &st, None));
                    }
                }
            }
            Err(_) => w.entries.push(log_head_entry(space, name)),
        }
        for h in &hs {
            if &h.space == space {
                if let Some((_, state)) = h.intents.iter().find(|(n, _)| n == name) {
                    w.entries.push(h.entry_for(name, state));
                }
            }
        }
    }
    w.entries.sort_by(|a, b| {
        let hold = |e: &Entry| !matches!(e.kind, Kind::Policy | Kind::BudgetCap);
        (&a.space, &a.intent, hold(a), &a.since).cmp(&(&b.space, &b.intent, hold(b), &b.since))
    });
    let link_of = |space: &str, names: [String; 2]| -> String {
        let pages = space_pages(p, &reg, space);
        names
            .iter()
            .find_map(|n| pages.get(n).cloned())
            .unwrap_or_default()
    };
    if let Ok(ws) = events::replay_workspace(p) {
        for (space, c) in &ws.waiting {
            w.space_changes.push(json!({
                "space": space, "files": c.paths.len(), "since": c.at,
                "link": link_of(space, [format!("space-{space}"), "space".to_string()]),
            }));
        }
    }
    for (space, count) in proposed_rules(p) {
        w.proposals.push(json!({
            "space": space, "count": count,
            "link": link_of(&space, [format!("rules-{space}"), "rules".to_string()]),
        }));
    }
    w.heavy = crate::evidence::long_wait_rows(p);
    Ok(w)
}

/// The proposed rules that wait in each space, from the workspace log: a rule proposed and neither
/// accepted, declined nor retired. They hold no work (R-25).
fn proposed_rules(p: &Project) -> BTreeMap<String, usize> {
    let mut open: BTreeMap<(String, String), ()> = BTreeMap::new();
    let Ok(log) = events::load_workspace_log(p) else {
        return BTreeMap::new();
    };
    for ev in &log.events {
        let space = ev["space"].as_str().unwrap_or("").to_string();
        let id = ev["rule"]
            .as_str()
            .or(ev["id"].as_str())
            .unwrap_or("")
            .to_string();
        match ev["kind"].as_str().unwrap_or("") {
            "rule.proposed" => {
                open.insert((space, id), ());
            }
            "rule.accepted" | "rule.declined" | "rule.retired" => {
                open.remove(&(space, id));
            }
            _ => {}
        }
    }
    let mut by: BTreeMap<String, usize> = BTreeMap::new();
    for (space, _) in open.keys() {
        *by.entry(space.clone()).or_default() += 1;
    }
    by
}

/// The entries of the intent in hand for `bf status`: the holds of its space that stop it first, then
/// its own entries, from the same function `bf waiting` reads.
pub fn intent_entries(p: &Project, main: Option<MainRead>) -> R<Vec<Entry>> {
    let st = events::replay(p)?;
    let mut out = Vec::new();
    let mut stopped = false;
    for h in holds(p)? {
        if h.space == p.space() {
            if let Some((_, state)) = h.intents.iter().find(|(n, _)| n == p.intent()) {
                out.push(h.entry_for(p.intent(), state));
                stopped = true;
            }
        }
    }
    out.extend(entries_with_main(p, &st, main, !stopped));
    Ok(out)
}

/// The number of other intents that wait, from their sealed summaries and the live holds only, so a
/// command of one intent reads no other intent's log (T-3). The intent in hand is left out.
pub fn others_waiting(p: &Project) -> usize {
    let Ok(rs) = rows(p) else { return 0 };
    let Ok(hs) = holds(p) else { return 0 };
    let mut set: BTreeSet<(String, String)> = BTreeSet::new();
    for r in &rs {
        if r.archived {
            continue;
        }
        if let Ok(s) = crate::summary::read(p, &r.space, &r.intent) {
            if !s.waits.is_empty() {
                set.insert((r.space.clone(), r.intent.clone()));
            }
        }
    }
    for h in &hs {
        for (n, _) in &h.intents {
            set.insert((h.space.clone(), n.clone()));
        }
    }
    set.remove(&(p.space().to_string(), p.intent().to_string()));
    set.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_its_name_in_the_list_of_sentences() {
        for k in Kind::ALL {
            assert_eq!(NAMES[k as usize], k.name());
            assert!(SENTENCES.contains(&k.name()), "{}", k.name());
            assert!(
                crate::strings::raw(&format!("cli.waits.step.{}", k.name())).is_some(),
                "{}",
                k.name()
            );
            assert_eq!(Kind::from_name(k.name()), Some(k));
        }
        for v in SENTENCES {
            assert!(
                crate::strings::raw(&format!("cli.waits.step.{v}")).is_some(),
                "{v}"
            );
        }
    }

    #[test]
    fn a_directive_for_the_human_carries_its_kind_and_sentence() {
        let d = directive(
            Kind::Unit,
            "parked",
            "U-1",
            "",
            json!({"action": "decide-unit", "unit": "U-1", "state": "parked"}),
        );
        assert_eq!(d["role"], "human");
        assert_eq!(d["wait_kind"], "unit");
        assert!(d["step"].as_str().unwrap().contains("U-1"));
        let i = info_directive(Kind::Findings, "waiting", "K-1", "", json!({}));
        assert_eq!(i["info"], true);
    }
}
