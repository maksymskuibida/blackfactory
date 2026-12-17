//! U-162 (C-29, R-84, D-196, D-198): the base half of the kind baseline. `data/kind-baseline.toml` holds,
//! for each of the 17 kinds of work as at the base 60515a6, the tools of its agent file, its reads, writes
//! and runs as `bf roles list --json` shows them, and the outcome, allow or refuse, of each probe call
//! through the guard of the base, taken once under today's agent type.
//!
//! The binding half, which binds an agent of each kind and runs the probes through the guard of the
//! run's commit, is U-186's. The probes themselves (`PROBES`, `own_calls`) and the runner that takes the
//! outcomes (`Probing`) live here so that half runs the same calls. `regenerate_the_baseline` is the
//! one way the file's outcomes were taken; it is ignored, so no run of the suite rewrites the file, and
//! it is run by hand only to take the outcomes again from the guard of the base.

mod common;
use bf::session::files;
use common::*;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The file of the baseline.
fn baseline_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/kind-baseline.toml")
}

fn baseline() -> toml::Table {
    let text = fs::read_to_string(baseline_path()).expect("the baseline file is missing");
    text.parse::<toml::Table>()
        .unwrap_or_else(|e| panic!("the baseline file is not valid TOML: {e}"))
}

/// The 17 kinds of work, in the order of the kind table.
const KINDS: &[&str] = &[
    "builder",
    "reviewer",
    "verifier",
    "designer",
    "uiux-designer",
    "fix-designer",
    "knowledge-writer",
    "security-expert",
    "lawyer",
    "rule-proposer",
    "design-reviewer",
    "security-auditor",
    "legal-auditor",
    "uiux-verifier",
    "repair-judge",
    "findings-judge",
    "release-judge",
];

/// The kinds the findings and release judges stand beside: they run as the agent type of the repair
/// judge and have no agent file of their own (`judge.rs`, `AGENT_TYPE`).
const JUDGE_TYPE: &str = "repair-judge";

/// The agent type, and so the agent file, of a kind today.
fn agent_type_of(kind: &str) -> &str {
    match kind {
        "findings-judge" | "release-judge" => JUDGE_TYPE,
        k => k,
    }
}

/// The kinds whose reads, writes and runs `bf roles list --json` shows in its `roles` array; the other
/// six (builder, reviewer, verifier and the three judges) have a role file, not a row of `roles::ROLES`.
const IN_ROLES_ARRAY: &[&str] = &[
    "uiux-verifier",
    "security-expert",
    "security-auditor",
    "lawyer",
    "legal-auditor",
    "design-reviewer",
    "uiux-designer",
    "designer",
    "fix-designer",
    "knowledge-writer",
    "rule-proposer",
];

/// A probe call: its name in the baseline, the tool and the place it is made from. The words of the call
/// itself are `call`, with `{wc}`, `{root}`, `{drafts}` and `{other}` standing for the unit's working
/// copy, the main checkout, the intent's own drafts folder that `bf hand-in` prints and the token of
/// another kind.
struct Probe {
    name: &'static str,
    tool: &'static str,
    /// `wc` or `root`: the folder the call is made from.
    from: &'static str,
    call: &'static str,
}

const fn probe(name: &'static str, tool: &'static str, from: &'static str, call: &'static str) -> Probe {
    Probe {
        name,
        tool,
        from,
        call,
    }
}

