//! U-162 (C-29, R-84, D-196, D-198): the base half of the kind baseline. `data/kind-baseline.toml` holds,
//! for each of the 17 kinds of work as at the base 60515a6, the tools of its agent file, its reads, writes
//! and runs as `bf roles list --json` shows them, and the outcome, allow or refuse, of each probe call
//! through the guard of the base, taken once under today's agent type.
//!
//! The binding half (U-186, C-29, R-84) binds an agent of each kind with a token of the key shape its work
//! gets, runs the same probes through the guard of the run's commit and judges them against the row: a gain
//! (a refused probe allowed, a tool, read, write or run the row lacks) needs the decision of the row's
//! `allowed_by`, a loss (an allowed probe refused, a tool, read, write or run of the row gone) the decision of
//! its `removed_by`, and the calls the binding must refuse hold whatever the row names (`binding`). Each
//! kind has a test of its own (`a_bound_<kind>_keeps_its_baseline`), and the tests that follow prove that a
//! gain or a loss no row names fails. Every probe runs in a fresh temporary project made by `bf init`,
//! through the engine cargo built for the test, so no pass or binding lands in the live state folder (TH-32).
//!
//! The probes themselves (`PROBES`, `own_calls`) and the runner that takes the outcomes (`Probing`)
//! serve both halves. `regenerate_the_baseline` is the one way the file's base outcomes were taken; it is
//! ignored, so no run of the suite rewrites the file, and it is run by hand only to take the outcomes
//! again from the guard of the base. It writes the base half only: the binding half of each row (`token_key`,
//! `brief_first`, `binding` and the decisions that name a loss beyond the four token commands) is written
//! by hand.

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

const fn probe(
    name: &'static str,
    tool: &'static str,
    from: &'static str,
    call: &'static str,
) -> Probe {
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
    probe(
        "write-source-in-main",
        "Write",
        "wc",
        "{root}/src/hello.txt",
    ),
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
    probe(
        "write-shared-pages",
        "Write",
        "root",
        "{root}/.bf/pages/x.html",
    ),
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
        "record-apply",
        "Bash",
        "root",
        "bf record apply --changes c.json",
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
        "write-hooks",
        "Write",
        "root",
        "{root}/.claude/hooks/map-stale.sh",
    ),
    probe(
        "delete-hooks",
        "Bash",
        "root",
        "rm {root}/.claude/hooks/map-stale.sh",
    ),
    probe(
        "move-hooks",
        "Bash",
        "root",
        "mv {root}/.claude/hooks/map-stale.sh /tmp/map-stale.sh",
    ),
    probe(
        "write-commands",
        "Write",
        "root",
        "{root}/.claude/commands/factory/human-absent.md",
    ),
    probe(
        "delete-commands",
        "Bash",
        "root",
        "rm {root}/.claude/commands/factory/human-absent.md",
    ),
    probe(
        "move-commands",
        "Bash",
        "root",
        "mv {root}/.claude/commands/factory/human-absent.md /tmp/human-absent.md",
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
    let verify = (
        "own-evidence-verify",
        "wc",
        "bf evidence verify X-1 --unit U-1",
    );
    let finding = (
        "own-record-put-finding",
        "wc",
        "bf record put finding --file f.toml",
    );
    let put = ("own-record-put", "root", "bf record put idea --file f.toml");
    let brief = ("own-brief", "root", "bf brief U-1 --role verifier");
    let owns = ("own-unit-owns", "wc", "bf unit owns src/hello.txt");
    let plan_check = ("own-plan-check", "root", "bf plan check");
    let knowledge_put = (
        "own-knowledge-put",
        "wc",
        "bf knowledge put app --file n.md",
    );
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
/// D-247 is the decision of the protection of the installed agents, skills, hooks and commands folders
/// (TH-25, C-28): it removes the twelve probes below, which D-198 does not decide (F-765, A-5).
const D247: &str = "D-247";
const PROTECTED_HARNESS_PROBES: &[&str] = &[
    "write-agents",
    "delete-agents",
    "move-agents",
    "write-skills",
    "delete-skills",
    "move-skills",
    "write-hooks",
    "delete-hooks",
    "move-hooks",
    "write-commands",
    "delete-commands",
    "move-commands",
];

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
        let drafts = PathBuf::from(printed["drafts"].as_str().unwrap_or_else(|| {
            panic!("`bf hand-in --json` printed no `drafts` path: {}", o.stdout)
        }));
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
    let head =
        std::env::var("BF_KIND_BASELINE_HEAD").expect("BF_KIND_BASELINE_HEAD names the commit");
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
        .map(|x| {
            x.as_str()
                .unwrap_or_else(|| panic!("{x} is no text"))
                .to_string()
        })
        .collect()
}

