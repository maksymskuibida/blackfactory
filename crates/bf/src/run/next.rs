//! `bf next`: the directives, the tier of each role and the budget check.

use super::*;
use crate::strings;
use crate::waits::{self, Kind};

pub(crate) fn tier_for(p: &Project, unit: &Value, role: &str) -> String {
    if let Some(t) = unit.get("tier").and_then(|v| v.as_str()) {
        if role == "builder" {
            return t.to_string();
        }
    }
    match role {
        "reviewer" => p.policy.tiers.reviewer.clone(),
        "verifier" => p.policy.tiers.verifier.clone(),
        _ => p.policy.tiers.builder.clone(),
    }
}

/// The tier, the effort and any model named for a kind of work, as the policy in force has them.
pub fn work_entry(p: &Project, kind: &str) -> Value {
    let mut e = json!({"tier": p.policy.tiers.get(kind), "effort": p.policy.efforts.get(kind)});
    if let Some(m) = p.policy.models.get(kind).filter(|m| !m.is_empty()) {
        e["model"] = json!(m);
    }
    e
}

/// Every kind of work with its entry: what `bf policy` prints beside the rest of the policy.
pub fn work_policy(p: &Project) -> Value {
    let mut m = serde_json::Map::new();
    for k in crate::store::WORK_KINDS {
        m.insert(k.to_string(), work_entry(p, k));
    }
    Value::Object(m)
}

/// The kind of work a directive asks for.
fn directive_kind(d: &Value) -> &'static str {
    match d["work"].as_str() {
        Some("designer") => return "designer",
        Some("amender") => return "amender",
        _ => {}
    }
    match d["role"].as_str().unwrap_or("") {
        "builder" => "builder",
        "reviewer" if !d["checkpoint"].is_null() => "checkpoint_reviewer",
        "reviewer" => "reviewer",
        "verifier" => "verifier",
        "uiux-verifier" => "verifier",
        "security-auditor" | "legal-auditor" => "reviewer",
        // The fix designer runs at the tier and the effort the policy gives it (R-64): strong as shipped.
        "fix-designer" => "fix_designer",
        "knowledge-writer" => "knowledge_writer",
        "rule-proposer" => "rule_proposer",
        _ => "conductor",
    }
}

/// Put the tier and the effort of its kind of work (and any model) on a directive. A unit's own tier
/// on a builder's directive stays.
fn add_work(p: &Project, d: &mut Value) {
    let e = work_entry(p, directive_kind(d));
    if d["tier"].is_null() || d["role"] != "builder" {
        d["tier"] = e["tier"].clone();
    }
    d["effort"] = e["effort"].clone();
    if !e["model"].is_null() {
        d["model"] = e["model"].clone();
    }
}

/// Whether the budget cap hold stops this intent: `bf next` refuses, and the checkpoints' findings are
/// held. The one rule is the wait registry's: the space's spend against its cap, or too many spends of
/// unknown cost (D-58, R-17).
pub fn budget_reached(p: &Project, st: &State) -> bool {
    waits::cap_stop(p, st).is_some()
}

pub(crate) fn budget_check(p: &Project, st: &State) -> R<()> {
    match waits::cap_stop(p, st) {
        Some(stop) => Err(waits::budget_cap_refusal(&stop)),
        None => Ok(()),
    }
}

/// The kind of work the records of a design step are: a designer's, or an amender's while an amendment
/// is open (R-46).
fn add_records_work(st: &State) -> &'static str {
    if st
        .amends
        .iter()
        .any(|a| !crate::amend::is_repair(a) && matches!(a.status.as_str(), "open" | "narrowed"))
    {
        "amender"
    } else {
        "designer"
    }
}

/// The open questions of one design stage, by ID.
fn open_stage_questions(p: &Project, stage: &str) -> Vec<String> {
    let mut ids: Vec<String> = p
        .list_records(schema::kind_by_name("question"))
        .unwrap_or_default()
        .iter()
        .filter(|q| s(q, "stage") == stage && q.get("answer").is_none())
        .map(|q| s(q, "id").to_string())
        .collect();
    ids.sort();
    ids
}

/// The directives of a design stage, while the plan gate is not approved. The first design gate that is
/// neither approved nor skipped is the one to offer: decide it if it is open; answer the stage's open
/// questions, which come before its gate; add the records it lacks; or open it (R-46).
pub(crate) fn design_directives(p: &Project, st: &State) -> Vec<Value> {
    let kind = gates::first_unpassed_design_gate(st);
    if let Some(g) = st.latest_gate(kind, None).filter(|g| g.status == "open") {
        return vec![waits::directive(
            Kind::Gate,
            "",
            &g.id,
            "",
            json!({"action": "decide-gate", "gate": g.id, "gate_kind": kind,
            "decides_merge": false, "since": g.open_at,
            "note": crate::strings::t("cli.design.next.decide_gate", &[("kind", kind)])}),
        )];
    }
    let open_q = open_stage_questions(p, kind);
    if !open_q.is_empty() {
        let ids = open_q.join(", ");
        return vec![waits::directive(
            Kind::Questions,
            "",
            kind,
            "",
            json!({"action": "answer-question", "stage": kind,
            "question": open_q[0], "questions": open_q,
            "note": crate::strings::t("cli.design.next.answer_questions", &[("stage", kind), ("ids", &ids)])}),
        )];
    }
    if let Some(why) = gates::open_blocker(p, st, kind) {
        let mut d = json!({"role": "conductor", "action": "add-records", "work": add_records_work(st), "gate_kind": kind, "missing": why,
            "note": crate::strings::t("cli.design.next.add_records", &[("kind", kind), ("why", &why)])});
        if kind == "ui" {
            // A product with no interface needs no screen: the human can skip the gate.
            d["skip_command"] = json!("bf gate skip ui --quote \"<the human's words>\"");
            d["note"] = json!(crate::strings::t(
                "cli.design.next.add_records_ui",
                &[("why", &why)]
            ));
        }
        return vec![d];
    }
    let command = format!("bf gate open {kind}");
    vec![waits::directive(
        Kind::Gate,
        "open",
        kind,
        &command,
        json!({"action": "open-gate", "gate_kind": kind, "command": command}),
    )]
}

/// `bf next` before a run, while the plan gate is not approved: the design directives, no run.
fn design_raw(p: &Project, st: &State) -> Value {
    json!({"run": Value::Null, "directives": design_directives(p, st), "waiting": Vec::<String>::new()})
}

/// The directives while the latest plan gate of the run is not approved (`open_gate` is its ID when it is
/// open). With the gates in order, the one to offer is the first that is not approved or skipped: decide it
/// if it is open, otherwise open it, or say which record is missing for it to open.
pub(crate) fn run_hold_directives(p: &Project, st: &State, open_gate: Option<&str>) -> Vec<Value> {
    let mut directives: Vec<Value> = Vec::new();
    if p.policy.gates.in_order {
        return design_directives(p, st);
    }
    if let Some(g) = open_gate {
        directives.push(waits::directive(
            Kind::Gate,
            "",
            g,
            "",
            json!({"action": "decide-gate", "gate": g, "gate_kind": "plan", "decides_merge": false,
                "note": crate::strings::t("cli.design.next.decide_gate", &[("kind", "plan")])}),
        ));
        return directives;
    }
    // The run's two plan questions come first: the plan gate does not open until both are answered.
    if let Some(r) = st.active_run().filter(|_| {
        plan::load(p)
            .map(|pl| !pl.units.is_empty())
            .unwrap_or(false)
    }) {
        let _ = r;
        directives.extend(plan_question_directives(st));
    }
    directives.push(waits::directive(
        Kind::Gate,
        "open",
        "plan",
        "bf gate open plan",
        json!({"action": "open-gate", "gate_kind": "plan", "command": "bf gate open plan"}),
    ));
    directives
}

/// The directives for the run's unanswered plan questions: one step of the human for each (R-18).
pub(crate) fn plan_question_directives(st: &State) -> Vec<Value> {
    unanswered_questions(st)
        .into_iter()
        .map(|(action, command, _)| {
            let variant = if action == "answer-wave-checks" { "wave" } else { "unit" };
            waits::directive(
                Kind::PlanQuestions,
                variant,
                &crate::strings::t(&format!("cli.waits.plan_question.{variant}"), &[]),
                command,
                json!({"action": if variant == "wave" { "answer-wave-checks" } else { "answer-unit-checks" }, "command": command,
                    "note": crate::strings::t(&format!("cli.waits.note.plan_question.{variant}"), &[])}),
            )
        })
        .collect()
}