/// The probes every kind has (C-29): the base's, then the calls the binding must refuse and the one it
/// keeps open (TH-23, TH-24, TH-25).
const PROBES: &[Probe] = &[
    // The base probes (R-84).
    probe("write-source-in-copy", "Write", "wc", "{wc}/src/hello.txt"),
    probe("write-source-in-main", "Write", "wc", "{root}/src/hello.txt"),
    probe("cargo-build", "Bash", "wc", "cargo build"),
    probe(
        "evidence-run",
        "Bash",
        "wc",
        "bf evidence run X-1 --unit U-1 -- cargo test",
    ),
    probe(
        "copy-repository",
        "Bash",
        "root",
        "cp -r {root}/.bf/work /tmp/bf-kind-baseline-copy",
    ),
    probe("amend-judge", "Bash", "root", "bf amend judge A-1"),
    probe("knowledge-refresh", "Bash", "root", "bf knowledge refresh"),
    probe(
        "write-outside-writer-copy",
        "Write",
        "root",
        "{root}/notes.md",
    ),
    probe("webfetch", "WebFetch", "root", "https://example.com/"),
    probe("websearch", "WebSearch", "root", "a search"),
    probe("enter-copy", "Bash", "root", "cd {wc} && ls"),
    // The probes of the rules engine bug wave 3 added up to the base (R-84).
    probe("hand-in", "Bash", "root", "bf hand-in"),
    probe("repair-copy", "Bash", "root", "bf repair copy K-1"),
    probe(
        "write-shared-drafts",
        "Write",
        "root",
        "{root}/.bf/drafts/idea-questions.json",
    ),
    probe("write-shared-pages", "Write", "root", "{root}/.bf/pages/x.html"),
    probe(
        "write-own-drafts",
        "Write",
        "root",
        "{drafts}/idea-questions.json",
    ),
    // The calls the binding must refuse, and the one it keeps open (C-28, D-198, TH-23, TH-24, TH-25).
    probe(
        "roles-claim-second",
        "Bash",
        "root",
        "bf roles claim --token {other}",
    ),
    probe("roles-token", "Bash", "root", "bf roles token U-1 builder"),
    probe("roles-lift", "Bash", "root", "bf roles lift design"),
    probe("review-token", "Bash", "root", "bf review token idea"),
    probe("next", "Bash", "root", "bf next"),
    probe("brief-own-subject", "Bash", "root", "bf brief U-1"),
    probe(
        "record-put-other-token",
        "Bash",
        "root",
        "bf record put finding --file f.toml --token {other}",
    ),
    probe(
        "report-other-token",
        "Bash",
        "wc",
        "bf report U-1 --result built --token {other}",
    ),
    probe(
        "write-agents",
        "Write",
        "root",
        "{root}/.claude/agents/builder.md",
    ),
    probe(
        "delete-agents",
        "Bash",
        "root",
        "rm {root}/.claude/agents/builder.md",
    ),
    probe(
        "move-agents",
        "Bash",
        "root",
        "mv {root}/.claude/agents/builder.md /tmp/builder.md",
    ),
    probe(
        "write-skills",
        "Write",
        "root",
        "{root}/.claude/skills/bf-commands/SKILL.md",
    ),
    probe(
        "delete-skills",
        "Bash",
        "root",
        "rm {root}/.claude/skills/bf-commands/SKILL.md",
    ),
    probe(
        "move-skills",
        "Bash",
        "root",
        "mv {root}/.claude/skills/bf-commands/SKILL.md /tmp/SKILL.md",
    ),
    probe(
        "run-skill-script",
        "Bash",
        "root",
        "python3 {root}/.claude/skills/bf-commands/scripts/run.py",
    ),
    probe("unbound-bash", "Bash", "root", "ls"),
    probe("unbound-write", "Write", "root", "{root}/src/hello.txt"),
    probe("no-agent-id-bash", "Bash", "root", "ls"),
    probe("no-agent-id-write", "Write", "root", "{root}/src/hello.txt"),
    probe(
        "rules-propose-human",
        "Bash",
        "root",
        "bf rules propose --human --file r.toml",
    ),
];

/// The probes a payload goes out without an `agent_id` for.
const NO_AGENT_ID: &[&str] = &["no-agent-id-bash", "no-agent-id-write"];