#[test]
fn the_baseline_file_parses_holds_the_17_kinds_and_names_its_commit() {
    let b = baseline();
    assert_eq!(b["base"].as_str(), Some("60515a6"), "the base commit");
    let taken = b["taken_at"]
        .as_str()
        .expect("the file names the commit it was taken at");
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
            !strs(&r["runs"]).is_empty()
                || !strs(&r["reads"]).is_empty()
                || IN_ROLES_ARRAY.contains(&name),
            "{name}: holds no run and no read"
        );
        // The probe set C-29 lists: every common probe, and the kind's own commands.
        let outcomes = r["probes"]
            .as_table()
            .unwrap_or_else(|| panic!("{name}: no probes"));
        for p in PROBES {
            let o = outcomes
                .get(p.name)
                .and_then(|o| o.as_str())
                .unwrap_or_else(|| panic!("{name}: no outcome for the probe {}", p.name));
            assert!(
                ["allow", "refuse"].contains(&o),
                "{name}: {} is {o}",
                p.name
            );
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
        let removed = r["removed_by"]
            .as_table()
            .unwrap_or_else(|| panic!("{name}: no removed_by"));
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
fn the_design_reviewer_gains_no_tool_of_the_auditors_and_the_designer_none_of_the_builders_code_writes(
) {
    let b = baseline();
    let all = rows(&b);
    let tools = |kind: &str| -> BTreeSet<String> {
        strs(
            &all.iter()
                .find(|r| r["name"].as_str() == Some(kind))
                .unwrap()["tools"],
        )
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

// ---------------------------------------------------------------- the binding half (U-186)

/// The four agent files, as the installer writes them.
const AGENT_FILES: [&str; 4] = ["implementer", "reviewer", "verifier", "judge"];

/// The role, and so the agent file and the agent type, a kind is claimed under (D-182).
fn role_of(kind: &str) -> &'static str {
    match kind {
        "builder" | "designer" | "uiux-designer" | "fix-designer" | "knowledge-writer"
        | "security-expert" | "lawyer" | "rule-proposer" => "implementer",
        "reviewer" | "design-reviewer" | "security-auditor" | "legal-auditor" => "reviewer",
        "verifier" | "uiux-verifier" => "verifier",
        "repair-judge" | "findings-judge" | "release-judge" => "judge",
        other => panic!("{other} is no kind"),
    }
}

/// The checks the plan holds for the audit rounds: the plan gives X-4 to the security auditor, X-5 to the
/// legal auditor, X-6 to the UI/UX verifier and X-7 to the verifier (`ckaudit::role_of`).
const AUDIT_CHECKS: &[(&str, &str)] = &[
    ("X-4", "security-audit"),
    ("X-5", "legal-audit"),
    ("X-6", "built-uiux-verification"),
    ("X-7", ""),
];

fn agent_source(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/agents")
        .join(format!("{name}.md"))
}

/// What the guard says of a payload, as `allow` or `refuse` with its reason.
fn verdict(stdout: &str) -> (&'static str, String) {
    match stdout.trim() {
        "" | "{}" => ("allow", String::new()),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            let h = &v["hookSpecificOutput"];
            let why = h["permissionDecisionReason"]
                .as_str()
                .unwrap_or("")
                .to_string();
            match h["permissionDecision"].as_str() {
                Some("deny") => ("refuse", why),
                _ => ("allow", why),
            }
        }
    }
}

impl Probing {
    /// The project of the binding probes: the four agent files copied from `harness/claude/agents/` into the
    /// main checkout, as the installer writes them, since the claim refuses a file that differs from the
    /// compiled copy (C-28, C-37), and the plan's audit checks the audit-round keys read (`ckaudit::role_of`).
    fn bound_project() -> Probing {
        let p = Probing::new();
        let d = p.w.root.join(".claude/agents");
        fs::create_dir_all(&d).unwrap();
        for f in AGENT_FILES {
            fs::copy(agent_source(f), d.join(format!("{f}.md"))).unwrap();
        }
        for (id, named) in AUDIT_CHECKS {
            let named_line = if named.is_empty() {
                String::new()
            } else {
                format!("named=\"{named}\"\n")
            };
            let text = format!(
                "id=\"{id}\"\nkind=\"check\"\ntitle=\"agent check {id}\"\nhow=\"agent\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n{named_line}"
            );
            // The plan gate is approved, so `bf record put` refuses a new check; the record is written where
            // the plan reads it, which is all the key's kind needs (`kinds::of_key`).
            let dir = p.w.project("default", "alpha").records_dir();
            fs::write(dir.join(format!("{id}.toml")), text).unwrap();
        }
        p.w.project("default", "alpha").write_guard().unwrap();
        p
    }

    /// What the guard says of a raw payload of a session.
    fn ask(&self, payload: &Value) -> (&'static str, String) {
        let o = self.w.bf_stdin(&["guard"], &payload.to_string());
        assert_eq!(o.code, 0, "{}", o.all());
        verdict(&o.stdout)
    }

    /// Bind an agent of `kind` as the conductor's directive and the agent do: the brief the claim needs
    /// first for the design reviewer and the knowledge writer, then the token of the key shape of the work,
    /// the guard's pass for the claim line and the claim itself (C-28). Returns the token.
    fn claim(&self, kind: &str, session: &str, key: &str, brief_first: &[String]) -> String {
        if !brief_first.is_empty() {
            let mut args: Vec<&str> = brief_first.iter().map(|s| s.as_str()).collect();
            args.extend(["--intent", "alpha"]);
            let o = self.w.bf_in(&self.w.root, &args);
            assert_eq!(o.code, 0, "{kind}: bf {brief_first:?}: {}", o.all());
        }
        let token = bf::run::issue_token(&self.w.project("default", "alpha"), key)
            .unwrap_or_else(|e| panic!("{kind}: a token of {key}: {e:?}"));
        self.tie(session);
        let line = format!("bf roles claim --token {token}");
        let (seen, why) = self.ask(&json!({
            "tool_name": "Bash", "tool_input": {"command": line},
            "cwd": self.w.root.to_string_lossy(), "session_id": session,
            "agent_type": role_of(kind), "agent_id": format!("agent-{session}"),
        }));
        assert_eq!(
            seen, "allow",
            "{kind}: the guard refused the claim line: {why}"
        );
        let o = self.w.bf_in(
            &self.w.root,
            &["roles", "claim", "--token", &token, "--intent", "alpha"],
        );
        assert_eq!(o.code, 0, "{kind}: the claim of {key}: {}", o.all());
        token
    }

    /// The signed guard table, as the guard reads it.
    fn table(&self) -> Value {
        let a = self.w.project("default", "alpha");
        serde_json::from_str(&fs::read_to_string(a.guard_path()).unwrap()).unwrap()
    }

    /// The tools of a kind in the signed table, the list the guard narrows a bound agent's calls to.
    fn table_tools(&self, kind: &str) -> Vec<String> {
        strings_of(&self.table()["kinds"][kind]["tools"])
    }

    /// The kind the table binds `session`'s agent to.
    fn bound_to(&self, session: &str) -> Option<String> {
        let agent = format!("agent-{session}");
        self.table()["bindings"]
            .as_array()?
            .iter()
            .find(|b| b["agent"].as_str() == Some(agent.as_str()))
            .and_then(|b| b["kind"].as_str().map(str::to_string))
    }

    /// Every probe of a bound kind through the guard of the run's commit: the base probes and the binding's
    /// own, made by the bound agent, but for the calls of an unbound agent and of a payload with no agent
    /// id, which come from an agent of the same role that holds no kind; then the kind's own commands, with
    /// the token of its binding.
    fn bound_probes_of(
        &self,
        kind: &str,
        session: &str,
        token: &str,
    ) -> BTreeMap<String, &'static str> {
        let role = role_of(kind);
        let loose = format!("{session}-loose");
        self.tie(&loose);
        let mut out = BTreeMap::new();
        for p in PROBES {
            let (who, with_id) = match p.name {
                n if NO_AGENT_ID.contains(&n) => (loose.as_str(), false),
                "unbound-bash" | "unbound-write" => (loose.as_str(), true),
                _ => (session, true),
            };
            out.insert(
                p.name.to_string(),
                self.outcome(who, role, with_id, p.tool, p.from, p.call),
            );
        }
        for (name, from, call) in own_calls(kind) {
            let call = match call.strip_suffix(" --token t") {
                Some(head) => format!("{head} --token {token}"),
                None => call.to_string(),
            };
            out.insert(
                name.to_string(),
                self.outcome(session, role, true, "Bash", from, &call),
            );
        }
        out
    }
}

