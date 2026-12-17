//! U-19 (C-10, D-61, R-14, S-15, T-14, TH-16): the wait registry, the list `bf waiting` and the
//! lines of what waits in the other commands.

mod common;
#[path = "support/cpu_time.rs"]
mod cpu_time;
use bf::waits::{self, Kind};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

fn src_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            src_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn outside_waits() -> Vec<(PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    src_files(&root, &mut files);
    files
        .into_iter()
        .filter(|f| f.file_name().is_none_or(|n| n != "waits.rs"))
        .map(|f| {
            let t = fs::read_to_string(&f).unwrap();
            (f, t)
        })
        .collect()
}

fn snake(camel: &str) -> String {
    let mut s = String::new();
    for (i, c) in camel.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            s.push('_');
        }
        s.push(c.to_ascii_lowercase());
    }
    s
}

fn waiting(fx: &Fx) -> Value {
    fx.must(&["waiting", "--json"]).json()
}

const SESSION: &str = "sess-waits";

fn bfs(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

fn say(fx: &Fx, text: &str) {
    let tr = fx.transcript_root().join("transcript.jsonl");
    let payload = json!({
        "session_id": SESSION,
        "transcript_path": tr.to_string_lossy(),
        "cwd": fx.root.to_string_lossy(),
        "permission_mode": "default",
        "hook_event_name": "UserPromptSubmit",
        "prompt": text
    });
    let o = fx.bf_stdin(&fx.root, &["human-turn"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let line = format!(
        "{}\n",
        json!({"type": "user", "message": {"role": "user", "content": text}})
    );
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&tr)
        .unwrap();
    f.write_all(line.as_bytes()).unwrap();
}

fn new_intent(fx: &Fx, name: &str) {
    let words = format!("Start the {name} work.");
    say(fx, &words);
    let o = bfs(fx, &["intent", "new", name, "--quote", &words]);
    assert_eq!(o.code, 0, "{}", o.all());
}

/// A workspace with the given intents of the space `default`, all in design.
fn intents(names: &[&str]) -> Fx {
    let fx = Fx::new();
    for n in names {
        new_intent(&fx, n);
    }
    fx
}

/// A command of one intent, given with the flags of a command run with no session id.
fn of(fx: &Fx, intent: &str, args: &[&str]) -> Out {
    let mut a = vec!["--space", "default", "--intent", intent];
    a.extend_from_slice(args);
    fx.bf(&a)
}

/// The intent has a question of its design stage that waits for the human.
fn ask_stage(fx: &Fx, intent: &str, title: &str) {
    let o = of(fx, intent, &["ask", "--stage", "idea", "--title", title]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn project(fx: &Fx, intent: &str) -> bf::store::Project {
    let mut p = bf::store::Project::discover_in(&fx.root, "default", intent).unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    p
}

/// A report of work that cost `cost` (or none) lands in the intent's log.
fn spend(fx: &Fx, intent: &str, cost: Option<f64>) {
    let p = project(fx, intent);
    let mut ev = json!({"unit": "U-9", "role": "builder"});
    if let Some(c) = cost {
        ev["cost"] = json!(c);
    }
    bf::events::append(&p, "unit.role-report", ev).unwrap();
}

fn set_cap(fx: &Fx, cap: &str, unknown_limit: Option<&str>) {
    let pol = fx.root.join("factory/policy.toml");
    let mut t = fs::read_to_string(&pol).unwrap();
    t = t.replacen("cap = 0.0", &format!("cap = {cap}"), 1);
    if let Some(u) = unknown_limit {
        if t.contains("unknown_limit") {
            let lines: Vec<String> = t
                .lines()
                .map(|l| {
                    if l.trim_start().starts_with("unknown_limit") {
                        format!("unknown_limit = {u}")
                    } else {
                        l.to_string()
                    }
                })
                .collect();
            t = lines.join("\n") + "\n";
        } else {
            t = t.replacen("[budget]\n", &format!("[budget]\nunknown_limit = {u}\n"), 1);
        }
    }
    fs::write(&pol, t).unwrap();
    fx.must(&["policy", "diff"]);
    fx.human("Yes, I accept the new policy.");
    fx.must(&[
        "policy",
        "accept",
        "--quote",
        "Yes, I accept the new policy.",
    ]);
}

/// A workspace whose policy, accepted before any intent is made, sets the cap, and the intents of it.
fn intents_under_cap(names: &[&str], cap: &str, unknown_limit: Option<&str>) -> Fx {
    let fx = Fx::new();
    set_cap(&fx, cap, unknown_limit);
    for n in names {
        new_intent(&fx, n);
    }
    fx
}

/// Every directive for the human of `bf next` has an entry of its kind and thing in `bf waiting`, with
/// the sentence `bf next` gives, and the same entry stands in the group of `bf status` (R-14, D-61).
fn assert_next_and_waiting_agree(fx: &Fx) -> Vec<Value> {
    let next = fx.must(&["next", "--json"]).json();
    let steps: Vec<Value> = next["directives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["role"] == "human" && d["info"] != true)
        .cloned()
        .collect();
    let w = waiting(fx);
    let st = fx.must(&["status", "--json"]).json();
    for d in &steps {
        assert!(d["wait_kind"].is_string(), "a step with no kind: {d}");
        let has = |list: &Value| {
            list.as_array().unwrap().iter().any(|e| {
                e["kind"] == d["wait_kind"]
                    && e["thing"] == d["wait_thing"]
                    && e["sentence"] == d["step"]
            })
        };
        assert!(has(&w["entries"]), "no entry for {d} in {w}");
        assert!(has(&st["waits"]), "no entry for {d} in the status {st}");
    }
    steps
}

#[allow(clippy::module_inception)]
mod waits_list {
    use super::*;

    #[test]
    fn every_kind_has_a_word_a_sentence_and_a_page_alias() {
        assert_eq!(Kind::ALL.len(), waits::NAMES.len());
        for k in Kind::ALL {
            let key = format!("cli.waits.step.{}", k.name());
            assert!(bf::strings::raw(&key).is_some(), "{key} has no sentence");
            assert_eq!(Kind::from_name(k.name()), Some(k));
        }
        for v in waits::SENTENCES {
            assert!(
                bf::strings::raw(&format!("cli.waits.step.{v}")).is_some(),
                "{v}"
            );
            assert!(
                bf::strings::raw(&format!("page.waits.step.{v}")).is_some(),
                "the page alias of {v} is missing"
            );
        }
    }

    /// T-14: a test that reads the engine's code. Every variant given to the registry's builders has a
    /// sentence the build checks, so none falls back to the base sentence.
    #[test]
    fn every_variant_given_to_a_builder_is_in_the_list_the_build_checks() {
        let mut found = 0;
        for (f, text) in outside_waits() {
            let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
            let mut rest = flat.as_str();
            while let Some(i) = rest.find("Kind::") {
                rest = &rest[i + 6..];
                let name: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
                let after = rest[name.len()..].trim_start_matches([',', ' ']);
                if let Some(lit) = after.strip_prefix('"') {
                    let variant = &lit[..lit.find('"').unwrap_or(0)];
                    if !variant.is_empty() && Kind::ALL.iter().any(|k| k.name() == snake(&name)) {
                        found += 1;
                        let key = format!("{}_{variant}", snake(&name));
                        assert!(
                            waits::SENTENCES.contains(&key.as_str()),
                            "{}: the variant {key} has no sentence in the list",
                            f.display()
                        );
                    }
                }
            }
        }
        assert!(found >= 8, "the scan found only {found} variants");
    }

    /// T-14: no directive for the human and no hold told by a refusal is built outside the module, and
    /// no other module holds a list of the kinds.
    #[test]
    fn no_step_or_hold_is_built_outside_the_module_and_no_other_list_of_kinds_exists() {
        let mut bad = Vec::new();
        for (f, text) in outside_waits() {
            for (i, l) in text.lines().enumerate() {
                let sq: String = l.chars().filter(|c| !c.is_whitespace()).collect();
                let human = sq.contains("\"role\":\"human\"") || sq.contains("\"role\"=\"human\"");
                // The refusals of the holds, and the names of the kinds, belong to the registry.
                let hold = [
                    "\"policy.state.never\"",
                    "\"policy.space.in_force_changed\"",
                    "\"cli.waits.hold.",
                ]
                .iter()
                .any(|k| sq.contains(k));
                let kinds = [
                    "\"worker_question\"",
                    "\"review_parked\"",
                    "\"fix_design\"",
                    "\"sync_parked\"",
                ]
                .iter()
                .any(|k| sq.contains(k));
                if human || hold || kinds {
                    bad.push(format!("{}:{}", f.display(), i + 1));
                }
            }
        }
        assert!(
            bad.is_empty(),
            "a step, a hold or a list of kinds outside waits.rs: {bad:?}"
        );
    }

    #[test]
    fn a_directive_is_built_under_a_kind_with_its_sentence() {
        let d = waits::directive(
            Kind::Unit,
            "blocked",
            "U-7",
            "",
            json!({"action": "decide-unit", "unit": "U-7"}),
        );
        assert_eq!(d["role"], "human");
        assert_eq!(d["wait_kind"], "unit");
        assert!(d["step"].as_str().unwrap().contains("blocked"), "{d}");
        let i = waits::info_directive(Kind::Findings, "waiting", "K-1", "", json!({}));
        assert_eq!(i["info"], true);
    }

    /// T-14: an intent put into a state for each kind its state alone gives has an entry that names the
    /// step, and the empty state has none.
    #[test]
    fn the_table_of_states_gives_an_entry_for_each_kind() {
        use bf::events::{Amend, CkFixOpen, State, UnitSt};
        let empty = State::default();
        assert!(waits::state_entries("default", "first", &empty).is_empty());
        let find = |st: &State, kind: Kind, variant: &str| {
            let es = waits::state_entries("default", "first", st);
            let e = es
                .iter()
                .find(|e| e.kind == kind && e.variant == variant)
                .unwrap_or_else(|| panic!("no entry of {} {variant}: {es:?}", kind.name()));
            assert!(!e.sentence().is_empty());
            e.clone()
        };
        for state in ["parked", "blocked"] {
            let mut st = State::default();
            st.units.insert(
                "U-1".into(),
                UnitSt {
                    state: state.into(),
                    ..Default::default()
                },
            );
            let e = find(&st, Kind::Unit, state);
            assert_eq!(e.thing, "U-1");
            assert!(e.sentence().contains(state), "{}", e.sentence());
        }
        let mut st = State {
            ck_fix: Some(CkFixOpen {
                checkpoint: "K-1".into(),
                phase: "gap".into(),
                missing: vec!["a unit".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        find(&st, Kind::FixParked, "gap");
        st.ck_fix = Some(CkFixOpen {
            checkpoint: "K-1".into(),
            phase: "parked".into(),
            reason: "limit".into(),
            ..Default::default()
        });
        find(&st, Kind::FixParked, "");
        let st = State {
            amends: vec![Amend {
                id: "A-1".into(),
                status: "open".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        find(&st, Kind::Amendment, "");
    }

    #[test]
    fn values_are_text_and_control_characters_are_stripped() {
        let e = waits::Entry {
            space: "default".into(),
            intent: "first".into(),
            kind: Kind::Unit,
            variant: "parked".into(),
            thing: "U-1\u{1b}[31m<b>x</b>".into(),
            since: String::new(),
            command: String::new(),
            link: String::new(),
            fields: json!({}),
        };
        let s = e.sentence();
        assert!(!s.contains('\u{1b}'), "{s:?}");
        assert!(s.contains("<b>x</b>"), "markup is data, never drawn: {s:?}");
        assert_eq!(e.to_json()["thing"], "U-1\u{1b}[31m<b>x</b>");
        assert_eq!(e.to_json()["shown_hash"], e.shown_hash());
    }

    #[test]
    fn nothing_waits_only_for_an_empty_list() {
        let mut w = waits::Waiting::default();
        assert!(w.nothing());
        w.proposals.push(json!({"space": "default", "count": 1}));
        assert!(!w.nothing());
        let mut w = waits::Waiting::default();
        w.space_changes.push(json!({"space": "default"}));
        assert!(!w.nothing());
    }

    /// F-963: one rule decides the hold and the refusal.
    #[test]
    fn the_cap_rule_has_a_variant_for_a_reached_cap_and_one_for_unknown_costs() {
        assert!(waits::cap_rule(0.0, 0, "usd", 99.0, 99).is_none());
        assert!(waits::cap_rule(10.0, 5, "usd", 9.9, 5).is_none());
        let reached = waits::cap_rule(10.0, 5, "usd", 10.0, 0).unwrap();
        assert_eq!(reached.variant, "");
        let unknown = waits::cap_rule(10.0, 5, "usd", 1.0, 6).unwrap();
        assert_eq!(unknown.variant, "unknown");
        assert_eq!((unknown.unknown, unknown.limit), (6, 5));
    }

    #[test]
    fn a_hold_of_a_space_is_drawn_once_with_the_intents_it_stops() {
        let h = waits::Hold {
            space: "default".into(),
            kind: Kind::BudgetCap,
            variant: String::new(),
            spend: Some(12.0),
            cap: 10.0,
            unit: "usd".into(),
            unknown: 0,
            limit: 5,
            intents: vec![
                ("a".into(), "design".into()),
                ("b".into(), "building".into()),
            ],
        };
        let j = h.to_json();
        assert_eq!(j["kind"], "budget_cap");
        assert_eq!(j["cause"], "reached");
        assert_eq!(j["intents"].as_array().unwrap().len(), 2);
        assert!(j["sentence"].as_str().unwrap().contains("12.00"), "{j}");
        let e = h.entry_for("a", "design");
        assert_eq!(e.kind, Kind::BudgetCap);
        assert_eq!(e.to_json()["fields"]["cap"], "10.00");
        let mut u = h.clone();
        u.variant = "unknown".into();
        u.unknown = 7;
        let s = u.sentence();
        assert!(s.contains('7') && s.contains("unknown_limit"), "{s}");
        assert_eq!(u.to_json()["cause"], "unknown");
        assert_eq!(u.to_json()["unknown"], 7);
    }

    #[test]
    fn a_new_project_says_nothing_waits() {
        let fx = Fx::new();
        let v = waiting(&fx);
        assert_eq!(v["nothing_waits"], true, "{v}");
        assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");
        let o = fx.must(&["waiting"]);
        assert!(o.stdout.contains("Nothing waits"), "{}", o.stdout);
    }

    /// R-14: the entries of `bf waiting` and the steps of `bf next` come from one function.
    #[test]
    fn a_run_that_waits_for_its_plan_questions_is_listed_and_bf_next_agrees() {
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.human("yes, make this a test run with simulated approvals");
        fx.must(&[
            "test-mode",
            "grant",
            "--quote",
            "yes, make this a test run with simulated approvals",
        ]);
        fx.must(&["run", "start"]);
        let steps = assert_next_and_waiting_agree(&fx);
        assert!(!steps.is_empty());
        // The sentence names the question, not the id of the action.
        let w = waiting(&fx);
        let q = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "plan_questions")
            .unwrap_or_else(|| panic!("{w}"));
        assert!(!q["sentence"].as_str().unwrap().contains("answer-"), "{q}");
        assert_eq!(w["nothing_waits"], false);
        let t = fx.must(&["waiting"]).stdout;
        assert!(t.contains("What waits for the human"), "{t}");
        let s = fx.must(&["status"]).stdout;
        assert!(s.contains("What this intent waits for"), "{s}");
    }

    /// A question of a design stage, a worker's question on a unit, and the markup of its title.
    #[test]
    fn a_stage_question_and_a_worker_question_are_listed_and_a_title_is_drawn_as_text() {
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.must(&["ask", "--stage", "idea", "--title", "Which greeting?"]);
        let steps = assert_next_and_waiting_agree(&fx);
        assert!(
            steps.iter().any(|d| d["wait_kind"] == "questions"),
            "{steps:?}"
        );
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        let title = "<script>x()</script>\u{1b}[31mred";
        fx.must(&["ask", "--unit", "U-1", "--title", title]);
        let steps = assert_next_and_waiting_agree(&fx);
        assert!(
            steps.iter().any(|d| d["wait_kind"] == "worker_question"),
            "{steps:?}"
        );
        let w = waiting(&fx);
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "worker_question")
            .unwrap();
        assert_eq!(e["fields"]["title"], title, "the title is data, as text");
        for out in [fx.must(&["waiting"]).stdout, fx.must(&["status"]).stdout] {
            assert!(!out.contains('\u{1b}'), "{out:?}");
        }
    }

    /// The plan repair, the failed check and the checkpoint-step gate of `bf next` are listed as well.
    #[test]
    fn a_marked_check_and_the_gate_that_decides_the_merge_are_listed() {
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        fx.build_unit(
            "U-1",
            "src/hello.txt",
            "X-1",
            &["test", "-f", "src/hello.txt"],
        );
        fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
        let wc = fx.work("K-1");
        let o = fx.bf_stdin(
            &wc,
            &[
                "evidence",
                "unreachable",
                "X-3",
                "--reason",
                "the service is down",
            ],
            "",
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let steps = assert_next_and_waiting_agree(&fx);
        assert!(steps.iter().any(|d| d["wait_kind"] == "check"), "{steps:?}");
    }

    /// F-961: another intent that waits on a question is named by the line for other intents.
    #[test]
    fn another_intent_that_waits_on_a_question_is_counted_in_status_and_next() {
        let fx = intents(&["alpha", "beta"]);
        let quiet = of(&fx, "alpha", &["status", "--json"]).json();
        assert_eq!(quiet["others_wait"], 0, "{quiet}");
        ask_stage(&fx, "beta", "Which greeting?");
        let s = of(&fx, "alpha", &["status", "--json"]).json();
        assert_eq!(s["others_wait"], 1, "{s}");
        let t = of(&fx, "alpha", &["status"]).stdout;
        assert!(t.contains("other intent(s) wait for the human"), "{t}");
        let n = of(&fx, "alpha", &["next", "--json"]).json();
        assert_eq!(n["others_wait"], 1, "{n}");
        // The intent that waits does not count itself.
        let own = of(&fx, "beta", &["status", "--json"]).json();
        assert_eq!(own["others_wait"], 0, "{own}");
        assert!(!own["waits"].as_array().unwrap().is_empty(), "{own}");
    }

    /// TH-16: a forged summary and an old one are rebuilt, and the wait is still listed.
    #[test]
    fn a_forged_summary_and_an_old_one_are_rebuilt_and_the_wait_is_listed() {
        let fx = intents(&["alpha", "beta"]);
        let file = fx.root.join(".bf/intents/default/beta/summary.json");
        let old = fs::read_to_string(&file).unwrap();
        ask_stage(&fx, "beta", "Which greeting?");
        // An old summary: the one from before the question, with its own valid seal.
        fs::write(&file, &old).unwrap();
        let s = of(&fx, "alpha", &["status", "--json"]).json();
        assert_eq!(s["others_wait"], 1, "{s}");
        // A forged one: its content says nothing waits, and its seal is wrong.
        let text = fs::read_to_string(&file).unwrap();
        let mut v: Value = serde_json::from_str(&text).unwrap();
        v["waits"] = json!([]);
        v["seal"] = json!("0000000000000000000000000000000000000000000000000000000000000000");
        fs::write(&file, v.to_string()).unwrap();
        let s = of(&fx, "alpha", &["status", "--json"]).json();
        assert_eq!(s["others_wait"], 1, "{s}");
        let w = waiting(&fx);
        assert_eq!(w["nothing_waits"], false, "{w}");
    }

    /// The reviewer's measure: three intents wait and the space is at its cap. The hold is drawn once
    /// with the three intents it stops, each has an entry of the hold, and `bf next` refuses.
    #[test]
    fn three_intents_waiting_and_a_space_at_its_cap_list_one_hold_and_three_entries() {
        let fx = intents_under_cap(&["alpha", "beta", "gamma"], "1.0", None);
        for i in ["alpha", "beta", "gamma"] {
            ask_stage(&fx, i, "Which greeting?");
        }
        let before = waiting(&fx);
        assert_eq!(before["holds"].as_array().unwrap().len(), 0, "{before}");
        assert_eq!(before["count"]["intents"], 3, "{before}");
        spend(&fx, "alpha", Some(2.0));
        let w = waiting(&fx);
        let holds = w["holds"].as_array().unwrap();
        assert_eq!(holds.len(), 1, "{w}");
        assert_eq!(holds[0]["kind"], "budget_cap");
        assert_eq!(holds[0]["cause"], "reached");
        // The three that wait and the first intent of the project, which does not, are all stopped.
        assert_eq!(holds[0]["intents"].as_array().unwrap().len(), 4, "{w}");
        let entries = w["entries"].as_array().unwrap();
        for i in ["alpha", "beta", "gamma"] {
            let mine: Vec<&Value> = entries.iter().filter(|e| e["intent"] == i).collect();
            assert!(mine.iter().any(|e| e["kind"] == "budget_cap"), "{i}: {w}");
            // The steps the engine withholds because of the hold have no entry.
            assert!(!mine.iter().any(|e| e["kind"] == "questions"), "{i}: {w}");
            let n = of(&fx, i, &["next"]);
            assert_ne!(n.code, 0, "{}", n.all());
            assert!(n.stderr.contains("budget cap"), "{}", n.all());
        }
        let t = fx.must(&["waiting"]).stdout;
        assert!(t.contains("budget cap"), "{t}");
        let s = of(&fx, "beta", &["status"]).stdout;
        assert!(s.contains("What this intent waits for"), "{s}");
        assert!(s.contains("budget cap"), "{s}");
    }

    /// F-963: two intents of one space, each under the cap and together over it, are held and refused
    /// by the same rule.
    #[test]
    fn two_intents_each_under_the_cap_and_together_over_it_are_held_and_refused_alike() {
        let fx = intents_under_cap(&["alpha", "beta"], "1.0", None);
        spend(&fx, "alpha", Some(0.6));
        let w = waiting(&fx);
        assert_eq!(w["holds"].as_array().unwrap().len(), 0, "{w}");
        assert_eq!(of(&fx, "beta", &["next"]).code, 0);
        spend(&fx, "beta", Some(0.6));
        let w = waiting(&fx);
        assert_eq!(w["holds"].as_array().unwrap().len(), 1, "{w}");
        for i in ["alpha", "beta"] {
            let n = of(&fx, i, &["next"]);
            assert_ne!(n.code, 0, "{}", n.all());
        }
    }

    /// D-58, TH-12: too many spends of unknown cost hold the space as a `budget_cap` with its field.
    #[test]
    fn too_many_spends_of_unknown_cost_hold_the_space_with_their_number_and_limit() {
        let fx = intents_under_cap(&["alpha", "beta"], "100.0", Some("1"));
        spend(&fx, "alpha", None);
        let w = waiting(&fx);
        assert_eq!(w["holds"].as_array().unwrap().len(), 0, "{w}");
        spend(&fx, "beta", None);
        let w = waiting(&fx);
        let h = &w["holds"][0];
        assert_eq!(h["kind"], "budget_cap", "{w}");
        assert_eq!(h["cause"], "unknown", "{w}");
        assert_eq!(
            (h["unknown"].as_u64(), h["limit"].as_u64()),
            (Some(2), Some(1))
        );
        assert!(
            h["sentence"].as_str().unwrap().contains("unknown_limit"),
            "{h}"
        );
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "budget_cap")
            .unwrap();
        assert_eq!(e["fields"]["cause"], "unknown", "{e}");
        let n = of(&fx, "alpha", &["next"]);
        assert_ne!(n.code, 0, "{}", n.all());
        assert!(n.stderr.contains("unknown cost"), "{}", n.all());
        let s = of(&fx, "alpha", &["status"]).stdout;
        assert!(s.contains("unknown_limit"), "{s}");
    }

    /// F-964: a policy that waits is a hold told by the registry; `bf waiting` and `bf status` print it
    /// and `bf next` refuses.
    #[test]
    fn a_policy_that_waits_is_printed_by_waiting_and_status_and_refused_by_next() {
        let fx = Fx::new();
        let pol = fx.root.join("factory/policy.toml");
        let t = fs::read_to_string(&pol).unwrap();
        fs::write(&pol, t.replacen("cap = 0.0", "cap = 3.0", 1)).unwrap();
        let w = fx.bf(&["waiting", "--json"]);
        assert_eq!(w.code, 0, "{}", w.all());
        let v = w.json();
        assert_eq!(v["holds"][0]["kind"], "policy", "{v}");
        assert!(v["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "policy"));
        let s = fx.bf(&["status"]);
        assert_eq!(s.code, 0, "{}", s.all());
        assert!(
            s.stdout.contains("What this intent waits for"),
            "{}",
            s.stdout
        );
        assert!(s.stdout.contains("policy"), "{}", s.stdout);
        let n = fx.bf(&["next"]);
        assert_ne!(n.code, 0, "{}", n.all());
        assert!(n.stderr.contains("unaccepted policy"), "{}", n.all());
    }

    /// S-15, state `proposals-only`: a proposed rule that waits has a row of its own, group one holds
    /// the word for nothing, and the rule that was accepted is gone.
    #[test]
    fn a_proposed_rule_is_listed_in_its_own_group_and_holds_no_work() {
        use bf::events::{append_to, Event, Scope};
        let fx = Fx::new();
        let p = fx.project();
        let propose = |id: &str| {
            append_to(
                &p,
                &Scope::Workspace,
                Event::new("rule.proposed", json!({"space": "default", "rule": id})),
            )
            .unwrap();
        };
        propose("RL-1");
        propose("RL-2");
        let v = waiting(&fx);
        assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");
        assert_eq!(v["proposals"][0]["space"], "default", "{v}");
        assert_eq!(v["proposals"][0]["count"], 2, "{v}");
        assert_eq!(v["nothing_waits"], false, "{v}");
        assert_eq!(v["count"]["entries"], 0, "{v}");
        let o = fx.must(&["waiting"]);
        assert!(
            o.stdout.contains("Proposed rules that wait"),
            "{}",
            o.stdout
        );
        assert!(o.stdout.contains("hold no work"), "{}", o.stdout);
        assert!(
            o.stdout.contains("0 step(s) wait in 0 intent(s)"),
            "{}",
            o.stdout
        );
        append_to(
            &p,
            &Scope::Workspace,
            Event::new("rule.accepted", json!({"space": "default", "rule": "RL-1"})),
        )
        .unwrap();
        assert_eq!(waiting(&fx)["proposals"][0]["count"], 1);
        append_to(
            &p,
            &Scope::Workspace,
            Event::new("rule.declined", json!({"space": "default", "rule": "RL-2"})),
        )
        .unwrap();
        let v = waiting(&fx);
        assert_eq!(v["proposals"].as_array().unwrap().len(), 0, "{v}");
        assert_eq!(v["nothing_waits"], true, "{v}");
    }

    /// S-15, state `space-change-only`: a listed change of a space's files has a row with its count and
    /// its time, the word for no recorded link, its note, and no entry.
    #[test]
    fn a_listed_change_of_a_spaces_files_has_its_own_group_with_its_time_and_no_link_word() {
        use bf::events::{append_to, Event, Scope};
        let fx = Fx::new();
        let p = fx.project();
        append_to(
            &p,
            &Scope::Workspace,
            Event::new(
                "space.edit.listed",
                json!({"space": "default", "change": "c1", "paths": ["rules/a.md", "docs/b.md"]}),
            ),
        )
        .unwrap();
        let v = waiting(&fx);
        let c = &v["space_changes"][0];
        assert_eq!(c["space"], "default", "{v}");
        assert_eq!(c["files"], 2, "{v}");
        assert!(!c["since"].as_str().unwrap().is_empty(), "{v}");
        assert_eq!(v["entries"].as_array().unwrap().len(), 0, "{v}");
        assert_eq!(v["nothing_waits"], false, "{v}");
        let o = fx.bf(&["waiting"]);
        assert_eq!(o.code, 0, "{}", o.all());
        assert!(
            o.stdout.contains("Changes of a space's files that wait"),
            "{}",
            o.stdout
        );
        assert!(o.stdout.contains("2 file(s)"), "{}", o.stdout);
        assert!(o.stdout.contains("no page"), "{}", o.stdout);
        assert!(o.stdout.contains("holds no work"), "{}", o.stdout);
        assert!(
            o.stdout.contains("0 step(s) wait in 0 intent(s)"),
            "{}",
            o.stdout
        );
    }

    fn now_secs() -> u64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    /// A held place of the heavy checks and a waiting ticket whose wait began `age` seconds ago, of the
    /// check `X-WAIT` of the intent `alpha`. The files stay locked while the handles live.
    fn heavy_tickets(fx: &Fx, age: u64) -> Vec<fs::File> {
        let dir = bf::evidence::places_dir(&fx.project());
        fs::create_dir_all(&dir).unwrap();
        let place = dir.join("place-0");
        fs::write(
            &place,
            r#"{"pid":4242,"space":"default","intent":"beta","check":"X-HOLD"}"#,
        )
        .unwrap();
        let wait = dir.join("wait-000000000000000000000000000001-4243");
        fs::write(
            &wait,
            json!({"check": "X-WAIT", "since": now_secs() - age, "space": "default", "intent": "alpha"})
                .to_string(),
        )
        .unwrap();
        [place, wait]
            .iter()
            .map(|p| {
                let f = fs::OpenOptions::new()
                    .read(true)
                    .write(true)
                    .open(p)
                    .unwrap();
                f.lock().unwrap();
                f
            })
            .collect()
    }

    /// S-11 and S-15, state `heavy-wait`: a check that waited eleven minutes is an information line with
    /// its holder in `bf status`, `bf waiting` and `bf doctor`, in structured data, and never an entry.
    #[test]
    fn a_check_that_waited_eleven_minutes_is_information_with_its_holder_and_no_entry() {
        let fx = intents(&["alpha", "beta"]);
        ask_stage(&fx, "beta", "Which greeting?");
        let _t = heavy_tickets(&fx, 660);
        // `bf status` of the intent that waits for the place.
        let s = of(&fx, "alpha", &["status"]);
        assert_eq!(s.code, 0, "{}", s.all());
        assert!(s.stdout.contains("X-WAIT"), "{}", s.stdout);
        assert!(s.stdout.contains("X-HOLD"), "{}", s.stdout);
        assert!(s.stdout.contains("default/beta"), "{}", s.stdout);
        assert!(
            s.stdout.contains("asks no step of the human"),
            "{}",
            s.stdout
        );
        let sj = of(&fx, "alpha", &["status", "--json"]).json();
        assert!(sj["waits"].as_array().unwrap().is_empty(), "{sj}");
        assert_eq!(sj["heavy_waits"][0]["check"], "X-WAIT", "{sj}");
        // Another intent's status tells no such line.
        let b = of(&fx, "beta", &["status"]).stdout;
        assert!(!b.contains("X-WAIT"), "{b}");
        // `bf waiting`: the count line holds the entry of beta alone, and the line follows it.
        let w = waiting(&fx);
        let h = &w["heavy_waits"][0];
        assert_eq!(h["space"], "default", "{w}");
        assert_eq!(h["intent"], "alpha", "{w}");
        assert_eq!(h["check"], "X-WAIT", "{w}");
        assert_eq!(h["limit_seconds"], 600, "{w}");
        assert!(h["waited_seconds"].as_u64().unwrap() >= 660, "{w}");
        assert_eq!(h["holders"][0]["pid"], 4242, "{w}");
        assert_eq!(h["holders"][0]["check"], "X-HOLD", "{w}");
        assert_eq!(w["count"]["entries"], 1, "{w}");
        assert!(w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["intent"] == "beta"));
        let t = fx.must(&["waiting"]).stdout;
        assert!(t.contains("default/alpha: the check X-WAIT"), "{t}");
        assert!(t.contains("1 step(s) wait in 1 intent(s)"), "{t}");
        assert!(t.contains("asks no step of the human"), "{t}");
        // `bf doctor` tells it for every intent of the workspace, with the same words.
        let d = fx.bf(&["doctor"]);
        assert!(
            d.all().contains("default/alpha: the check X-WAIT"),
            "{}",
            d.all()
        );
        assert!(d.all().contains("asks no step of the human"), "{}", d.all());
        assert!(d
            .all()
            .contains("the wait ends when a holder's process ends"));
        let dj = fx.bf(&["doctor", "--json"]).json();
        assert_eq!(dj["heavy_wait_rows"][0]["check"], "X-WAIT", "{dj}");
    }

    /// S-15, state `heavy-wait-only`: no entry and a long wait. The line for nothing, then the
    /// information line, and exit code 0. A wait of nine minutes tells nothing.
    #[test]
    fn a_long_wait_alone_prints_the_nothing_line_then_the_information_line() {
        let fx = intents(&["alpha"]);
        let t = heavy_tickets(&fx, 660);
        let o = fx.bf(&["waiting"]);
        assert_eq!(o.code, 0, "{}", o.all());
        let nothing = o.stdout.find("Nothing waits for the human").expect("none");
        let line = o.stdout.find("the check X-WAIT").expect("the line");
        assert!(nothing < line, "{}", o.stdout);
        assert!(!o.stdout.contains("step(s) wait in"), "{}", o.stdout);
        let v = waiting(&fx);
        assert_eq!(v["nothing_waits"], true, "{v}");
        assert_eq!(v["heavy_waits"].as_array().unwrap().len(), 1, "{v}");
        drop(t);
        let fx = intents(&["alpha"]);
        let _t = heavy_tickets(&fx, 540);
        assert!(waiting(&fx)["heavy_waits"].as_array().unwrap().is_empty());
        assert!(!fx.must(&["waiting"]).stdout.contains("X-WAIT"));
    }

    /// F-121: `bf doctor --json` gives the holder of a lock from its lock file.
    #[test]
    fn doctor_gives_the_holder_of_a_held_lock_from_its_lock_file() {
        let fx = intents(&["alpha"]);
        let d = fx.bf(&["doctor", "--json"]).json();
        assert!(
            d["locks"].is_array() && d["heavy_wait_rows"].is_array(),
            "{d}"
        );
        let p = project(&fx, "alpha");
        let held = bf::lock::state_leaf(&p, "marked.lock", "mark the conductor").unwrap();
        let d = fx.bf(&["doctor", "--json"]).json();
        let l = d["locks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["holder"]["pid"] == std::process::id())
            .unwrap_or_else(|| panic!("no lock with a holder in {d}"));
        assert_eq!(l["held"], true, "{l}");
        assert_eq!(l["holder"]["pid"], std::process::id(), "{l}");
        assert_eq!(l["holder"]["intent"], "alpha", "{l}");
        drop(held);
        let d = fx.bf(&["doctor", "--json"]).json();
        assert!(d["locks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["holder"]["pid"] != std::process::id()));
    }

    /// F-977, C-10 `listed with a hash`: the event that begins a wait holds the hash of what the human
    /// is shown, and the entry read later holds the same value.
    #[test]
    fn the_event_that_begins_a_wait_holds_the_hash_the_entry_shows() {
        let fx = intents(&["alpha"]);
        let p = project(&fx, "alpha");
        bf::events::append(&p, "unit.park", json!({"unit": "U-9", "reason": "tests"})).unwrap();
        bf::events::append(&p, "unit.role-report", json!({"unit": "U-9"})).unwrap();
        let log = fs::read_to_string(
            fx.root
                .join("factory/spaces/default/intents/alpha/log/events.jsonl"),
        )
        .unwrap();
        let events: Vec<Value> = log
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect();
        let park = events.iter().find(|e| e["kind"] == "unit.park").unwrap();
        let want = waits::shown_hash_of(Kind::Unit, "parked", "U-9");
        assert_eq!(park["shown_hash"], want.as_str(), "{park}");
        // An event that begins no wait holds none.
        let other = events
            .iter()
            .find(|e| e["kind"] == "unit.role-report")
            .unwrap();
        assert!(other.get("shown_hash").is_none(), "{other}");
        let w = of(&fx, "alpha", &["waiting", "--json"]).json();
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "unit" && e["thing"] == "U-9")
            .unwrap_or_else(|| panic!("{w}"));
        assert_eq!(e["shown_hash"], want.as_str(), "{e}");
        // The same function answers for every event that begins a wait, and for no other.
        for (event, data, kind, variant, thing) in [
            ("gate.open", json!({"gate": "plan"}), Kind::Gate, "", "plan"),
            (
                "checkpoint.sync.park",
                json!({"checkpoint": "K-1"}),
                Kind::SyncParked,
                "",
                "K-1",
            ),
            (
                "checkpoint.fix.gap",
                json!({"checkpoint": "K-1"}),
                Kind::FixParked,
                "gap",
                "K-1",
            ),
            (
                "evidence.outcome",
                json!({"check": "X-3", "outcome": "unreachable"}),
                Kind::Check,
                "unreachable",
                "X-3",
            ),
            (
                "amend.open",
                json!({"amend": "A-1"}),
                Kind::Amendment,
                "",
                "A-1",
            ),
        ] {
            assert_eq!(
                waits::begin_hash(event, &data),
                Some(waits::shown_hash_of(kind, variant, thing)),
                "{event}"
            );
        }
        assert_eq!(
            waits::begin_hash("unit.land", &json!({"unit": "U-9"})),
            None
        );
    }

    /// F-982: an append writes the steps of the state alone, and the list that reads the entries of the
    /// intent has them whole, so the cost of `bf next` is not paid at every append.
    #[test]
    fn the_summary_an_append_writes_is_partial_and_a_read_of_the_entries_makes_it_whole() {
        let fx = intents(&["alpha", "beta"]);
        let file = fx.root.join(".bf/intents/default/beta/summary.json");
        ask_stage(&fx, "beta", "Which greeting?");
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["partial"], true, "an append writes a partial summary");
        let p = project(&fx, "alpha");
        let s = bf::summary::read_state(&p, "default", "beta").unwrap();
        assert!(s.partial, "the state readers trust it as it lies");
        let s = bf::summary::read(&p, "default", "beta").unwrap();
        assert!(!s.partial);
        assert!(!s.waits.is_empty(), "the question is an entry");
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["partial"], false, "the whole one is stored");
    }

    /// T-14: a kind added behind the test flag is listed by the three outputs with no change of any
    /// screen: one variant, one call where the step arises, and rows of the strings file.
    #[test]
    fn a_kind_added_behind_the_test_flag_is_in_next_status_and_waiting() {
        let fx = Fx::new();
        fx.tiny();
        fx.name_every_check("R-1");
        fx.design_reviews_off();
        fx.start_test_run();
        let env = [("BF_TEST_EXTRA_KIND", "1")];
        let next = fx.bf_env(&fx.root, &["next", "--json"], "", &env).json();
        let d = next["directives"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["wait_kind"] == "test_probe")
            .unwrap_or_else(|| panic!("{next}"));
        assert_eq!(d["role"], "human");
        let w = fx.bf_env(&fx.root, &["waiting", "--json"], "", &env).json();
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "test_probe")
            .unwrap_or_else(|| panic!("{w}"));
        assert_eq!(e["sentence"], d["step"]);
        assert_eq!(e["word"], "test probe");
        let st = fx.bf_env(&fx.root, &["status", "--json"], "", &env).json();
        assert!(
            st["waits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["kind"] == "test_probe" && e["sentence"] == d["step"]),
            "{st}"
        );
        for args in [&["status"][..], &["waiting"][..]] {
            let t = fx.bf_env(&fx.root, args, "", &env).stdout;
            assert!(t.contains("probe-1"), "{args:?}: {t}");
            assert!(t.contains("test probe"), "{args:?}: {t}");
        }
        // Without the flag the kind is nowhere.
        let w = waiting(&fx);
        assert!(w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["kind"] != "test_probe"));
        // And the state of nothing is still nothing: no entry, no word that something waits.
        assert_eq!(waits::Waiting::default().to_json()["nothing_waits"], true);
    }

    /// T-14, the table of states: a parked sync gives an entry.
    #[test]
    fn a_parked_sync_gives_an_entry_of_its_kind() {
        use bf::events::{State, SyncOpen};
        let so = |phase: &str| SyncOpen {
            checkpoint: "K-1".into(),
            repos: vec![],
            phase: phase.into(),
            rounds: 0,
            reason: "a conflict".into(),
            findings: vec![],
            open_seq: 1,
            park_seq: 2,
            floor: 0,
            failed: vec![],
            unblocks: 0,
            block_seq: 0,
            wait_seq: 0,
        };
        let st = State {
            sync_open: Some(so("parked")),
            ..Default::default()
        };
        let es = waits::state_entries("default", "first", &st);
        let e = es.iter().find(|e| e.kind == Kind::SyncParked).unwrap();
        assert_eq!(e.thing, "K-1");
        assert!(e.command.contains("--release"), "{}", e.command);
        assert!(e.sentence().contains("K-1"), "{}", e.sentence());
        for phase in ["resolve", "review", "blocked"] {
            let st = State {
                sync_open: Some(so(phase)),
                ..Default::default()
            };
            assert!(waits::state_entries("default", "first", &st).is_empty());
        }
    }

    /// T-14, the table of states: a log cut outside the engine is the entry `head` of its intent only.
    #[test]
    fn a_log_that_does_not_match_its_head_is_a_head_entry_of_that_intent_alone() {
        let fx = intents(&["alpha", "beta"]);
        ask_stage(&fx, "beta", "Which greeting?");
        let log = fx
            .root
            .join("factory/spaces/default/intents/alpha/log/events.jsonl");
        let text = fs::read_to_string(&log).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        lines.pop();
        fs::write(&log, lines.join("\n") + "\n").unwrap();
        let w = waiting(&fx);
        let heads: Vec<&Value> = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "head")
            .collect();
        assert_eq!(heads.len(), 1, "{w}");
        assert_eq!(heads[0]["intent"], "alpha", "{w}");
        assert_eq!(heads[0]["variant"], "log", "{w}");
        assert_eq!(w["nothing_waits"], false);
        // The other intent still lists its own step.
        assert!(w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["intent"] == "beta" && e["kind"] == "questions"));
        let t = fx.must(&["waiting"]).stdout;
        assert!(t.contains("does not match its head"), "{t}");
    }

    /// T-14, the table of states: a main branch that differs from its note is the entry `head` of an
    /// intent, in `bf waiting` and in `bf status` alike.
    #[test]
    fn a_main_branch_that_differs_from_its_note_is_a_head_entry_in_waiting_and_status() {
        let fx = intents(&["alpha"]);
        // The branch the engine watches is moved away outside the engine: it differs from its note.
        git(&fx.root, &["branch", "-m", "elsewhere"]);
        let w = waiting(&fx);
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "head" && e["variant"] == "main")
            .unwrap_or_else(|| panic!("{w}"));
        assert_eq!(e["intent"], "alpha");
        let s = of(&fx, "alpha", &["status", "--json"]).json();
        assert!(
            s["waits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|x| x["kind"] == "head" && x["sentence"] == e["sentence"]),
            "{s}"
        );
        assert_eq!(w["nothing_waits"], false);
    }

    /// One unit, one checkpoint with a command check and the review as a named check, a unit that has
    /// landed: the scenario of a checkpoint that waits for its review.
    fn checkpoint_with_a_review(fx: &Fx) {
        for (k, t) in [
            ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n"),
            ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n"),
            ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
            ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
            ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n"),
            ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\",\"X-3\"]\n"),
        ] {
            let r = fx.put(k, t);
            assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
        }
        fx.commit_all("records");
        fx.must(&[
            "checks",
            "propose",
            "checkpoint-review=on",
            "idea-review=off:the test does not exercise it",
            "requirements-review=off:the test does not exercise it",
            "architecture-review=off:the test does not exercise it",
            "plan-review=off:the test does not exercise it",
            "--scope",
            "default",
        ]);
        fx.human("Yes, the checkpoint review is on.");
        fx.must(&["checks", "set", "--quote", "the checkpoint review is on"]);
        fx.must(&["gate", "open", "plan"]);
        fx.human("I approve the plan.");
        fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
        fx.must(&["run", "start"]);
        fx.answer_plan_questions();
        let wc = PathBuf::from(
            fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
                .as_str()
                .unwrap(),
        );
        fs::create_dir_all(wc.join("src")).unwrap();
        fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
        fx.must_in(
            &wc,
            &[
                "evidence",
                "run",
                "X-1",
                "--unit",
                "U-1",
                "--",
                "test",
                "-f",
                "src/a.txt",
            ],
        );
        fx.must(&["report", "U-1", "--result", "built"]);
        fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
        fx.must(&["unit", "land", "U-1"]);
    }

    fn review_report(fx: &Fx, severity: &str, title: &str, confirmed: Option<&str>) {
        fx.must(&["brief", "K-1", "--role", "reviewer", "--json"]);
        let mut body = json!({
            "areas": [{"area": "the close rule", "how": "read"}, {"area": "the file check", "how": "built and run"}],
            "findings": [{"title": title, "severity": severity, "where": "src/a.txt:1", "action": "change it"}],
        });
        if let Some(c) = confirmed {
            body["confirmed"] = json!([c]);
        }
        let o = fx.bf_stdin(
            &fx.root,
            &[
                "report",
                "K-1",
                "--role",
                "reviewer",
                "--result",
                "findings",
                "--findings",
                "-",
            ],
            &body.to_string(),
        );
        assert_eq!(o.code, 0, "{}", o.all());
    }

    /// T-14, the table of states: a checkpoint parked at the limit of its reviews is the kind
    /// `review_parked`, and `bf next`, `bf status` and `bf waiting` give the same step.
    #[test]
    fn a_checkpoint_parked_at_the_limit_of_its_reviews_is_listed_by_the_three_outputs() {
        let fx = Fx::new();
        fx.set_policy("checkpoint_reviews = 3", "checkpoint_reviews = 2");
        checkpoint_with_a_review(&fx);
        review_report(&fx, "high", "one", None);
        fx.pass_checkpoint_fix("changed by the fix\n");
        review_report(&fx, "medium", "two", Some("r1.1"));
        let steps = assert_next_and_waiting_agree(&fx);
        assert!(
            steps.iter().any(|d| d["wait_kind"] == "review_parked"),
            "{steps:?}"
        );
        let t = fx.must(&["waiting"]).stdout;
        assert!(t.contains("review"), "{t}");
    }

    /// T-14, the table of states: findings to decide are the kind `findings`, in the three outputs.
    #[test]
    fn findings_to_decide_are_listed_by_the_three_outputs() {
        let fx = Fx::new();
        for (k, t) in [
            ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n".to_string()),
            ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\", \"tests/a_test.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
            ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
            ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"grep -q fixed src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n".to_string()),
            ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n".to_string()),
        ] {
            let r = fx.put(k, &t);
            assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
        }
        fx.commit_all("records");
        fx.must(&["gate", "open", "plan"]);
        fx.human("I approve the plan.");
        fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
        fx.must(&["run", "start"]);
        fx.answer_plan_questions();
        let wc = PathBuf::from(
            fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
                .as_str()
                .unwrap(),
        );
        fs::create_dir_all(wc.join("src")).unwrap();
        fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
        fx.must_in(
            &wc,
            &[
                "evidence",
                "run",
                "X-1",
                "--unit",
                "U-1",
                "--",
                "test",
                "-f",
                "src/a.txt",
            ],
        );
        fx.must(&["report", "U-1", "--result", "built"]);
        fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
        fx.must(&["unit", "land", "U-1"]);
        let k = fx.work("K-1");
        // The failed checkpoint check opens the fix when `bf next` is asked.
        fx.bf_in(
            &k,
            &[
                "evidence",
                "run",
                "X-2",
                "--",
                "grep",
                "-q",
                "fixed",
                "src/a.txt",
            ],
        );
        fx.must(&["next", "--json"]);
        fs::write(k.join("src/a.txt"), "fixed\n").unwrap();
        git(&k, &["add", "-A"]);
        git(&k, &["commit", "-q", "-m", "the fix"]);
        fx.must_in(
            &k,
            &[
                "evidence",
                "run",
                "X-2",
                "--",
                "grep",
                "-q",
                "fixed",
                "src/a.txt",
            ],
        );
        fx.must_in(
            &k,
            &["report", "K-1", "--role", "builder", "--result", "built"],
        );
        let lows = json!([
            {"title": "name", "severity": "low", "where": "src/a.txt", "action": "tidy"},
            {"title": "comment", "severity": "low", "where": "src/a.txt", "action": "tidy"}
        ]);
        let o = fx.bf_stdin(
            &k,
            &[
                "report",
                "K-1",
                "--role",
                "reviewer",
                "--result",
                "findings",
                "--findings",
                "-",
            ],
            &lows.to_string(),
        );
        assert_eq!(o.code, 0, "{}", o.all());
        let steps = assert_next_and_waiting_agree(&fx);
        let f = steps
            .iter()
            .find(|d| d["wait_kind"] == "findings")
            .unwrap_or_else(|| panic!("{steps:?}"));
        assert_eq!(f["action"], "decide-low-findings", "{f}");
    }

    /// T-14 and R-13: the gate of a checkpoint that decides the merge carries the field and its line.
    #[test]
    fn the_gate_that_decides_a_merge_is_listed_with_its_field_and_its_line() {
        let fx = Fx::new();
        fx.tiny();
        // The checkpoint stops for the human, so its close decides a merge.
        let f = fx.root.join(".bf/drafts/K-1.toml");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(
            &f,
            "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"Both messages\"\nafter=[\"U-1\",\"U-2\"]\nproves=[\"R-1\",\"R-2\",\"C-1\"]\nchecks=[\"X-3\"]\nhuman_step=\"Read both messages aloud\"\non_human_step=\"stop\"\n",
        )
        .unwrap();
        fx.must(&[
            "record",
            "put",
            "checkpoint",
            "--file",
            f.to_str().unwrap(),
            "--replace",
        ]);
        fx.commit_all("the checkpoint stops");
        fx.design_reviews_off();
        fx.start_test_run();
        fx.build_unit(
            "U-1",
            "src/hello.txt",
            "X-1",
            &["test", "-f", "src/hello.txt"],
        );
        fx.build_unit("U-2", "src/bye.txt", "X-2", &["test", "-f", "src/bye.txt"]);
        let wc = fx.work("K-1");
        fx.must_in(
            &wc,
            &[
                "evidence",
                "run",
                "X-3",
                "--",
                "ls",
                "src/hello.txt",
                "src/bye.txt",
            ],
        );
        let steps = assert_next_and_waiting_agree(&fx);
        let g = steps
            .iter()
            .find(|d| d["wait_kind"] == "gate" && d["decides_merge"] == true)
            .unwrap_or_else(|| panic!("{steps:?} {}", fx.must(&["next", "--json"]).stdout));
        let w = waiting(&fx);
        let e = w["entries"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["kind"] == "gate" && e["fields"]["decides_merge"] == true)
            .unwrap_or_else(|| panic!("{w}"));
        assert_eq!(e["thing"], g["wait_thing"]);
        let t = fx.must(&["waiting"]).stdout;
        assert!(
            t.contains("merge"),
            "the line that this gate decides the merge: {t}"
        );
    }

    /// T-3: a command of one intent takes no longer because other intents exist, and it reads no other
    /// intent's log. A timing test.
    #[test]
    fn timing_command_with_twenty_intents() {
        let median = |fx: &Fx| {
            let mut v = Vec::new();
            for _ in 0..7 {
                let (o, took) = cpu_time::measure(|| of(fx, "alpha", &["status", "--json"]));
                v.push(cpu_time::ms(took));
                assert_eq!(o.code, 0, "{}", o.all());
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            v[v.len() / 2]
        };
        let one = intents(&["alpha"]);
        median(&one);
        let base = median(&one);
        let names: Vec<String> = (0..20).map(|i| format!("i{i:02}")).collect();
        let many = intents(&["alpha"]);
        for n in &names {
            new_intent(&many, n);
        }
        ask_stage(&many, "i03", "Which greeting?");
        // Every summary is read once, so each is sealed and current.
        let first = of(&many, "alpha", &["status", "--json"]).json();
        assert_eq!(first["others_wait"], 1, "{first}");
        // No other intent's log is read afterwards: take the right to read from every one of them.
        let logs: Vec<PathBuf> = names
            .iter()
            .map(|n| {
                many.root
                    .join("factory/spaces/default/intents")
                    .join(n)
                    .join("log/events.jsonl")
            })
            .collect();
        use std::os::unix::fs::PermissionsExt;
        for l in &logs {
            fs::set_permissions(l, fs::Permissions::from_mode(0o000)).unwrap();
        }
        let again = of(&many, "alpha", &["status", "--json"]).json();
        let n = of(&many, "alpha", &["next", "--json"]).json();
        let with = median(&many);
        for l in &logs {
            fs::set_permissions(l, fs::Permissions::from_mode(0o644)).unwrap();
        }
        assert_eq!(again["others_wait"], 1, "no other log was read: {again}");
        assert_eq!(n["others_wait"], 1, "{n}");
        // The budget of one intent holds for one intent among many: the same median within half as
        // much again, and 100 ms for the one summary read and the process start-up noise (T-3). The
        // logs of the twenty others were unreadable while it ran, so the median proves no log was read.
        cpu_time::budget(
            &format!("twenty intents against one intent at {base:.0} ms"),
            with,
            base * 1.5 + 100.0,
        );
    }
}