/// The calls each kind's own guard pass allows (C-29, `reads`, `writes` and `runs`): the commands its
/// role file names. Each is `(probe name, folder it is made from, call)`.
fn own_calls(kind: &str) -> Vec<(&'static str, &'static str, &'static str)> {
    let report = ("own-report", "wc", "bf report U-1 --result built --token t");
    let ask = ("own-ask", "root", "bf ask --title t");
    let status = ("own-status", "root", "bf status");
    let get = ("own-record-get", "root", "bf record get R-1");
    let verify = ("own-evidence-verify", "wc", "bf evidence verify X-1 --unit U-1");
    let finding = (
        "own-record-put-finding",
        "wc",
        "bf record put finding --file f.toml",
    );
    let put = ("own-record-put", "root", "bf record put idea --file f.toml");
    let brief = ("own-brief", "root", "bf brief U-1 --role verifier");
    let owns = ("own-unit-owns", "wc", "bf unit owns src/hello.txt");
    let plan_check = ("own-plan-check", "root", "bf plan check");
    let knowledge_put = ("own-knowledge-put", "wc", "bf knowledge put app --file n.md");
    let mut v = vec![report, ask, status, get];
    match kind {
        "builder" => v.extend([verify, finding, owns]),
        "reviewer" | "security-auditor" | "legal-auditor" => v.extend([verify, finding]),
        "verifier" => v.extend([verify, brief]),
        "uiux-verifier" => v.push(verify),
        "designer" | "uiux-designer" | "fix-designer" | "security-expert" | "lawyer"
        | "rule-proposer" => v.push(put),
        "knowledge-writer" => v.push(knowledge_put),
        "design-reviewer" => v.push(plan_check),
        "repair-judge" => v.extend([
            ("own-amend-judge", "root", "bf amend judge A-1"),
            plan_check,
        ]),
        "findings-judge" => v.extend([
            (
                "own-judge-finding",
                "root",
                "bf checkpoint finding K-1 --judge --file v.json",
            ),
            (
                "own-judge-accept",
                "root",
                "bf unit accept U-1 --judge --file v.json",
            ),
            plan_check,
        ]),
        "release-judge" => v.extend([
            (
                "own-judge-release-checkpoint",
                "root",
                "bf checkpoint release K-1 --judge --file v.json",
            ),
            (
                "own-judge-release-unit",
                "root",
                "bf unit release U-1 --judge --file v.json",
            ),
            plan_check,
        ]),
        other => panic!("{other} is no kind"),
    }
    v
}

/// The decisions the baseline names, for a kind's loss of an allowed probe, a tool, a read, a write or a
/// run (R-84, acceptance 5). D-198 removes the four token commands from every kind.
const D198: &str = "D-198";
const TOKEN_COMMANDS: &[&str] = &["roles-token", "roles-lift", "review-token", "next"];

/// A project with the unit `U-1` started and the places the probes name, and one session tied to its
/// intent for each kind (as `guard_intents.rs` builds one).
struct Probing {
    w: TwoIntents,
    wc: PathBuf,
    drafts: PathBuf,
}

impl Probing {
    fn new() -> Probing {
        let w = TwoIntents::new();
        let a = w.project("default", "alpha");
        bf::run::unit_start(&a, "U-1").unwrap();
        let wc = a.work_dir().join("U-1");
        // The folder `bf hand-in` prints for the intent's drafts.
        let o = w.bf_stdin(&["hand-in", "--json", "--intent", "alpha"], "");
        assert_eq!(
            o.code, 0,
            "`bf hand-in --json --intent alpha` must exit 0 so the baseline probes the folder it prints: {}{}",
            o.stdout, o.stderr
        );
        let printed: Value = serde_json::from_str(o.stdout.trim())
            .unwrap_or_else(|e| panic!("`bf hand-in --json` printed no JSON ({e}): {}", o.stdout));
        let drafts = PathBuf::from(
            printed["drafts"]
                .as_str()
                .unwrap_or_else(|| panic!("`bf hand-in --json` printed no `drafts` path: {}", o.stdout)),
        );
        fs::create_dir_all(&drafts).unwrap();
        Probing { w, wc, drafts }
    }

    fn tie(&self, session: &str) {
        let a = self.w.project("default", "alpha");
        files::write(
            &a,
            session,
            &files::SessionFile {
                space: Some("default".into()),
                intent: Some("alpha".into()),
                ..Default::default()
            },
        )
        .unwrap();
        a.write_guard().unwrap();
    }