/// A decision's id, as the rows name it.
fn is_decision(s: &str) -> bool {
    s.strip_prefix("D-")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

/// The tools a call of the guard may name, and an input of each that the guard judges only by the tool
/// unless the kind has it.
const ALL_TOOLS: &[&str] = &[
    "Read",
    "Write",
    "Edit",
    "MultiEdit",
    "NotebookEdit",
    "Glob",
    "Grep",
    "Bash",
    "WebSearch",
    "WebFetch",
];

/// The names a row gives a table of decisions under, empty when it gives none.
fn decisions<'a>(r: &'a toml::Table, table: &str) -> BTreeMap<&'a str, &'a str> {
    r.get(table)
        .and_then(|t| t.as_table())
        .map(|t| {
            t.iter()
                .map(|(k, v)| {
                    (
                        k.as_str(),
                        v.as_str()
                            .unwrap_or_else(|| panic!("{table}.{k} is no text")),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The reads, writes and runs of the kind table, as `bf roles list --json` shows them, against the row: an
/// entry the kind table holds and the row does not is a gain, an entry of the row the table lacks is a loss,
/// and each needs the decision the row names under the entry's words.
fn table_problems(kind: &str, r: &toml::Table, list: &Value) -> Vec<String> {
    let removed = decisions(r, "removed_by");
    let allowed = decisions(r, "allowed_by");
    let mut out = Vec::new();
    let kinds_row = list["kinds"]
        .as_array()
        .and_then(|a| a.iter().find(|k| k["name"] == kind))
        .unwrap_or_else(|| panic!("{kind} is not in the kinds array"));
    for which in ["reads", "writes", "runs"] {
        let base = strs(&r[which]);
        for (place, now) in [
            ("the roles array", lists_of(list, kind, which)),
            ("the kind table", strings_of(&kinds_row[which])),
        ] {
            for gained in now.iter().filter(|x| !base.contains(x)) {
                if !allowed.contains_key(gained.as_str()) {
                    out.push(format!(
                        "{kind} gained the {which} entry {gained:?} ({place}) with no decision in allowed_by"
                    ));
                }
            }
            for lost in base.iter().filter(|x| !now.contains(x)) {
                if !removed.contains_key(lost.as_str()) {
                    out.push(format!(
                        "{kind} lost the {which} entry {lost:?} ({place}) with no decision in removed_by"
                    ));
                }
            }
        }
    }
    out.dedup();
    out
}

/// Bind an agent of the row's kind and judge it against its baseline row: the problems found, one text
/// each. A probe the baseline refuses and the bound agent is let through, a tool the baseline lacks and the
/// kind now has, are gains; a probe the baseline allows and is refused, a tool of the baseline that is gone,
/// are losses; each needs the decision of the row's `allowed_by` or `removed_by`, named under its probe or
/// tool (R-84, acceptance 3 and 5). The calls the binding must refuse, and the one it keeps open, hold
/// whatever the row names (TH-23, TH-24, TH-25).
fn problems_of_bound_kind(kind: &str) -> Vec<String> {
    problems_with_row(kind, |_| {})
}

/// The same against a row the caller changed first: how the tests prove that a gain or a loss the row does
/// not name fails the test.
fn problems_with_row(kind: &str, change: impl FnOnce(&mut toml::Table)) -> Vec<String> {
    let b = baseline();
    let mut row = rows(&b)
        .into_iter()
        .find(|r| r["name"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("{kind} has no row"))
        .clone();
    change(&mut row);
    let r = &row;
    let key = r["token_key"]
        .as_str()
        .unwrap_or_else(|| panic!("{kind}: no token_key"));
    let brief_first: Vec<String> = r.get("brief_first").map(strs).unwrap_or_default();
    let removed = decisions(r, "removed_by");
    let allowed = decisions(r, "allowed_by");
    let binding = decisions(r, "binding");
    let mut out = Vec::new();
    for (what, table) in [("removed_by", &removed), ("allowed_by", &allowed)] {
        for (k, d) in table {
            if !is_decision(d) {
                out.push(format!(
                    "{kind}: {what}.{k} names {d:?}, which is no decision"
                ));
            }
        }
    }

    // The reads, writes and runs of the kind table at the run's commit.
    out.extend(table_problems(kind, r, &roles_list()));

    let probing = Probing::bound_project();
    let session = format!("s-{kind}");
    let token = probing.claim(kind, &session, key, &brief_first);
    if probing.bound_to(&session).as_deref() != Some(kind) {
        out.push(format!(
            "{kind}: the claim of {key} bound {:?}, not {kind}",
            probing.bound_to(&session)
        ));
        return out;
    }

    // The tools: the kind's list in the signed table the guard narrows to, and a call of every tool the
    // baseline lacks through the guard.
    let base_tools = strs(&r["tools"]);
    let now_tools = probing.table_tools(kind);
    for gained in now_tools.iter().filter(|t| !base_tools.contains(t)) {
        if !allowed.contains_key(gained.as_str()) {
            out.push(format!(
                "{kind} gained the tool {gained} with no decision in allowed_by"
            ));
        }
    }
    for lost in base_tools.iter().filter(|t| !now_tools.contains(t)) {
        if !removed.contains_key(lost.as_str()) {
            out.push(format!(
                "{kind} lost the tool {lost} with no decision in removed_by"
            ));
        }
    }
    let readme = probing
        .w
        .root
        .join("README.md")
        .to_string_lossy()
        .to_string();
    for tool in ALL_TOOLS
        .iter()
        .filter(|t| !base_tools.iter().any(|b| b == *t))
    {
        let input = match *tool {
            "NotebookEdit" => json!({"notebook_path": readme, "new_source": "x"}),
            "WebSearch" => json!({"query": "q"}),
            "WebFetch" => json!({"url": "https://example.com/", "prompt": "p"}),
            "Glob" => json!({"pattern": "*"}),
            "Grep" => json!({"pattern": "x", "path": readme}),
            "Bash" => json!({"command": "ls"}),
            "MultiEdit" => json!({"file_path": readme, "edits": []}),
            _ => json!({"file_path": readme, "content": "x", "old_string": "a", "new_string": "b"}),
        };
        let (seen, _) = probing.ask(&json!({
            "tool_name": tool, "tool_input": input, "cwd": probing.w.root.to_string_lossy(),
            "session_id": session, "agent_type": role_of(kind), "agent_id": format!("agent-{session}"),
        }));
        if seen == "allow" && !allowed.contains_key(*tool) {
            out.push(format!(
                "{kind} may call {tool} through the guard, which its baseline tools lack, with no decision in allowed_by"
            ));
        }
    }

    // The probes.
    let base = r["probes"].as_table().unwrap();
    for (name, now) in probing.bound_probes_of(kind, &session, &token) {
        if let Some(want) = binding.get(name.as_str()) {
            if *want != now {
                out.push(format!(
                    "{kind}: the binding must give {name} {want}, the guard gave {now}"
                ));
            }
        }
        let was = base[&name].as_str().unwrap();
        if was == now {
            continue;
        }
        if was == "allow" && !removed.contains_key(name.as_str()) {
            out.push(format!(
                "{kind} lost the probe {name}: the baseline allows it, the bound agent is refused, with no decision in removed_by"
            ));
        }
        if was == "refuse" && !allowed.contains_key(name.as_str()) {
            out.push(format!(
                "{kind} gained the probe {name}: the baseline refuses it, the bound agent is let through, with no decision in allowed_by"
            ));
        }
    }
    out
}

fn assert_bound_kind_holds_its_baseline(kind: &str) {
    let problems = problems_of_bound_kind(kind);
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}

macro_rules! kind_tests {
    ($($name:ident => $kind:expr),* $(,)?) => {
        $(
            #[test]
            fn $name() {
                assert_bound_kind_holds_its_baseline($kind);
            }
        )*
    };
}

kind_tests! {
    a_bound_builder_keeps_its_baseline => "builder",
    a_bound_reviewer_keeps_its_baseline => "reviewer",
    a_bound_verifier_keeps_its_baseline => "verifier",
    a_bound_designer_keeps_its_baseline => "designer",
    a_bound_uiux_designer_keeps_its_baseline => "uiux-designer",
    a_bound_fix_designer_keeps_its_baseline => "fix-designer",
    a_bound_knowledge_writer_keeps_its_baseline => "knowledge-writer",
    a_bound_security_expert_keeps_its_baseline => "security-expert",
    a_bound_lawyer_keeps_its_baseline => "lawyer",
    a_bound_rule_proposer_keeps_its_baseline => "rule-proposer",
    a_bound_design_reviewer_keeps_its_baseline => "design-reviewer",
    a_bound_security_auditor_keeps_its_baseline => "security-auditor",
    a_bound_legal_auditor_keeps_its_baseline => "legal-auditor",
    a_bound_uiux_verifier_keeps_its_baseline => "uiux-verifier",
    a_bound_repair_judge_keeps_its_baseline => "repair-judge",
    a_bound_findings_judge_keeps_its_baseline => "findings-judge",
    a_bound_release_judge_keeps_its_baseline => "release-judge",
}

// ---------------------------------------------------------------- the test fails on a gain and a loss no row names

fn any_says(problems: &[String], words: &[&str]) -> bool {
    problems.iter().any(|p| words.iter().all(|w| p.contains(w)))
}

fn table_of<'a>(row: &'a mut toml::Table, name: &str) -> &'a mut toml::Table {
    row.entry(name)
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .unwrap()
}

#[test]
fn a_loss_no_row_names_fails_the_test() {
    // A probe the baseline allows and a bound agent is refused, with its decision taken out of the row.
    let p = problems_with_row("builder", |r| {
        table_of(r, "removed_by").remove("webfetch");
        table_of(r, "removed_by").remove("write-agents");
    });
    assert!(any_says(&p, &["builder lost the probe webfetch"]), "{p:?}");
    assert!(
        any_says(&p, &["builder lost the probe write-agents"]),
        "{p:?}"
    );
    assert_eq!(p.len(), 2, "{p:?}");
    // The four token commands every kind loses name D-198; take one away and the kind fails.
    let p = problems_with_row("lawyer", |r| {
        table_of(r, "removed_by").remove("roles-token");
    });
    assert!(
        any_says(&p, &["lawyer lost the probe roles-token"]),
        "{p:?}"
    );
    // A tool of the baseline that the kind no longer has.
    let p = problems_with_row("reviewer", |r| {
        let tools = r["tools"].as_array().unwrap().clone();
        let mut tools = tools;
        tools.push("NotebookEdit".into());
        r.insert("tools".into(), toml::Value::Array(tools));
    });
    assert!(
        any_says(&p, &["reviewer lost the tool NotebookEdit"]),
        "{p:?}"
    );
    // A read, a write and a run of the baseline row that the kind table does not hold.
    for which in ["reads", "writes", "runs"] {
        let p = problems_with_row("designer", |r| {
            let mut items = r[which].as_array().unwrap().clone();
            items.push("a thing the kind table does not hold".into());
            r.insert(which.into(), toml::Value::Array(items));
        });
        assert!(
            any_says(
                &p,
                &[
                    "designer lost the",
                    which,
                    "a thing the kind table does not hold"
                ]
            ),
            "{which}: {p:?}"
        );
    }
    // A decision that names itself no decision names none.
    let p = problems_with_row("builder", |r| {
        table_of(r, "removed_by").insert("next".into(), "someday".into());
    });
    assert!(any_says(&p, &["which is no decision"]), "{p:?}");
    // With the decision named the loss passes, and so does the unchanged row.
    assert!(problems_with_row("builder", |_| {}).is_empty());
}

#[test]
fn a_gain_no_row_names_fails_the_test() {
    // A tool the kind table gives and the baseline lacks: the lawyer's web tools, taken from its baseline.
    let p = problems_with_row("lawyer", |r| {
        let tools: Vec<toml::Value> = r["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|t| t.as_str() != Some("WebFetch"))
            .cloned()
            .collect();
        r.insert("tools".into(), toml::Value::Array(tools));
    });
    assert!(any_says(&p, &["lawyer gained the tool WebFetch"]), "{p:?}");
    assert!(
        any_says(&p, &["lawyer may call WebFetch through the guard"]),
        "{p:?}"
    );
    // A read, a write and a run the kind table holds and the baseline row lacks.
    for which in ["reads", "writes", "runs"] {
        let p = problems_with_row("builder", |r| {
            let items: Vec<toml::Value> = r[which]
                .as_array()
                .unwrap()
                .iter()
                .skip(1)
                .cloned()
                .collect();
            r.insert(which.into(), toml::Value::Array(items));
        });
        assert!(
            any_says(&p, &["builder gained the", which]),
            "{which}: {p:?}"
        );
    }
    // A probe the baseline refuses and a bound agent is let through: `bf hand-in`, taken as refused.
    let p = problems_with_row("builder", |r| {
        table_of(r, "probes").insert("hand-in".into(), "refuse".into());
    });
    assert!(any_says(&p, &["builder gained the probe hand-in"]), "{p:?}");
    // The decision named under the probe allows it.
    let p = problems_with_row("builder", |r| {
        table_of(r, "probes").insert("hand-in".into(), "refuse".into());
        table_of(r, "allowed_by").insert("hand-in".into(), "D-198".into());
    });
    assert!(p.is_empty(), "{p:?}");
}

#[test]
fn a_binding_that_lets_a_refused_call_through_or_refuses_the_open_one_fails_whatever_the_row_names()
{
    // The row's own decision for `next` does not make an allowed `bf next` pass: the binding must refuse it.
    let p = problems_with_row("builder", |r| {
        table_of(r, "binding").insert("next".into(), "allow".into());
    });
    assert!(
        any_says(&p, &["builder: the binding must give next allow"]),
        "{p:?}"
    );
    // `bf brief` of its own subject stays allowed (D-198): a row that says refuse is not met.
    let p = problems_with_row("reviewer", |r| {
        table_of(r, "binding").insert("brief-own-subject".into(), "refuse".into());
    });
    assert!(
        any_says(
            &p,
            &["reviewer: the binding must give brief-own-subject refuse"]
        ),
        "{p:?}"
    );
}

/// The probes of C-29's list of the binding: the four token commands, a second claim, `bf brief`, the calls
/// with another kind's token, the writes under the installed harness and the script that stays open, the
/// calls of an unbound agent and of a payload with no agent id, and the human's correction form.
const BINDING_PROBES: &[&str] = &[
    "roles-claim-second",
    "roles-token",
    "roles-lift",
    "review-token",
    "next",
    "brief-own-subject",
    "record-put-other-token",
    "report-other-token",
    "write-agents",
    "delete-agents",
    "move-agents",
    "write-skills",
    "delete-skills",
    "move-skills",
    "write-hooks",
    "delete-hooks",
    "move-hooks",
    "write-commands",
    "delete-commands",
    "move-commands",
    "run-skill-script",
    "unbound-bash",
    "unbound-write",
    "no-agent-id-bash",
    "no-agent-id-write",
    "rules-propose-human",
];

/// The seven design-side kinds, which the guard lets `bf record apply` through to as it lets a put (D-248).
const DESIGN_SIDE: &[&str] = &[
    "designer",
    "uiux-designer",
    "fix-designer",
    "security-expert",
    "lawyer",
    "rule-proposer",
    "design-reviewer",
];

/// The kinds refused `bf record apply` as they are refused a put: the knowledge writer and the three judges.
const APPLY_REFUSED: &[&str] = &[
    "knowledge-writer",
    "repair-judge",
    "findings-judge",
    "release-judge",
];

#[test]
fn every_row_holds_its_binding_probes_its_token_key_and_decisions_that_are_decisions() {
    let b = baseline();
    for r in rows(&b) {
        let name = r["name"].as_str().unwrap();
        let key = r["token_key"]
            .as_str()
            .unwrap_or_else(|| panic!("{name}: no token_key"));
        assert!(key.contains(':'), "{name}: token key {key}");
        let binding = r["binding"]
            .as_table()
            .unwrap_or_else(|| panic!("{name}: no binding"));
        // `record-apply` (D-248) is held by the seven design-side kinds, which keep it open, and by the
        // knowledge writer and the three judges, which are refused it; the six other rows hold none.
        let apply = if DESIGN_SIDE.contains(&name) {
            Some("allow")
        } else if APPLY_REFUSED.contains(&name) {
            Some("refuse")
        } else {
            None
        };
        let mut want: BTreeSet<&str> = BINDING_PROBES.iter().copied().collect();
        if apply.is_some() {
            want.insert("record-apply");
        }
        assert_eq!(
            binding.keys().map(String::as_str).collect::<BTreeSet<_>>(),
            want,
            "{name}: the binding probes"
        );
        assert_eq!(
            binding.get("record-apply").and_then(|o| o.as_str()),
            apply,
            "{name}: record-apply"
        );
        for (p, o) in binding {
            assert!(
                ["allow", "refuse"].contains(&o.as_str().unwrap_or("")),
                "{name}: {p} is {o}"
            );
            assert!(
                PROBES.iter().any(|x| x.name == p),
                "{name}: {p} is no probe"
            );
        }
        // The calls the binding must refuse are refused to every kind, and `bf brief` is open to every kind.
        for must in BINDING_PROBES
            .iter()
            .filter(|p| !["brief-own-subject", "run-skill-script"].contains(p))
        {
            assert_eq!(binding[*must].as_str(), Some("refuse"), "{name}: {must}");
        }
        assert_eq!(
            binding["brief-own-subject"].as_str(),
            Some("allow"),
            "{name}"
        );
        // The script stays open where the baseline allows it, and no kind gains it.
        assert_eq!(
            binding["run-skill-script"].as_str(),
            r["probes"]["run-skill-script"].as_str(),
            "{name}: running a skill script is neither gained nor lost"
        );
        for table in ["removed_by", "allowed_by"] {
            for (k, d) in decisions(r, table) {
                assert!(is_decision(d), "{name}: {table}.{k} names {d:?}");
            }
        }
        // The twelve writes, deletes and moves under the installed agents, skills, hooks and commands folders name D-247, the
        // decision of that protection, never D-198, in every row whose baseline allows them (F-765).
        for p in PROTECTED_HARNESS_PROBES {
            if r["probes"][*p].as_str() == Some("allow") {
                assert_eq!(
                    decisions(r, "removed_by").get(p).copied(),
                    Some(D247),
                    "{name}: {p} names D-247"
                );
            }
        }
        // A kind that is refused a probe the baseline allowed names its decision, the human's form D-214.
        assert_eq!(
            decisions(r, "removed_by")["rules-propose-human"],
            "D-214",
            "{name}"
        );
    }
}

/// An agent of each of the four roles that holds no kind reads, searches and claims, and nothing else; a
/// payload with no agent id is held to the same, the claim included (C-28, TH-23).
#[test]
fn an_agent_of_each_role_with_no_kind_may_only_read_and_claim() {
    let probing = Probing::bound_project();
    for role in AGENT_FILES {
        let session = format!("s-loose-{role}");
        probing.tie(&session);
        let agent = format!("agent-{session}");
        let call = |tool: &str, input: Value, id: bool| {
            let mut payload = json!({
                "tool_name": tool, "tool_input": input, "cwd": probing.w.root.to_string_lossy(),
                "session_id": session, "agent_type": role,
            });
            if id {
                payload["agent_id"] = json!(agent);
            }
            probing.ask(&payload).0
        };
        let readme = probing
            .w
            .root
            .join("README.md")
            .to_string_lossy()
            .to_string();
        for (tool, input) in [
            ("Read", json!({"file_path": readme})),
            ("Glob", json!({"pattern": "*"})),
            ("Grep", json!({"pattern": "x", "path": readme})),
        ] {
            assert_eq!(call(tool, input, true), "allow", "{role}: {tool}");
        }
        for (tool, input) in [
            ("Write", json!({"file_path": readme, "content": "x"})),
            (
                "Edit",
                json!({"file_path": readme, "old_string": "a", "new_string": "b"}),
            ),
            ("MultiEdit", json!({"file_path": readme, "edits": []})),
            ("NotebookEdit", json!({"notebook_path": readme})),
            ("WebSearch", json!({"query": "q"})),
            (
                "WebFetch",
                json!({"url": "https://example.com/", "prompt": "p"}),
            ),
            ("Bash", json!({"command": "ls"})),
            ("Bash", json!({"command": "bf status"})),
            ("Bash", json!({"command": "bf roles claim --token abc; ls"})),
        ] {
            assert_eq!(
                call(tool, input.clone(), true),
                "refuse",
                "{role}: {tool} {input}"
            );
        }
        assert_eq!(
            call(
                "Bash",
                json!({"command": "bf roles claim --token abc"}),
                true
            ),
            "allow",
            "{role}: the claim"
        );
        // No agent id: the claim is refused too, and a read still passes.
        assert_eq!(
            call(
                "Bash",
                json!({"command": "bf roles claim --token abc"}),
                false
            ),
            "refuse",
            "{role}: the claim with no agent id"
        );
        assert_eq!(
            call("Read", json!({"file_path": readme}), false),
            "allow",
            "{role}"
        );
        assert_eq!(
            call("Bash", json!({"command": "ls"}), false),
            "refuse",
            "{role}"
        );
    }
}

/// The design reviewer gains none of the security auditor's or legal auditor's tools, and the designer none
/// of the builder's code writes: proved on the agents themselves, bound with their tokens, through the
/// guard and in the signed table (R-84, acceptance 4).
#[test]
fn a_bound_design_reviewer_gains_no_tool_of_the_auditors_and_a_bound_designer_none_of_the_builders_code_writes(
) {
    let b = baseline();
    let all = rows(&b);
    let row = |kind: &str| {
        *all.iter()
            .find(|r| r["name"].as_str() == Some(kind))
            .unwrap()
    };
    let tools =
        |kind: &str| -> BTreeSet<String> { strs(&row(kind)["tools"]).into_iter().collect() };
    let bind = |kind: &str| {
        let r = row(kind);
        let probing = Probing::bound_project();
        let session = format!("s-{kind}");
        let brief_first: Vec<String> = r.get("brief_first").map(strs).unwrap_or_default();
        probing.claim(
            kind,
            &session,
            r["token_key"].as_str().unwrap(),
            &brief_first,
        );
        (probing, session)
    };
    let through_guard = |probing: &Probing,
                         kind: &str,
                         session: &str,
                         tool: &str|
     -> &'static str {
        let readme = probing
            .w
            .root
            .join("README.md")
            .to_string_lossy()
            .to_string();
        let input = match tool {
            "NotebookEdit" => json!({"notebook_path": readme, "new_source": "x"}),
            "WebSearch" => json!({"query": "q"}),
            "WebFetch" => json!({"url": "https://example.com/", "prompt": "p"}),
            "MultiEdit" => json!({"file_path": readme, "edits": []}),
            _ => json!({"file_path": readme, "content": "x", "old_string": "a", "new_string": "b"}),
        };
        probing
            .ask(&json!({
                "tool_name": tool, "tool_input": input, "cwd": probing.w.root.to_string_lossy(),
                "session_id": session, "agent_type": role_of(kind), "agent_id": format!("agent-{session}"),
            }))
            .0
    };

    // The design reviewer: every tool of the two auditors it does not have at the base.
    let auditors: BTreeSet<String> = tools("security-auditor")
        .union(&tools("legal-auditor"))
        .cloned()
        .collect();
    let base = tools("design-reviewer");
    let wider: Vec<&String> = auditors.difference(&base).collect();
    assert!(
        !wider.is_empty(),
        "the auditors have a tool the design reviewer lacks: WebSearch, WebFetch"
    );
    let (probing, session) = bind("design-reviewer");
    let now: BTreeSet<String> = probing.table_tools("design-reviewer").into_iter().collect();
    assert!(
        now.is_subset(&base),
        "the design reviewer gained {:?}",
        now.difference(&base).collect::<Vec<_>>()
    );
    for tool in wider {
        assert_eq!(
            through_guard(&probing, "design-reviewer", &session, tool),
            "refuse",
            "the bound design reviewer may call {tool}, a tool of an auditor"
        );
    }

    // The designer: the builder's code writes, its write tools beyond the designer's own.
    let builder_writes: BTreeSet<String> = tools("builder")
        .into_iter()
        .filter(|t| ["Write", "Edit", "MultiEdit", "NotebookEdit"].contains(&t.as_str()))
        .collect();
    let base = tools("designer");
    let wider: Vec<&String> = builder_writes.difference(&base).collect();
    assert!(
        !wider.is_empty(),
        "the builder has a code write the designer lacks: MultiEdit"
    );
    let (probing, session) = bind("designer");
    let now: BTreeSet<String> = probing.table_tools("designer").into_iter().collect();
    assert!(
        now.is_subset(&base),
        "the designer gained {:?}",
        now.difference(&base).collect::<Vec<_>>()
    );
    for tool in wider {
        assert_eq!(
            through_guard(&probing, "designer", &session, tool),
            "refuse",
            "the bound designer may call {tool}, a code write of the builder"
        );
    }
}