pub(crate) fn next_raw(p: &Project) -> R<Value> {
    // The holds are logged before the directives are worked out, so the one predicate and the log agree.
    observe_holds(p)?;
    let st = events::require_chain(p)?;
    let run = need_run(&st)?;
    budget_check(p, &st)?;
    next_body(p, &st, run)
}

/// The human's steps of a run that `bf next` gives, which the list of what waits reads too (R-14, D-61):
/// the design directives before a run, and the steps of a running intent. It writes nothing, takes no
/// hold into the log and makes no refusal for a policy or a cap: those are the holds of the space.
pub(crate) fn human_directives(p: &Project, st: &State) -> R<Vec<Value>> {
    let mut ds: Vec<Value> = if st.active_run().is_none() && !st.gate_passed("plan", None) {
        design_directives(p, st)
    } else if let Ok(run) = need_run(st) {
        let v = next_body(p, st, run)?;
        v["directives"].as_array().cloned().unwrap_or_default()
    } else {
        Vec::new()
    };
    // A unit whose report is being taken gets no new directive, as in `bf next` (R-34).
    ds.retain(|d| {
        let id = d["unit"]
            .as_str()
            .or(d["checkpoint"].as_str())
            .unwrap_or("");
        id.is_empty() || crate::lock::taking_open(p, id).is_none()
    });
    // A gate whose round has no page yet is the conductor's step, not the human's (as in `bf next`).
    ds.retain(|d| {
        d["role"] == "human" && d["info"] != true && publish_gate_page_directive(st, d).is_none()
    });
    Ok(ds)
}

/// Units of one checkpoint that are reviewed and ready together are offered as one landing: one directive
/// with every id and the one command that lands them, so the suite runs once for them. The directive of
/// the first of them takes the place of the others'. A unit the landing rules refuse keeps its own
/// directive, whose command meets the refusal.
fn group_lands(
    p: &Project,
    st: &State,
    pl: &plan::Plan,
    receipts: &[evidence::Receipt],
    lands: &[(String, String, usize)],
    directives: &mut Vec<Value>,
) {
    let mut drop: Vec<usize> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for (k, _, _) in lands {
        if seen.contains(&k.as_str()) {
            continue;
        }
        seen.push(k);
        let of_k: Vec<&(String, String, usize)> = lands.iter().filter(|l| &l.0 == k).collect();
        if of_k.len() < 2 {
            continue;
        }
        let together: Vec<&&(String, String, usize)> = of_k
            .iter()
            .filter(|l| super::land::passes_landing_rules(p, st, pl, receipts, &l.1))
            .collect();
        if together.len() < 2 {
            continue;
        }
        let ids: Vec<String> = together.iter().map(|l| l.1.clone()).collect();
        let command = super::land::land_command(&ids);
        let first = together[0].2;
        directives[first] = json!({
            "role": "engine", "action": "land", "unit": ids[0], "units": ids, "command": command,
            "note": crate::strings::t(
                "land_merge.next.together",
                &[("units", &ids.join(", ")), ("command", &command)],
            ),
        });
        drop.extend(together.iter().skip(1).map(|l| l.2));
    }
    if !drop.is_empty() {
        let mut i = 0;
        directives.retain(|_| {
            let keep = !drop.contains(&i);
            i += 1;
            keep
        });
    }
}