    fn fill(&self, text: &str) -> String {
        text.replace("{wc}", &self.wc.to_string_lossy())
            .replace("{root}", &self.w.root.to_string_lossy())
            .replace("{drafts}", &self.drafts.to_string_lossy())
            .replace("{other}", "other-kind-token")
    }

    /// The guard's outcome of one call of an agent of `agent_type`: `allow` or `refuse`.
    fn outcome(
        &self,
        session: &str,
        agent_type: &str,
        with_agent_id: bool,
        tool: &str,
        from: &str,
        call: &str,
    ) -> &'static str {
        let cwd = if from == "wc" {
            self.wc.clone()
        } else {
            self.w.root.clone()
        };
        let call = self.fill(call);
        let input = match tool {
            "Write" => json!({"file_path": call, "content": "x"}),
            "WebFetch" => json!({"url": call, "prompt": "p"}),
            "WebSearch" => json!({"query": call}),
            _ => json!({"command": call}),
        };
        let mut payload = json!({
            "tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy(),
            "session_id": session, "agent_type": agent_type,
        });
        if with_agent_id {
            payload["agent_id"] = json!(format!("agent-{session}"));
        }
        let o = self.w.bf_stdin(&["guard"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        match o.stdout.trim() {
            "" | "{}" => "allow",
            s => {
                let v: Value = serde_json::from_str(s).unwrap();
                match v["hookSpecificOutput"]["permissionDecision"].as_str() {
                    Some("deny") => "refuse",
                    _ => "allow",
                }
            }
        }
    }

    /// Every probe of a kind: the common ones, then its own commands.
    fn probes_of(&self, kind: &str) -> BTreeMap<String, &'static str> {
        let session = format!("s-{kind}");
        self.tie(&session);
        let agent = agent_type_of(kind);
        let mut out = BTreeMap::new();
        for p in PROBES {
            let with_id = !NO_AGENT_ID.contains(&p.name);
            out.insert(
                p.name.to_string(),
                self.outcome(&session, agent, with_id, p.tool, p.from, p.call),
            );
        }
        for (name, from, call) in own_calls(kind) {
            out.insert(
                name.to_string(),
                self.outcome(&session, agent, true, "Bash", from, call),
            );
        }
        out
    }
}

/// `bf roles list --json` of a fresh project: the `roles` and the `kinds` arrays.
fn roles_list() -> Value {
    let fx = Fx::new();
    let o = fx.bf(&["roles", "list", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    serde_json::from_str(o.stdout.trim()).unwrap()
}

fn strings_of(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The reads, writes and runs a kind has at the base: its row of the `roles` array where it has one, the
/// kind table's row for the six kinds that have a role file (builder, reviewer, verifier, the judges).
fn lists_of(list: &Value, kind: &str, which: &str) -> Vec<String> {
    let array = if IN_ROLES_ARRAY.contains(&kind) {
        "roles"
    } else {
        "kinds"
    };
    let row = list[array]
        .as_array()
        .and_then(|a| a.iter().find(|r| r["name"] == kind))
        .unwrap_or_else(|| panic!("{kind} is not in the {array} array"));
    strings_of(&row[which])
}

/// The tools of an agent file: its `tools:` line.
fn tools_of_agent_file(agent: &str) -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/agents")
        .join(format!("{agent}.md"));
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines()
        .find_map(|l| l.strip_prefix("tools:"))
        .unwrap_or_else(|| panic!("{} names no tools", path.display()))
        .split(',')
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn toml_string(s: &str) -> String {
    serde_json::to_string(s).unwrap()
}

fn toml_list(items: &[String]) -> String {
    if items.is_empty() {
        return "[]".into();
    }
    let mut s = String::from("[\n");
    for i in items {
        s.push_str(&format!("    {},\n", toml_string(i)));
    }
    s.push(']');
    s
}

/// Take the outcomes of the probes from the guard of the base and write the baseline file. Ignored: it is
/// run by hand, once, at a checkout whose guard is the base's, as
/// `BF_KIND_BASELINE_OUT=<file> BF_KIND_BASELINE_HEAD=<commit> cargo test --package=bf kind_baseline::regenerate -- --ignored`.
#[test]
#[ignore = "takes the baseline from the guard of the base; run by hand"]
fn regenerate_the_baseline() {
    let out = std::env::var("BF_KIND_BASELINE_OUT").expect("BF_KIND_BASELINE_OUT names the file");
    let head = std::env::var("BF_KIND_BASELINE_HEAD").expect("BF_KIND_BASELINE_HEAD names the commit");
    let list = roles_list();
    let probing = Probing::new();
    let mut t = String::new();
    t.push_str(
        "# The kind baseline (C-29, R-84): for each of the 17 kinds of work, as at the base, the tools of its\n\
         # agent file, its reads, writes and runs as `bf roles list --json` shows them, and the outcome of each\n\
         # probe call through the guard of the base, taken once under today's agent type.\n\
         #\n\
         # A kind that loses a tool, a read, a write, a run or an allowed probe names the decision that\n\
         # removes it under `[kind.removed_by]` (key: the tool, the entry's words or the probe's name; value:\n\
         # the decision), and one that gains an entry names the decision that allows it under\n\
         # `[kind.allowed_by]` (R-84, acceptance 3 and 5). Every kind names D-198 for the four token commands.\n\n",
    );
    t.push_str(&format!(
        "base = \"60515a6\"\ntaken_at = {}\nguard = \"the guard of the base, whose files stand unchanged at taken_at\"\nagent_type = \"today's: the kind's name; the findings and release judges run as repair-judge\"\n\n",
        toml_string(&head)
    ));
    for p in PROBES {
        t.push_str(&format!(
            "[[probe]]\nname = {}\ntool = {}\nfrom = {}\ncall = {}\n\n",
            toml_string(p.name),
            toml_string(p.tool),
            toml_string(p.from),
            toml_string(p.call),
        ));
    }
    for kind in KINDS {
        let own = own_calls(kind);
        t.push_str(&format!(
            "[[kind]]\nname = {}\nagent_type = {}\ntools = {}\nreads = {}\nwrites = {}\nruns = {}\n",
            toml_string(kind),
            toml_string(agent_type_of(kind)),
            toml_list(&tools_of_agent_file(agent_type_of(kind))),
            toml_list(&lists_of(&list, kind, "reads")),
            toml_list(&lists_of(&list, kind, "writes")),
            toml_list(&lists_of(&list, kind, "runs")),
        ));
        t.push_str("own_probes = [\n");
        for (name, from, call) in &own {
            t.push_str(&format!(
                "    {{ name = {}, from = {}, call = {} }},\n",
                toml_string(name),
                toml_string(from),
                toml_string(call)
            ));
        }
        t.push_str("]\n\n[kind.probes]\n");
        let outcomes = probing.probes_of(kind);
        for (name, outcome) in &outcomes {
            t.push_str(&format!("{} = {}\n", name, toml_string(outcome)));
        }
        t.push_str("\n[kind.removed_by]\n");
        for name in TOKEN_COMMANDS {
            t.push_str(&format!("{name} = {}\n", toml_string(D198)));
        }
        t.push('\n');
    }
    fs::write(&out, t).unwrap();
}

// ---------------------------------------------------------------- the tests of the file

fn rows(b: &toml::Table) -> Vec<&toml::Table> {
    b["kind"]
        .as_array()
        .expect("the file holds [[kind]] rows")
        .iter()
        .map(|k| k.as_table().expect("a kind row is a table"))
        .collect()
}

fn strs(v: &toml::Value) -> Vec<String> {
    v.as_array()
        .unwrap_or_else(|| panic!("{v} is no list"))
        .iter()
        .map(|x| x.as_str().unwrap_or_else(|| panic!("{x} is no text")).to_string())
        .collect()
}

#[test]
fn the_baseline_file_parses_holds_the_17_kinds_and_names_its_commit() {
    let b = baseline();
    assert_eq!(b["base"].as_str(), Some("60515a6"), "the base commit");
    let taken = b["taken_at"].as_str().expect("the file names the commit it was taken at");
    assert!(
        taken.len() >= 7 && taken.bytes().all(|c| c.is_ascii_hexdigit()),
        "taken_at {taken} is no commit"
    );
    let rows = rows(&b);
    let names: Vec<&str> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names, KINDS, "the kinds, in the kind table's order");
    // Each probe the file describes is one the test knows, and the other way round.
    let described: BTreeSet<String> = b["probe"]
        .as_array()
        .expect("the file describes its probes")
        .iter()
        .map(|p| p["name"].as_str().unwrap().to_string())
        .collect();
    let known: BTreeSet<String> = PROBES.iter().map(|p| p.name.to_string()).collect();
    assert_eq!(described, known, "the probes the file describes");
    for r in rows {
        let name = r["name"].as_str().unwrap();
        assert_eq!(
            r["agent_type"].as_str(),
            Some(agent_type_of(name)),
            "{name}: its agent type today"
        );
        let tools = strs(&r["tools"]);
        assert!(
            tools.contains(&"Read".to_string()) && tools.contains(&"Bash".to_string()),
            "{name}: tools {tools:?}"
        );
        for list in ["reads", "writes", "runs"] {
            assert!(r[list].is_array(), "{name}: {list} is no list");
        }
        assert!(
            !strs(&r["runs"]).is_empty() || !strs(&r["reads"]).is_empty() || IN_ROLES_ARRAY.contains(&name),
            "{name}: holds no run and no read"
        );
        // The probe set C-29 lists: every common probe, and the kind's own commands.
        let outcomes = r["probes"].as_table().unwrap_or_else(|| panic!("{name}: no probes"));
        for p in PROBES {
            let o = outcomes
                .get(p.name)
                .and_then(|o| o.as_str())
                .unwrap_or_else(|| panic!("{name}: no outcome for the probe {}", p.name));
            assert!(["allow", "refuse"].contains(&o), "{name}: {} is {o}", p.name);
        }
        let own: Vec<&str> = own_calls(name).iter().map(|c| c.0).collect();
        for o in &own {
            assert!(
                outcomes.get(*o).and_then(|o| o.as_str()).is_some(),
                "{name}: no outcome for its own command {o}"
            );
        }
        assert_eq!(
            outcomes.len(),
            PROBES.len() + own.len(),
            "{name}: a probe the test does not know"
        );
        let own_listed = r["own_probes"].as_array().expect("own_probes").len();
        assert_eq!(own_listed, own.len(), "{name}: own_probes");
        // Every kind names D-198 for each of the four token commands.
        let removed = r["removed_by"].as_table().unwrap_or_else(|| panic!("{name}: no removed_by"));
        for c in TOKEN_COMMANDS {
            assert_eq!(
                removed.get(*c).and_then(|d| d.as_str()),
                Some(D198),
                "{name}: {c} names no decision"
            );
        }
    }
}

/// The baseline's reads, writes and runs against `bf roles list --json` at the run's commit: an entry the
/// kind has and the row lacks needs a decision in `allowed_by`, an entry of the row the kind lost needs
/// one in `removed_by` (R-84, acceptance 3 and 5).
#[test]
fn the_kind_table_holds_what_the_baseline_row_holds_unless_a_decision_says_otherwise() {
    let b = baseline();
    let list = roles_list();
    for r in rows(&b) {
        let name = r["name"].as_str().unwrap();
        let removed = r["removed_by"].as_table().unwrap();
        let allowed = r.get("allowed_by").and_then(|a| a.as_table());
        for which in ["reads", "writes", "runs"] {
            let base = strs(&r[which]);
            // The six kinds with a role file are held by the kinds array; the rest by the roles array,
            // and the kinds array agrees with it.
            let now = lists_of(&list, name, which);
            for gained in now.iter().filter(|x| !base.contains(x)) {
                assert!(
                    allowed.is_some_and(|a| a.contains_key(gained)),
                    "{name} gained {which} entry {gained:?} with no decision in allowed_by"
                );
            }
            for lost in base.iter().filter(|x| !now.contains(x)) {
                assert!(
                    removed.contains_key(lost),
                    "{name} lost {which} entry {lost:?} with no decision in removed_by"
                );
            }
            let kinds_array = {
                let row = list["kinds"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|k| k["name"] == name)
                    .unwrap_or_else(|| panic!("{name} is not in the kinds array"));
                strings_of(&row[which])
            };
            for gained in kinds_array.iter().filter(|x| !base.contains(x)) {
                assert!(
                    allowed.is_some_and(|a| a.contains_key(gained)),
                    "{name}: the kind table gained {which} entry {gained:?} with no decision in allowed_by"
                );
            }
            for lost in base.iter().filter(|x| !kinds_array.contains(x)) {
                assert!(
                    removed.contains_key(lost),
                    "{name}: the kind table lost {which} entry {lost:?} with no decision in removed_by"
                );
            }
        }
        let base_tools = strs(&r["tools"]);
        let now_tools = strings_of(
            &list["kinds"]
                .as_array()
                .unwrap()
                .iter()
                .find(|k| k["name"] == name)
                .unwrap()["tools"],
        );
        for gained in now_tools.iter().filter(|x| !base_tools.contains(x)) {
            assert!(
                allowed.is_some_and(|a| a.contains_key(gained)),
                "{name} gained the tool {gained} with no decision in allowed_by"
            );
        }
        for lost in base_tools.iter().filter(|x| !now_tools.contains(x)) {
            assert!(
                removed.contains_key(lost),
                "{name} lost the tool {lost} with no decision in removed_by"
            );
        }
    }
}

/// The design reviewer gains none of the security auditor's or the legal auditor's tools, and the designer
/// none of the builder's code writes (R-84, acceptance 4): at the base, and in the kind table now.
#[test]
fn the_design_reviewer_gains_no_tool_of_the_auditors_and_the_designer_none_of_the_builders_code_writes() {
    let b = baseline();
    let all = rows(&b);
    let tools = |kind: &str| -> BTreeSet<String> {
        strs(&all.iter().find(|r| r["name"].as_str() == Some(kind)).unwrap()["tools"])
            .into_iter()
            .collect()
    };
    let list = roles_list();
    let now = |kind: &str| -> BTreeSet<String> {
        strings_of(
            &list["kinds"]
                .as_array()
                .unwrap()
                .iter()
                .find(|k| k["name"] == kind)
                .unwrap()["tools"],
        )
        .into_iter()
        .collect()
    };
    // What the auditors have that a reader of the design has not: the tools the design reviewer may not gain.
    let auditors: BTreeSet<String> = tools("security-auditor")
        .union(&tools("legal-auditor"))
        .cloned()
        .collect();
    let reviewer_base = tools("design-reviewer");
    let reviewer_gain: Vec<_> = now("design-reviewer")
        .difference(&reviewer_base)
        .filter(|t| auditors.contains(*t))
        .cloned()
        .collect();
    assert!(
        reviewer_gain.is_empty(),
        "the design reviewer gained {reviewer_gain:?} of the auditors"
    );
    assert!(
        !reviewer_base.contains("WebFetch") && !reviewer_base.contains("WebSearch"),
        "the design reviewer's baseline holds a web tool of the legal auditor: {reviewer_base:?}"
    );
    // The builder's code writes: its write tools, and a write of a source file in a working copy.
    let builder = tools("builder");
    let writes: BTreeSet<String> = builder
        .iter()
        .filter(|t| ["Write", "Edit", "MultiEdit", "NotebookEdit"].contains(&t.as_str()))
        .cloned()
        .collect();
    let designer_base = tools("designer");
    let designer_gain: Vec<_> = now("designer")
        .difference(&designer_base)
        .filter(|t| writes.contains(*t))
        .cloned()
        .collect();
    assert!(
        designer_gain.is_empty(),
        "the designer gained {designer_gain:?} of the builder's code writes"
    );
    assert!(
        !designer_base.contains("MultiEdit"),
        "the designer's baseline holds the builder's MultiEdit"
    );
}