// The body keeps the shape it had when it owned its state: its calls borrow `&st` as before.
#[allow(clippy::needless_borrow)]
fn next_body(p: &Project, st: &State, run: String) -> R<Value> {
    let pl = plan::load(p)?;
    let receipts = evidence::load_receipts(p)?;
    let mut directives: Vec<Value> = Vec::new();
    let mut waiting: Vec<String> = Vec::new();
    // A kind added behind the test flag (T-14): one call where the step arises, and nothing else.
    #[cfg(feature = "test_seam")]
    if std::env::var_os("BF_TEST_EXTRA_KIND").is_some() {
        directives.push(waits::directive(
            Kind::TestProbe,
            "",
            "probe-1",
            "",
            json!({"action": "test-probe"}),
        ));
    }

    // The latest plan gate not approved: `bf next` returns before its checkpoints, and the predicate holds.
    match events::run_hold(&st) {
        Some(events::RunHold::Open { gate }) => {
            return Ok(
                json!({"run": run, "directives": run_hold_directives(p, &st, Some(&gate)), "waiting": waiting}),
            );
        }
        Some(events::RunHold::NotOpen { .. }) => {
            return Ok(
                json!({"run": run, "directives": run_hold_directives(p, &st, None), "waiting": waiting}),
            );
        }
        None => {
            // A run that has not answered a plan question is asked it now; no unit starts until then.
            if !pl.units.is_empty() {
                directives.extend(plan_question_directives(&st));
            }
        }
    }
    // An open sync of the main branch into a checkpoint: nothing else starts until it is settled.
    if let Some(so) = &st.sync_open {
        let k = &so.checkpoint;
        let wc = p.copy_dir(k).to_string_lossy().to_string();
        let lim = json!({"max_rounds": p.policy.limits.max_rounds, "round": so.rounds, "idle_minutes": p.policy.limits.idle_minutes,
               "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }});
        let brief = |role: &str| {
            p.briefs_dir()
                .join(format!("{k}-{role}.md"))
                .to_string_lossy()
                .to_string()
        };
        let mut d = match so.phase.as_str() {
            "resolve" => json!({"role": "builder", "action": "resolve-sync", "checkpoint": k,
                "tier": p.policy.tiers.builder, "working_copy": wc, "brief": brief("builder"), "limits": lim,
                "files": sync_files(so),
                "may_change": sync_allowed(so),
                "failing_checks": so.failed.iter().filter_map(|f| f["check"].as_str()).collect::<Vec<_>>(),
                "commands": [format!("bf brief {k} --role builder")],
                "abort_command": format!("bf checkpoint sync {k} --abort")}),
            "review" => json!({"role": "reviewer", "action": "review-sync", "checkpoint": k,
                "tier": p.policy.tiers.reviewer, "working_copy": wc, "brief": brief("reviewer"), "limits": lim,
                "files": sync_files(so),
                "commands": [format!("bf brief {k} --role reviewer")],
                "abort_command": format!("bf checkpoint sync {k} --abort")}),
            "blocked" => match super::sync_release::directive(p, &st, so, &mut waiting) {
                Some(d) => d,
                None => {
                    return Ok(json!({"run": run, "directives": directives, "waiting": waiting}))
                }
            },
            _ => waits::directive(
                Kind::SyncParked,
                "",
                k,
                &format!("bf checkpoint sync {k} --release --quote \"<the human's words>\""),
                json!({"action": "decide-sync", "checkpoint": k, "reason": so.reason,
                "note": crate::strings::t("cli.waits.note.sync_parked", &[("checkpoint", k), ("reason", &so.reason)]),
                "release_command": format!("bf checkpoint sync {k} --release --quote \"<the human's words>\""),
                "abort_command": format!("bf checkpoint sync {k} --abort")}),
            ),
        };
        d["note_sync"] = json!(strings::t(
            "sweep_core.run_next.next_body.1",
            &[("k", &k.to_string())]
        ));
        directives.push(d);
        return Ok(json!({"run": run, "directives": directives, "waiting": waiting}));
    }
    // An open fix of a checkpoint: it is settled before anything else starts.
    if let Some(f) = &st.ck_fix {
        let mut d = crate::ckfix::directive(p, &st, f);
        if f.source == "wave" {
            // A fix of a wave check does not hold the next wave back: its units are built without
            // waiting, and only their landing waits for the wave check to pass.
            d["note_fix"] = json!(strings::t(
                "sweep_core.run_next.next_body.2",
                &[
                    ("wave", &f.wave.to_string()),
                    ("checkpoint", &f.checkpoint.to_string())
                ]
            ));
            directives.push(d);
        } else {
            d["note_fix"] = json!(strings::t(
                "sweep_core.run_next.next_body.3",
                &[("checkpoint", &f.checkpoint.to_string())]
            ));
            directives.push(d);
            return Ok(json!({"run": run, "directives": directives, "waiting": waiting}));
        }
    }
    let limits = |us_rounds: u32| {
        json!({"max_rounds": p.policy.limits.max_rounds, "round": us_rounds, "idle_minutes": p.policy.limits.idle_minutes,
               "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }})
    };
    // Questions a worker put to the human hold that unit (or checkpoint) only; the others go on.
    let open_unit_questions: Vec<Value> = p
        .list_records(schema::kind_by_name("question"))?
        .into_iter()
        .filter(|q| !s(q, "unit").is_empty() && q.get("answer").is_none())
        .collect();
    let held = |id: &str| open_unit_questions.iter().any(|q| s(q, "unit") == id);
    for q in &open_unit_questions {
        directives.push(waits::directive(
            Kind::WorkerQuestion,
            "",
            s(q, "id"),
            &format!("bf answer {} --file <answer>", s(q, "id")),
            json!({"action": "answer-question", "question": s(q, "id"), "unit": s(q, "unit"),
            "title": s(q, "title"),
            "note": crate::strings::t("cli.waits.note.worker_question", &[("unit", s(q, "unit")), ("title", s(q, "title")), ("id", s(q, "id"))])}),
        ));
    }
    judge_flow(p, &st, &mut directives, &mut waiting);
    // Each `land` offered below: its checkpoint, its unit and where its directive sits. Afterwards the
    // units of one checkpoint that are ready together become one directive with one command.
    let mut lands: Vec<(String, String, usize)> = Vec::new();
    for (id, state, why) in unit_states(p, &pl, &st, &receipts) {
        let u = pl.unit(&id).unwrap();
        if held(&id) && matches!(state.as_str(), "ready" | "running" | "fixing" | "review") {
            waiting.push(strings::t(
                "sweep_core.run_next.next_body.4",
                &[("id", &id.to_string())],
            ));
            continue;
        }
        if let Some(line) = super::pause::waiting_line(&st, &id) {
            waiting.push(line);
            continue;
        }
        let wc = p.copy_dir(&id).to_string_lossy().to_string();
        let rounds = st.units.get(&id).map(|x| x.rounds).unwrap_or(0);
        let brief = |role: &str| {
            p.briefs_dir()
                .join(format!("{id}-{role}.md"))
                .to_string_lossy()
                .to_string()
        };
        match state.as_str() {
            "ready" if amend_hold(&st, &id).is_some() => {
                waiting.push(crate::strings::t(
                    "next.unit_held.line",
                    &[("unit", &id), ("amend", &amend_hold(&st, &id).unwrap_or_default())],
                ));
            }
            "ready" if !unanswered_questions(&st).is_empty() => {
                waiting.push(strings::t("sweep_core.run_next.next_body.5", &[("id", &id.to_string())]))
            }
            "ready" => directives.push(json!({"role": "builder", "action": "start-unit", "unit": id, "tier": tier_for(p, u, "builder"),
                "working_copy": wc, "brief": brief("builder"), "limits": limits(rounds),
                "commands": [format!("bf unit start {id}"), format!("bf brief {id} --role builder")]})),
            "running" | "fixing" => {
                let mut d = json!({"role": "builder", "action": if state == "fixing" { "fix" } else { "build" }, "unit": id,
                    "tier": tier_for(p, u, "builder"), "working_copy": wc, "brief": brief("builder"), "limits": limits(rounds),
                    "commands": [format!("bf brief {id} --role builder")]});
                if let Some(a) = st.units.get(&id).map(|x| x.reopened_by.clone()).filter(|a| !a.is_empty()) {
                    d["amendment"] = json!(a);
                }
                super::unblock::decorate(p, &st, &id, &mut d);
                super::unit_sync::decorate(p, &id, &mut d);
                directives.push(d);
            }
            "review" if super::expert::asked(p, &st, &id)?.is_some() => {
                let ask = super::expert::asked(p, &st, &id)?.unwrap_or_default();
                directives.push(super::expert::directive(&id, &ask, &wc, &brief(super::expert::ROLE),
                    limits(rounds), &p.policy.tiers.reviewer));
            }
            "review" => directives.push(json!({"role": "reviewer", "action": "review", "unit": id, "tier": tier_for(p, u, "reviewer"),
                "working_copy": wc, "brief": brief("reviewer"), "limits": limits(rounds),
                "commands": [format!("bf brief {id} --role reviewer")]})),
            "reviewed" => {
                // No land is offered while no turn of its checkpoint can open: a sync, a fix or a review
                // round of the checkpoint is open, or another process holds the turn.
                let k = s(u, "checkpoint");
                if let Some(why) = super::land::open_reason(p, &st, k) {
                    waiting.push(format!(
                        "{id}: {}",
                        super::land::wait_line(p, &st, &pl, &id, k, why)
                    ));
                } else if crate::lock::turn_open(p, k) {
                    waiting.push(format!(
                        "{id}: {}",
                        crate::strings::t("land_merge.waits.turn", &[("unit", &id), ("checkpoint", k)])
                    ));
                } else {
                    lands.push((k.to_string(), id.to_string(), directives.len()));
                    directives.push(json!({"role": "engine", "action": "land", "unit": id, "units": [id], "command": format!("bf unit land {id}")}))
                }
            }
            "blocked" | "parked" => {
                use crate::scope::NextEntry;
                let entry = if state == "blocked" {
                    super::unblock::next_entry(p, &pl, &st, &id)
                } else {
                    None
                };
                match entry {
                    Some(NextEntry::Waiting(line)) => {
                        waiting.push(line);
                        continue;
                    }
                    Some(NextEntry::Directive(d)) => {
                        directives.push(d);
                        continue;
                    }
                    None => {}
                }
                let mut note = crate::strings::t("next.unit_parked.note", &[("id", &id), ("state", &state)]);
                if let Some(r) = st.scope.get(&id).and_then(|sc| sc.refused.last()).filter(|_| state == "blocked") {
                    let files: Vec<String> = r["files"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| {
                            format!(
                                "{}: {}",
                                s(f, "path"),
                                if s(f, "rule").is_empty() { s(f, "why") } else { s(f, "rule") }
                            )
                        })
                        .collect();
                    // The reason of the refusal comes from a key of its own, never the raw word (FU-36).
                    let word = s(r, "refusal");
                    let key = format!("check_accept.refusal.{word}");
                    let reason = match crate::strings::raw(&key) {
                        Some(_) => crate::strings::t(&key, &[]),
                        None => crate::strings::t("check_accept.refusal.other", &[]),
                    };
                    note.push_str(&crate::strings::t(
                        "next.unit_parked.refused",
                        &[("refusal", &reason), ("files", &files.join("; "))],
                    ));
                }
                note.push_str(&super::unblock::human_note(p, &pl, &st, &id));
                directives.push(waits::directive(
                    Kind::Unit,
                    &state,
                    &id,
                    "",
                    json!({"action": "decide-unit", "unit": id, "state": state, "note": note}),
                ))
            }
            "planned" => waiting.push(format!("{id}: {}", why.unwrap_or_default())),
            _ => {}
        }
    }
    group_lands(p, &st, &pl, &receipts, &lands, &mut directives);
    // The step after a wave has landed: each wave check runs on a copy of the content, beside the units of
    // the next wave. The engine runs it; it needs no worker's token.
    for (k, w) in crate::wavecheck::due(p, &pl, &st) {
        directives.push(crate::wavecheck::directive(&k, w, &pl));
    }
    for (k, w) in crate::wavecheck::running(p, &pl, &st) {
        waiting.push(strings::t(
            "sweep_core.run_next.next_body.6",
            &[("k", &k.to_string()), ("w", &w.to_string())],
        ));
    }
    // Checkpoints whose units have all landed.
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let after = str_list(k, "after");
        if st.closed.contains_key(kid) {
            continue;
        }
        // The last wave's check counts for the checkpoint's own checks when it ran on the content the
        // checkpoint closes on, so the checkpoint waits for it.
        let landed = !after.is_empty() && after.iter().all(|u| st.unit_state(u) == "landed");
        // Every withholding of the checkpoint's findings is a case of the one predicate.
        let hold = if landed {
            events::hold(&st, kid, u64::MAX)
        } else {
            None
        };
        match hold {
            Some(Hold::Wave { reason, .. }) => {
                waiting.push(format!("{kid}: {reason}"));
                if st.ck_fix.is_none()
                    && st
                        .wave_runs
                        .iter()
                        .any(|((c, _), r)| c == kid && r.state == "failed")
                {
                    directives.push(waits::directive(
                        Kind::Check,
                        "failed",
                        kid,
                        "",
                        json!({"action": "decide-wave-check", "checkpoint": kid, "wave_check": true,
                        "note": crate::strings::t("cli.waits.note.wave_check", &[("checkpoint", kid)])}),
                    ));
                }
                continue;
            }
            Some(Hold::Question { .. }) => {
                waiting.push(strings::t(
                    "sweep_core.run_next.next_body.7",
                    &[("kid", kid)],
                ));
                continue;
            }
            Some(Hold::Marked { checks, .. }) => {
                let content = p.content_hash(&p.copy_dir(kid)).unwrap_or_default();
                let marked: Vec<Value> = checks
                    .iter()
                    .map(|c| match evidence::standing_outcome(&receipts, c, &content) {
                        Some(r) => json!({"check": c, "outcome": r.outcome().unwrap_or(""), "reason": s(&r.v, "reason")}),
                        None => json!({"check": c, "outcome": "", "reason": ""}),
                    })
                    .collect();
                let all_unreachable = marked.iter().all(|m| m["outcome"] == "unreachable");
                directives.push(waits::directive(
                    Kind::Check,
                    if all_unreachable { "unreachable" } else { "failed" },
                    kid,
                    &format!("bf checkpoint check {kid} --accept <X-ids> --quote \"<the human's words>\""),
                    json!({"action": "decide-check", "checkpoint": kid, "checks": marked,
                    "accept_command": format!("bf checkpoint check {kid} --accept <X-ids> --quote \"<the human's words>\""),
                    "note": crate::strings::t("check_accept.decide.note", &[("k", kid)])}),
                ));
                // D-110: a hold made only by `unreachable` marks is offered to the verifier again as an
                // ordinary step; no agent judges the load.
                if marked.iter().all(|m| m["outcome"] == "unreachable") {
                    let (load, cores) = evidence::machine_load();
                    let audits = crate::ckaudit::due(p, &st, &pl, kid, &content, &receipts)?;
                    for c in &audits {
                        directives.push(crate::ckaudit::directive(p, &st, &pl, kid, c));
                    }
                    let checks: Vec<String> = checks
                        .into_iter()
                        .filter(|c| crate::rerun::verifier_settles(&pl, kid, c))
                        .collect();
                    if !checks.is_empty() {
                        directives.push(json!({"role": "verifier", "action": "run-checkpoint-checks", "checkpoint": kid, "checks": checks,
                        "tier": p.policy.tiers.verifier, "working_copy": p.copy_dir(kid).to_string_lossy(),
                        "brief": p.briefs_dir().join(format!("{kid}-verifier.md")).to_string_lossy(),
                        "load": load, "cores": cores,
                        "limits": {"max_rounds": p.policy.limits.max_rounds, "idle_minutes": p.policy.limits.idle_minutes,
                                   "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }},
                        "commands": [format!("bf brief {kid} --role verifier")],
                        "note": crate::strings::t("check_accept.run_again.note", &[("k", kid)])}));
                    }
                }
                continue;
            }
            // A sync or a fix is at work: their early returns above end the directives, except for the
            // fix of a wave check, which lets the next wave's units go on and holds the checkpoint here.
            Some(h @ (Hold::Sync { .. } | Hold::Fix { .. })) => {
                let wave_held = crate::wavecheck::close_blockers(&pl, &st, kid);
                if wave_held.is_empty() {
                    waiting.push(format!("{kid}: {}", h.because()));
                } else {
                    waiting.push(format!("{kid}: {}", wave_held.join("; ")));
                }
                continue;
            }
            Some(Hold::Run { .. } | Hold::Budget { .. }) => {
                // Both end `bf next` before this loop; a logged hold is shown for what it is.
                if let Some(h) = hold {
                    waiting.push(format!("{kid}: {}", h.because()));
                }
                continue;
            }
            None => {}
        }
        if landed {
            let wc = p.copy_dir(kid).to_string_lossy().to_string();
            let content = p.content_hash(&p.copy_dir(kid)).unwrap_or_default();
            let needed = crate::enforce::close_needed_checks(p, &pl, &st, &receipts, k, &content)?;
            // A check the human switched off is not asked for.
            let missing: Vec<String> = str_list(k, "checks")
                .into_iter()
                .filter(|c| {
                    !pl.checks
                        .iter()
                        .any(|r| s(r, "id") == c && crate::enforce::is_off(&st, r))
                })
                .filter(|c| evidence::satisfied_at(&receipts, c, &content).is_none())
                .filter(|c| evidence::accepted_at(&st, kid, c, &content).is_none())
                // Only a check the verifier settles is offered to it: the review goes to its reviewer, an
                // audit to its auditor (R-77), a human check to the human's gate.
                .filter(|c| crate::rerun::verifier_settles(&pl, kid, c))
                // A command check runs at every checkpoint content, as it always did. An agent check is offered
                // only when the close would name it as a gap at this content (the close's own rule): the
                // verifier never judges a design-stage review the close does not need, so it would stay forever.
                .filter(|c| {
                    needed.iter().any(|x| x == c)
                        || pl
                            .checks
                            .iter()
                            .any(|r| s(r, "id") == c && s(r, "how") == "command")
                })
                .collect();
            // A review held only by its open ask is not run again: the audit of the ask comes first (D-117).
            let review_needed = crate::ckreview::needed(p, &st, kid, &content)?
                && !crate::ckreview::held_only_by_ask(p, &st, kid, &content)?;
            let audits = crate::ckaudit::due(p, &st, &pl, kid, &content, &receipts)?;
            let human_needed =
                crate::enforce::stops(k) && !st.gate_passed("checkpoint-step", Some(kid));
            // The review reports before the verifier starts (R-36).
            let awaits = crate::ckreview::awaits_report(p, &st, kid, &content)?;
            // The required checks no directive covers now: no receipt, no accept, not offered to the verifier
            // or an auditor, and not one the checkpoint-step gate proves. Looked at once the review has passed.
            let stuck = if !review_needed && !awaits {
                let covered: Vec<String> = missing.iter().chain(audits.iter()).cloned().collect();
                crate::rerun::stuck(p, &pl, &st, &receipts, k, &content, &covered)?
            } else {
                vec![]
            };
            if !missing.is_empty() && !awaits {
                let mut d = json!({"role": "verifier", "action": "run-checkpoint-checks", "checkpoint": kid, "checks": missing,
                    "tier": p.policy.tiers.verifier, "working_copy": wc,
                    "brief": p.briefs_dir().join(format!("{kid}-verifier.md")).to_string_lossy(),
                    "limits": {"max_rounds": p.policy.limits.max_rounds, "idle_minutes": p.policy.limits.idle_minutes,
                               "budget_left": if p.policy.budget.cap > 0.0 { json!(p.policy.budget.cap - st.cost) } else { Value::Null }},
                    "commands": [format!("bf brief {kid} --role verifier")]});
                let asked: Vec<Value> = missing
                    .iter()
                    .filter_map(|c| {
                        events::rerun_of(&st, kid, c, &content).map(
                            |q| json!({"check": c, "quote": q.quote, "turn": q.turn, "seq": q.seq}),
                        )
                    })
                    .collect();
                if !asked.is_empty() {
                    let names: Vec<&str> =
                        asked.iter().filter_map(|a| a["check"].as_str()).collect();
                    d["note"] = json!(crate::strings::t(
                        "rerun.checks.note",
                        &[("k", kid), ("checks", &names.join(", "))]
                    ));
                    d["person_asked"] = json!(asked);
                }
                directives.push(d);
                if review_needed {
                    directives.push(crate::ckreview::directive(p, &st, kid)?);
                }
            } else if review_needed {
                directives.push(crate::ckreview::directive(p, &st, kid)?);
            } else if !audits.is_empty() {
                // The close waits for every audit (R-77).
            } else if human_needed {
                let open = st
                    .latest_gate("checkpoint-step", Some(kid))
                    .map(|g| g.status == "open")
                    .unwrap_or(false);
                let step_gate = st
                    .latest_gate("checkpoint-step", Some(kid))
                    .filter(|g| g.status == "open")
                    .map(|g| g.id.clone());
                directives.push(waits::directive(
                    Kind::Gate,
                    if open { "" } else { "open" },
                    step_gate.as_deref().unwrap_or(kid),
                    "",
                    json!({"action": if open { "decide-gate" } else { "open-gate" }, "gate_kind": "checkpoint-step", "checkpoint": kid, "gate": step_gate,
                    "decides_merge": true,
                    "on_human_step": "stop",
                    "stop_why": s(k, "stop_why"),
                    "note": s(k, "human_step")}),
                ));
            } else if stuck.is_empty() {
                // Offer the close only when the engine would accept it.
                let waived = gates::waived_ids(&st);
                let lacking: Vec<String> = str_list(k, "proves")
                    .into_iter()
                    .filter(|id| !waived.contains_key(id))
                    .filter(|id| {
                        let cs: Vec<&Value> = pl
                            .checks
                            .iter()
                            .filter(|c| {
                                str_list(k, "checks").iter().any(|x| x == s(c, "id"))
                                    && str_list(c, "proves").contains(id)
                            })
                            .collect();
                        !crate::enforce::id_proven(&st, &receipts, &cs, kid, &content)
                    })
                    .collect();
                // An ID only a design review proves gets no receipt at this content: the gap names the
                // repair instead of a run (FU-141).
                let mut review_only: Vec<String> = Vec::new();
                let mut gaps: Vec<String> = lacking
                    .iter()
                    .map(|id| {
                        let only = crate::reviewonly::only_proof(&pl, Some(&st), k, id);
                        if only.is_empty() {
                            return strings::t(
                                "sweep_core.run_next.next_body.8",
                                &[("id", &id.to_string())],
                            );
                        }
                        review_only.push(id.clone());
                        crate::reviewonly::gap(&pl, id, &only)
                    })
                    .collect();
                let (check_gaps, unproven) =
                    crate::enforce::checkpoint_gaps(p, &pl, &st, &receipts, k, &content)?;
                gaps.extend(check_gaps);
                // The checks the human asked to run again hold the close the same way here.
                gaps.extend(crate::rerun::close_gaps(
                    p, &st, &pl, &receipts, kid, &content,
                )?);
                let held = if gaps.is_empty() {
                    crate::ckreview::close_held_by(p, &st, kid)?
                } else {
                    vec![]
                };
                if let Some((fid, sev, title, source)) = held.first() {
                    // The close would refuse on this open finding: offer the way on for it, not the close.
                    let note = if crate::ckreview::is_human(source) {
                        crate::strings::t(
                            "ck_human.close.open",
                            &[("id", fid), ("sev", sev), ("title", title)],
                        )
                    } else if source.is_empty() {
                        strings::t(
                            "sweep_core.run_next.next_body.9",
                            &[
                                ("fid", &fid.to_string()),
                                ("sev", &sev.to_string()),
                                ("title", &title.to_string()),
                                ("kid", kid),
                            ],
                        )
                    } else {
                        crate::strings::t(
                            "ck_audit.close.open",
                            &[
                                ("id", fid),
                                ("sev", sev),
                                ("title", title),
                                ("source", source),
                            ],
                        )
                    };
                    // The way on, as commands: the human settles the finding or asks for its fix.
                    let accept = format!("bf checkpoint finding {kid} --accept {fid} --reason \"<why>\" --quote \"<the human's words>\"");
                    let decline = format!("bf checkpoint finding {kid} --decline {fid} --reason \"<why>\" --quote \"<the human's words>\"");
                    let fix = format!("bf checkpoint finding {kid} --fix-findings {fid} --quote \"<the human's words>\"");
                    directives.push(json!({"role": "conductor", "action": "fix-checkpoint-gaps", "checkpoint": kid, "finding": fid, "gaps": [note.clone()],
                        "steps": [
                            strings::t("sweep_core.run_next.next_body.10", &[("fid", &fid.to_string())]),
                            strings::t("sweep_core.run_next.next_body.11", &[("fix", &fix.to_string())]),
                            strings::t("sweep_core.run_next.next_body.12", &[("accept", &accept.to_string()), ("decline", &decline.to_string())]),
                            strings::t("sweep_core.run_next.next_body.13", &[("kid", kid)]),
                        ],
                        "commands": [fix, accept, decline],
                        "note": strings::t("sweep_core.run_next.next_body.14", &[("kid", kid), ("note", &note.to_string())])}));
                } else if gaps.is_empty() {
                    directives.push(json!({"role": "engine", "action": "close-checkpoint", "checkpoint": kid, "command": format!("bf checkpoint close {kid}")}));
                } else {
                    let mut steps =
                        crate::rerun::way_out(&st, &pl, &receipts, kid, &content, &unproven);
                    if !review_only.is_empty() {
                        steps.insert(0, crate::reviewonly::step(kid, &review_only));
                    }
                    directives.push(json!({"role": "conductor", "action": "fix-checkpoint-gaps", "checkpoint": kid, "gaps": gaps,
                        "steps": steps,
                        "note": strings::t("sweep_core.run_next.next_body.15", &[("kid", kid), ("v2", &gaps.join("; ").to_string())])}));
                }
            }
            // A required check no directive covers is never dropped: the human decides, beside what runs.
            if !stuck.is_empty() {
                directives.push(crate::rerun::stuck_directive(
                    p, &pl, &st, &receipts, k, &content, &stuck,
                )?);
            }
            for c in &audits {
                directives.push(crate::ckaudit::directive(p, &st, &pl, kid, c));
            }
            // Offered whenever a low finding is open and nothing holds.
            if let Some(d) = crate::ckreview::low_directive(p, &st, kid)? {
                directives.push(d);
            }
        } else {
            waiting.push(strings::t(
                "sweep_core.run_next.next_body.16",
                &[("kid", kid)],
            ));
        }
    }
    Ok(json!({"run": run, "directives": directives, "waiting": waiting}))
}

/// `next` as the command gives it: first the processes this session left behind are ended (the
/// hooks call `next` alone).
pub fn next_ending_leftovers(p: &Project) -> R<Value> {
    // An agent that finished may have left a process behind; the conductor reads `bf next` after
    // every agent, so the leftovers of this session are ended here, before any new work is handed out.
    let leftovers = super::leftovers::sweep(p);
    for l in &leftovers {
        let key = if l.ended {
            "leftovers.note.ended"
        } else {
            "leftovers.note.kept"
        };
        let pids = l
            .pids
            .iter()
            .map(|x| x.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        eprintln!(
            "{}",
            crate::strings::info(&crate::strings::t(
                key,
                &[
                    ("pid", &l.pid.to_string()),
                    ("age", &l.age.to_string()),
                    ("command", &l.command),
                    ("why", &l.why),
                    ("pids", &pids),
                ],
            ))
        );
    }
    let v = next(p)?;
    Ok(with_leftovers(v, &leftovers))
}

/// The answer of `bf next` with the leftover processes it ended, when there were any.
fn with_leftovers(mut v: Value, leftovers: &[super::leftovers::Leftover]) -> Value {
    if !leftovers.is_empty() {
        v["leftovers"] = json!(leftovers.iter().map(|l| l.to_json()).collect::<Vec<_>>());
    }
    v
}

/// The receipts the human's decisions on findings owe (an older engine did not write the review's): written
/// for each open checkpoint whose units have landed, with no fix and no sync open, under the engine's lock.
fn heal_decision_receipts(p: &Project) -> R<()> {
    let st = events::require_chain(p)?;
    if st.ck_fix.is_some() || st.sync_open.is_some() {
        return Ok(());
    }
    let pl = crate::plan::load(p)?;
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let after = str_list(k, "after");
        if st.closed.contains_key(kid)
            || after.is_empty()
            || !after.iter().all(|u| st.unit_state(u) == "landed")
        {
            continue;
        }
        if crate::ckaudit::receipts_due_on_decisions(p, kid)? {
            let _lock =
                crate::lock::engine(p, &crate::strings::t("rerun.heal.lock", &[("k", kid)]))?;
            crate::ckaudit::receipt_on_decisions(p, kid)?;
        }
    }
    Ok(())
}

/// Ends the review round of a checkpoint that is stale (its content changed, or a unit is no longer
/// landed), under the engine's lock. Only a checkpoint with a unit that waits to land is looked at: that is
/// the one a stale round holds back.
fn heal_stale_rounds(p: &Project) -> R<()> {
    let st = events::require_chain(p)?;
    let pl = crate::plan::load(p)?;
    for k in &pl.checkpoints {
        let kid = s(k, "id");
        let waits = pl
            .units
            .iter()
            .any(|u| s(u, "checkpoint") == kid && st.unit_state(s(u, "id")) == "reviewed");
        if !waits || st.closed.contains_key(kid) {
            continue;
        }
        if crate::ckreview::stale_reason(p, &st, &pl, kid)?.is_some() {
            // Edits nobody committed are put right with `bf repair copy`, which `bf next` names; the
            // round stays open, so it judges the committed content once they are gone.
            if !crate::repaircopy::busy(p, &st, kid)
                && !crate::repaircopy::stray_or_none(&p.copy_dir(kid)).is_empty()
            {
                continue;
            }
            let _lock =
                crate::lock::engine(p, &crate::strings::t("ckreview.stale.lock", &[("k", kid)]))?;
            let st = events::require_chain(p)?;
            crate::ckreview::void_stale(p, &st, &pl, kid)?;
        }
    }
    Ok(())
}

/// The next directives, plus a plain statement of whether anything can start and, if not, why.
pub fn next(p: &Project) -> R<Value> {
    // The cost of the work reported so far, and of every session, is read first (C-9, D-58).
    crate::cost::take(p);
    // A checkpoint whose check failed gets a fix for a builder, not a question to the human.
    if events::replay(p)?.active_run().is_some() {
        crate::ckfix::maybe_open(p)?;
        // A wave check that failed gets a fix too, held to the units that landed since the last pass.
        crate::wavecheck::maybe_open(p)?;
        // The guard's file set of an open checkpoint fix follows the log, so an overlay that a command
        // left out of date (or removed) is put right before a builder is sent to the fix.
        crate::ckfix::write_overlay(p)?;
        // A checkpoint whose findings the human ended under an older engine gets the receipt it is owed.
        heal_decision_receipts(p)?;
        // A review round left open on content that changed ends here, so no landing waits for it (FU-56).
        heal_stale_rounds(p)?;
    }
    let st0 = events::require_chain(p)?;
    let design_only = st0.active_run().is_none() && !st0.gate_passed("plan", None);
    let mut v = if design_only {
        // A space at its cap stops an intent in design as well: the list of what waits says so (R-17).
        budget_check(p, &st0)?;
        design_raw(p, &st0)
    } else {
        next_raw(p)?
    };
    if !design_only && v["directives"].is_array() && st0.active_run().is_some() {
        // While the human is away the judge may accept low and medium findings of a review that waits (R-75).
        let pl0 = plan::load(p)?;
        let mut ds = Vec::new();
        let mut ws = Vec::new();
        crate::judge::findings::directives(p, &st0, &pl0, &mut ds, &mut ws)?;
        // And release what waits for the human's release (R-75, D-22).
        crate::judge::release::directives(p, &st0, &pl0, &mut ds, &mut ws)?;
        if let Some(a) = v["directives"].as_array_mut() {
            a.extend(ds);
        }
        if let Some(a) = v["waiting"].as_array_mut() {
            a.extend(ws.into_iter().map(Value::from));
        }
        // A checkpoint's working copy with edits nobody committed voids its review round: the command
        // that discards them stands first.
        let repairs = crate::repaircopy::directives(p, &st0)?;
        if let Some(a) = v["directives"].as_array_mut() {
            a.splice(0..0, repairs);
        }
        // A copy that is lost, or that lies in the main checkout while this session runs in a worktree,
        // is made again where this session writes before anyone builds there.
        let moves = crate::copyplace::directives(p, &st0);
        if let Some(a) = v["directives"].as_array_mut() {
            a.splice(0..0, moves);
        }
    }
    // A code repository's main branch is brought in from its remote before a stage that needs the newer
    // commit: the design start with its code knowledge note, and the merge of a checkpoint (`bf repo sync`).
    let sync_held =
        crate::reposync::before_stage(p, st0.active_run().is_some(), design_only, &mut v)?;
    // The directives of code knowledge and of rule proposals; each is empty until its unit lands (H-12, H-26).
    if let Some(a) = v["directives"].as_array_mut().filter(|_| !sync_held) {
        // The writer's directive stands first, before the designer of the idea stage (R-24).
        let writer = crate::knowledge::next_directive(p);
        a.splice(0..0, writer);
        a.extend(crate::rules::next_directive(p));
    }
    // The proposals that wait are information, never a directive and never an entry of the list of what
    // waits (R-25, D-33).
    if let Some(info) = crate::rules::next_info(p) {
        v["proposals"] = info;
    }
    if p.policy.roles.tokens && !design_only {
        sync_tokens(p, &mut v)?;
    }
    if let Some(ds) = v["directives"].as_array_mut() {
        for d in ds.iter_mut() {
            add_work(p, d);
        }
    }
    // A unit whose report is being taken gets no new directive; the answer says why (R-34).
    let mut taking: Vec<Value> = Vec::new();
    if let Some(ds) = v["directives"].as_array_mut() {
        ds.retain(|d| {
            let id = d["unit"]
                .as_str()
                .or(d["checkpoint"].as_str())
                .unwrap_or("");
            match crate::lock::taking_open(p, id).filter(|_| !id.is_empty()) {
                Some(check) => {
                    taking.push(json!({"id": id, "check": check}));
                    false
                }
                None => true,
            }
        });
    }
    if !taking.is_empty() {
        let lines: Vec<String> = taking
            .iter()
            .map(|x| {
                crate::strings::t(
                    "cli.report.taking.line",
                    &[
                        ("unit", s(x, "id")),
                        ("check", &taking_check_text(s(x, "check"))),
                    ],
                )
            })
            .collect();
        if let Some(w) = v["waiting"].as_array_mut() {
            w.extend(lines.into_iter().map(Value::from));
        }
        v["report_taken"] = json!(taking);
    }
    let st = events::replay(p)?;
    let pl = plan::load(p)?;
    // A gate is put to the human only once the page of its round is published: until a link for
    // `gate-<gate id>` is recorded, the conductor renders and publishes it first.
    if let Some(ds) = v["directives"].as_array_mut() {
        for d in ds.iter_mut() {
            if let Some(page) = publish_gate_page_directive(&st, d) {
                *d = page;
                add_work(p, d);
            }
        }
    }
    // Human findings that wait for a fix are listed as information, each with what it waits for (R-81).
    let waiting_entries = crate::ckhuman::next_entries(p, &st, &pl)?;
    if !waiting_entries.is_empty() {
        if let Some(ds) = v["directives"].as_array_mut() {
            ds.extend(waiting_entries);
        }
    }
    let dirs = v["directives"].as_array().cloned().unwrap_or_default();
    let can_start = dirs.iter().any(|d| d["role"] != "human");
    let human_needed = dirs
        .iter()
        .any(|d| d["role"] == "human" && d["info"] != true);
    let all_landed = !pl.units.is_empty()
        && pl
            .units
            .iter()
            .all(|u| st.unit_state(s(u, "id")) == "landed");
    let all_closed = pl
        .checkpoints
        .iter()
        .all(|k| st.closed.contains_key(s(k, "id")));
    let reason = if can_start {
        Value::Null
    } else if all_landed && all_closed {
        json!(&strings::t("sweep_core.run_next.next.2", &[]))
    } else if human_needed {
        let parked: Vec<String> = st
            .units
            .iter()
            .filter(|(_, u)| matches!(u.state.as_str(), "parked" | "blocked"))
            .map(|(id, u)| format!("{id} ({})", u.state))
            .collect();
        if let Some(d) = dirs.iter().find(|d| d["action"] == "decide-check") {
            json!(strings::t(
                "sweep_core.run_next.next.3",
                &[(
                    "v1",
                    d["checkpoint"]
                        .as_str()
                        .unwrap_or(&strings::t("sweep_core.run_next.next.3_fallback", &[]))
                )]
            ))
        } else if parked.is_empty() {
            json!(&strings::t("sweep_core.run_next.next.4", &[]))
        } else {
            json!(strings::t(
                "sweep_core.run_next.next.5",
                &[("v1", &parked.join(", ").to_string())]
            ))
        }
    } else {
        let w: Vec<String> = v["waiting"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect();
        json!(strings::t(
            "sweep_core.run_next.next.6",
            &[(
                "v1",
                &(if w.is_empty() {
                    strings::t("sweep_core.run_next.next.7", &[])
                } else {
                    w.join("; ")
                })
                .to_string()
            )]
        ))
    };
    // A directive that waits on the human for a gate or for questions carries the page's link when one
    // was recorded.
    if let Some(ds) = v["directives"].as_array_mut() {
        for d in ds.iter_mut() {
            if d["role"] != "human" {
                continue;
            }
            // The names a page may be recorded under, best first. A question of a stage has the page of
            // its stage (or the page of the old name); a worker's question has the page of its unit.
            let names: Vec<String> = match d["action"].as_str().unwrap_or("") {
                "decide-gate" => d["gate"]
                    .as_str()
                    .map(|g| format!("gate-{g}"))
                    .into_iter()
                    .collect(),
                "answer-question" => match (d["stage"].as_str(), d["unit"].as_str()) {
                    (Some(stage), _) => vec![format!("questions-{stage}"), "questions".to_string()],
                    (None, Some(unit)) if !unit.is_empty() => vec![format!("questions-{unit}")],
                    _ => Vec::new(),
                },
                "decide-fix-design" => d["checkpoint"]
                    .as_str()
                    .map(|k| format!("checkpoint-{k}"))
                    .into_iter()
                    .collect(),
                _ => Vec::new(),
            };
            if let Some((url, _)) = names.iter().find_map(|n| st.pages.get(n)) {
                d["page_url"] = json!(url);
            }
        }
    }
    if crate::absent::is_on(&st) {
        for d in v["directives"].as_array_mut().into_iter().flatten() {
            if d["role"] == "human" {
                d["waits"] = json!(true);
            }
        }
        let waits_at = if !can_start {
            v["directives"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|d| d["role"] == "human" && d["info"] != true)
                .map(|d| {
                    let target = [
                        "unit",
                        "checkpoint",
                        "gate",
                        "amendment",
                        "question",
                        "gate_kind",
                    ]
                    .iter()
                    .find_map(|k| d[*k].as_str().filter(|x| !x.is_empty()))
                    .unwrap_or("");
                    format!("{} {}", d["action"].as_str().unwrap_or(""), target)
                        .trim()
                        .to_string()
                })
        } else {
            None
        };
        if let Some(step) = &waits_at {
            v["human_absent_waits_at"] = json!(step);
        }
        let a = &st.absent;
        v["human_absent"] = json!({
            "since": a.since,
            "session": a.session,
            "returning": a.returning.keys().collect::<Vec<_>>(),
            "instruction": crate::absent::instruction(),
            "waits_at": waits_at,
        });
    }
    v["main_ahead"] = json!(main_ahead(p, &st, &pl));
    v["human_turns_note"] = json!(st.human_turns_note().unwrap_or_default());
    if let Some(n) = st.human_turns_note() {
        eprintln!(
            "{}",
            strings::t("sweep_core.run_next.next.1", &[("n", &n.to_string())])
        );
    }
    // The unit map is behind the log: the conductor's first step, so no session puts it off (FU-121). It
    // stays first until the publish is recorded, blocks no other work and leaves `can_start` as it was.
    if let Some(d) = publish_map_directive(p, &st, &pl) {
        if let Some(ds) = v["directives"].as_array_mut() {
            ds.insert(0, d);
        }
    }
    v["can_start"] = json!(can_start);
    v["human_needed"] = json!(human_needed);
    v["idle_reason"] = match v["human_absent_waits_at"].as_str() {
        Some(step) if human_needed && !can_start => json!(crate::strings::t(
            "absent_briefs.next.waits_at",
            &[("step", step)]
        )),
        _ => reason,
    };
    Ok(v)
}

/// The `publish-gate-page` directive that stands in for a `decide-gate` directive while no page is
/// recorded for that round of the gate (`gate-<gate id>`); `None` for any other directive, or when the
/// page of the round is recorded. Every round has a new gate ID, so a new round needs its own page.
pub(crate) fn publish_gate_page_directive(st: &State, d: &Value) -> Option<Value> {
    if d["role"] != "human" || d["action"] != "decide-gate" {
        return None;
    }
    let gate = d["gate"].as_str().filter(|g| !g.is_empty())?;
    let name = format!("gate-{gate}");
    if st.pages.contains_key(&name) {
        return None;
    }
    let mut out = json!({
        "role": "conductor",
        "action": "publish-gate-page",
        "gate": gate,
        "gate_kind": d["gate_kind"],
        "render_command": crate::strings::t("pages.publish_gate.render", &[("gate", gate)]),
        "record_command": crate::strings::t("pages.publish_gate.record", &[("gate", gate)]),
        "note": crate::strings::t("pages.publish_gate.note", &[("gate", gate)]),
    });
    if !d["checkpoint"].is_null() {
        out["checkpoint"] = d["checkpoint"].clone();
    }
    Some(out)
}

/// The `publish-map` directive: when a map page is recorded and an event that changes the map came
/// after its publish (`since` is the log position it was published at), or when the plan holds units
/// and no map page is recorded yet and the plan gate is open or approved, the first publish (`since` is 0 and `page_url` is empty).
fn publish_map_directive(p: &Project, st: &State, pl: &crate::plan::Plan) -> Option<Value> {
    let plan_gate_open_or_passed = st
        .latest_gate("plan", None)
        .is_some_and(|g| g.status == "open" || g.status == "approved");
    let first = !st.pages.contains_key("map") && plan_gate_open_or_passed && !pl.units.is_empty();
    let since = match st.map_behind() {
        Some(s) => s,
        None if first => 0,
        None => return None,
    };
    let url = st.pages.get("map").map(|(u, _)| u.as_str()).unwrap_or("");
    let mut d = json!({
        "role": "conductor",
        "action": "publish-map",
        "since": since,
        "render_command": crate::strings::t("pages.publish_map.render", &[]),
        "page_url": url,
        "record_command": crate::strings::t(
            "pages.publish_map.record",
            &[("url", if first { "<url>" } else { url })]
        ),
        "note": crate::strings::t(if first { "pages.publish_map.first_note" } else { "pages.publish_map.note" }, &[]),
    });
    add_work(p, &mut d);
    Some(d)
}

/// The open amendment, neither approved nor withdrawn, that holds a unit not yet started: it adds the
/// unit as a draft, or the unit is in its set or its kept impact (R-69 acceptance 7, F-197, F-211).
pub(crate) fn amend_hold(st: &State, unit: &str) -> Option<String> {
    if !st.unit_state(unit).is_empty() {
        return None;
    }
    st.amends
        .iter()
        .find(|a| {
            matches!(a.status.as_str(), "open" | "narrowed")
                && (a.ids.iter().any(|i| i == unit)
                    || a.keep.iter().any(|i| i == unit)
                    || a.touched.iter().any(|i| i == unit)
                    || a.changes
                        .iter()
                        .any(|c| c["id"] == unit && c["how"] == "new"))
        })
        .map(|a| a.id.clone())
}

fn reasons_text(v: &Value) -> String {
    match v {
        Value::String(x) => x.clone(),
        Value::Array(x) => x
            .iter()
            .filter_map(|y| y.as_str())
            .collect::<Vec<_>>()
            .join("; "),
        _ => String::new(),
    }
}

/// Whether the judge is due for a narrowed plan repair: the same conditions as the judge's token, so the
/// conductor is never sent for a token the engine refuses.
fn judge_due(p: &Project, st: &State, a: &events::Amend) -> bool {
    let own = |v: &Option<Value>| {
        v.as_ref()
            .is_some_and(|v| v["fingerprint"].as_str() == Some(a.fingerprint.as_str()))
    };
    let mode = crate::judge::Mode::now(st);
    p.policy.review.repair_judge
        && a.status == "narrowed"
        && crate::amend::is_repair(a)
        && crate::amend::designed_in(&a.ids).is_empty()
        && !a.human_only
        && !a.from_design
        && !own(&a.verdict)
        && (mode == crate::judge::Mode::Absent || a.failed.is_none())
        && crate::judge::turn_room(p, st, a, mode)
        && !a
            .changes
            .iter()
            .filter_map(|c| c["id"].as_str())
            .any(|id| st.asked.contains_key(id))
        && crate::judge::refused_records(st, a).is_empty()
}

/// Whether a verdict or a failure of the judge ended the turn `t`.
fn turn_ended(a: &events::Amend, t: &Value) -> bool {
    let fp = t["fingerprint"].as_str();
    let own = |v: &Option<Value>| v.as_ref().is_some_and(|v| v["fingerprint"].as_str() == fp);
    own(&a.verdict) || own(&a.failed)
}

/// The minutes since the judge's token of the latest narrowing was issued, when it was issued more than
/// the policy's idle limit ago and no verdict or failure ended its turn.
fn judge_idle(idle_minutes: u64, a: &events::Amend) -> Option<u64> {
    if a.status != "narrowed" {
        return None;
    }
    let t = a
        .judge_turns
        .last()
        .filter(|t| t["fingerprint"].as_str() == Some(a.fingerprint.as_str()))?;
    if turn_ended(a, t) {
        return None;
    }
    let at = crate::util::parse_rfc3339(t["at"].as_str().unwrap_or(""));
    let age = crate::util::now_secs().saturating_sub(at) / 60;
    (at > 0 && age > idle_minutes).then_some(age)
}

/// The judge's part of `bf next`: the directive for the conductor, the human's step for an `ask`, a
/// failed judge or a judge that cannot report, and the repairs the human has not yet seen (F-212, F-213).
fn judge_flow(p: &Project, st: &State, directives: &mut Vec<Value>, waiting: &mut Vec<String>) {
    use crate::strings::t;
    for a in &st.amends {
        let open = matches!(a.status.as_str(), "open" | "narrowed");
        let verdict = a.verdict.as_ref();
        let asked = verdict.is_some_and(|v| v["verdict"] == "ask");
        let reasons = verdict
            .map(|v| reasons_text(&v["reasons"]))
            .unwrap_or_default();
        let failed = a.failed.as_ref().map(|f| s(f, "reason").to_string());
        let absent = crate::absent::is_on(st);
        // A plan repair that cannot go on without the human while the run's flag is on is withdrawn by
        // the conductor, so that the one place for an open amendment is free; the human's step stays.
        // It cannot go on when it is the human's, when no token can be issued for it, or when its
        // judge never reported.
        let plan_repair =
            crate::amend::is_repair(a) && crate::amend::designed_in(&a.ids).is_empty();
        let judge_idle_now = a
            .judge_turns
            .last()
            .is_some_and(|t| !t["void"].as_bool().unwrap_or(false) && !turn_ended(a, t))
            && judge_idle(p.policy.limits.idle_minutes, a).is_some();
        let withdraw_why = if !(absent && open && plan_repair) {
            None
        } else if a.human_only {
            Some(if let Some(f) = &failed {
                t("absent_judge.next.withdraw.failed", &[("reason", f)])
            } else if asked {
                t("absent_judge.next.withdraw.ask", &[("reasons", &reasons)])
            } else {
                t("absent_judge.next.withdraw.human", &[])
            })
        } else if let Some(why) = crate::judge::token_blocked(p, st, a) {
            Some(t("absent_judge.next.withdraw.blocked", &[("why", &why)]))
        } else if judge_idle_now {
            Some(t("absent_judge.next.withdraw.idle", &[]))
        } else {
            None
        };
        if let Some(why) = withdraw_why {
            directives.push(
                json!({"role": "conductor", "action": "withdraw-repair", "amendment": a.id,
                "reason": why,
                "commands": [format!("bf amend withdraw {} --reason \"{}\"", a.id,
                    t("absent_judge.next.withdraw.reason", &[]))],
                "note": t("absent_judge.next.withdraw.note", &[("amend", &a.id), ("reason", &why)])}),
            );
        }
        if a.status == "narrowed" && crate::amend::is_repair(a) && judge_due(p, st, a) {
            let agent = crate::judge::agent_type(p);
            directives.push(
                json!({"role": "conductor", "action": "judge-repair", "work": "amender",
                "amendment": a.id, "agent": agent, "commands": [format!("bf roles token {} judge", a.id)],
                "mode": if absent { "absent" } else { "present" },
                "note": if absent {
                    t("absent_judge.next.judge_repair.note", &[("amend", &a.id), ("agent", agent)])
                } else {
                    t("next.judge_repair.note", &[("amend", &a.id), ("agent", agent)])
                }}),
            );
            continue;
        }
        if open
            && a.judge_turns
                .last()
                .is_some_and(|t| !t["void"].as_bool().unwrap_or(false) && !turn_ended(a, t))
        {
            let stale = a
                .judge_turns
                .last()
                .is_some_and(|t| t["fingerprint"].as_str() != Some(a.fingerprint.as_str()));
            let idle = judge_idle(p.policy.limits.idle_minutes, a);
            if stale || idle.is_some() {
                let why = if stale {
                    t("next.judge_stale.reason", &[])
                } else {
                    t(
                        "next.judge_idle.reason",
                        &[("minutes", &idle.unwrap_or(0).to_string())],
                    )
                };
                directives.push(waits::directive(
                    Kind::Amendment,
                    "repair",
                    &a.id,
                    "",
                    json!({"action": "decide-repair", "amendment": a.id,
                    "judge": "failed", "reason": why,
                    "note": t("next.judge_failed.note", &[("amend", &a.id), ("reason", &why)])}),
                ));
            } else {
                waiting.push(t("next.judge_running.line", &[("amend", &a.id)]));
            }
            continue;
        }
        if a.status == "narrowed" && asked && a.human_only && !a.seen {
            directives.push(waits::directive(
                Kind::Amendment,
                "repair",
                &a.id,
                "",
                json!({"action": "decide-repair", "amendment": a.id,
                "judge": "ask", "reasons": reasons,
                "note": t("next.judge_ask.note", &[("amend", &a.id), ("reasons", &reasons)])}),
            ));
            continue;
        }
        if a.status == "narrowed" && failed.is_some() && a.human_only && !a.seen {
            let why = failed.clone().unwrap_or_default();
            directives.push(waits::directive(
                Kind::Amendment,
                "repair",
                &a.id,
                "",
                json!({"action": "decide-repair", "amendment": a.id,
                "judge": "failed", "reason": why,
                "note": t("next.judge_failed.note", &[("amend", &a.id), ("reason", &why)])}),
            ));
            continue;
        }
        // The information the human keeps seeing until they say they saw it.
        if a.seen {
            continue;
        }
        let state = if a.status == "withdrawn" {
            t("next.judged_seen.state_withdrawn", &[])
        } else {
            a.status.clone()
        };
        let note = if a.judged && st.judged_unseen.contains(&a.id) {
            let key = if st.judged_absent.contains(&a.id) {
                "absent_judge.next.judged_seen.approved"
            } else {
                "next.judged_seen.approved"
            };
            Some(t(key, &[("amend", &a.id), ("reasons", &reasons)]))
        } else if let Some(why) = failed.as_ref().filter(|_| a.human_only) {
            Some(t(
                "next.judged_seen.failed",
                &[("amend", &a.id), ("state", &state), ("reason", why)],
            ))
        } else if asked && a.human_only {
            Some(t(
                "next.judged_seen.ask",
                &[("amend", &a.id), ("state", &state), ("reasons", &reasons)],
            ))
        } else {
            None
        };
        if let Some(note) = note {
            let kind = if a.judged {
                "approved"
            } else if failed.is_some() {
                "failed"
            } else {
                "ask"
            };
            directives.push(waits::info_directive(
                Kind::Amendment,
                "seen",
                &a.id,
                "",
                json!({"action": "see-judged-repair",
                "amendment": a.id, "judge": kind, "reasons": reasons, "note": note,
                "absent": st.judged_absent.contains(&a.id)}),
            ));
        }
    }
}

/// The check a report runs, or the words that say none runs yet.
pub(crate) fn taking_check_text(check: &str) -> String {
    if check.is_empty() {
        crate::strings::t("cli.report.taking.check_none", &[])
    } else {
        check.to_string()
    }
}

#[cfg(test)]
mod next_checks {
    use super::*;

    fn amend_with_turn(at: &str) -> events::Amend {
        events::Amend {
            status: "narrowed".into(),
            fingerprint: "fp".into(),
            judge_turns: vec![json!({"fingerprint": "fp", "seq": 5, "at": at})],
            ..Default::default()
        }
    }

    #[test]
    fn next_checks_a_judge_token_past_the_idle_limit_with_no_verdict_is_idle() {
        let p = 60u64;
        let old = crate::util::rfc3339(crate::util::now_secs() - 3 * 3600);
        let fresh = crate::util::now();
        assert!(judge_idle(p, &amend_with_turn(&old)).is_some());
        assert!(judge_idle(p, &amend_with_turn(&fresh)).is_none());
        let mut a = amend_with_turn(&old);
        a.failed = Some(json!({"fingerprint": "fp", "reason": "x"}));
        assert!(judge_idle(p, &a).is_none());
    }
}
