//! One journey across three clones and a bare remote: a lasting machine with the key file, a cloud machine that
//! has the key in its environment and may lose its disk at any time, and a clone without the key.

use crate::common;
use bf::flow::decide::{decide, Standing};
use bf::flowcmd::gather::{gather_any, Want};
use bf::key::VARIABLE;
use bf::statecache::Cx;
use bf::store::Project;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

const LASTING: &str = "0b6f1c3e-1111-4222-8333-1234567890ab";
const CLOUD: &str = "0b6f1c3e-4444-4555-8666-1234567890ab";
const READER: &str = "0b6f1c3e-7777-4888-8999-1234567890ab";
const DESIGN: &str = "# Design\n\napprove: rule\n\n- N-1 | promise | It works in a second.\n";
const POLICY: &str = "# Policy\n\nAsk before a release.\n";
const STRICTER: &str = "# Policy\n\nAsk before a release, and never release on a Friday.\n";
const JUDGE: Option<(&str, &str)> = Some(("judge-1", "judge"));
const VERIFIER: Option<(&str, &str)> = Some(("verifier-1", "verifier"));

struct Net {
    fx: Fx,
    tmp: tempfile::TempDir,
}

/// One clone with a state folder of its own, the key when it comes from the environment, and its session.
struct Machine<'a> {
    fx: &'a Fx,
    root: PathBuf,
    state: PathBuf,
    key: Option<String>,
    session: &'static str,
}

fn ok(o: Out) -> Out {
    assert_eq!(o.code, 0, "{}", o.all());
    o
}

impl Net {
    fn lasting(&self) -> Machine<'_> {
        Machine {
            fx: &self.fx,
            root: self.fx.root.clone(),
            state: self.fx.state_base.clone(),
            key: None,
            session: LASTING,
        }
    }
    /// A new clone with no state folder.
    fn clone_of_remote(
        &self,
        name: &str,
        key: Option<String>,
        session: &'static str,
    ) -> Machine<'_> {
        git(self.tmp.path(), &["clone", "-q", "bare.git", name]);
        Machine {
            fx: &self.fx,
            root: fs::canonicalize(self.tmp.path().join(name)).unwrap(),
            state: self.tmp.path().join(format!("{name}-state")),
            key,
            session,
        }
    }
    fn cloud(&self, name: &str) -> Machine<'_> {
        self.clone_of_remote(name, self.fx.project().read_key(), CLOUD)
    }
    fn tip(&self) -> String {
        git(&self.tmp.path().join("bare.git"), &["rev-parse", "main"])
            .trim()
            .to_string()
    }
}

impl Machine<'_> {
    fn run(&self, args: &[&str], stdin: &str) -> Out {
        fs::create_dir_all(&self.state).unwrap();
        let state = self.state.to_string_lossy().to_string();
        let mut env = vec![
            ("BF_STATE_HOME", state.as_str()),
            ("BF_SESSION", self.session),
        ];
        if let Some(key) = &self.key {
            env.push((VARIABLE, key));
        }
        self.fx.bf_env(&self.root, args, stdin, &env)
    }
    fn must(&self, args: &[&str]) -> Out {
        let mut all = args.to_vec();
        if args[0] != "sync" {
            all.extend(["--space", "default", "--intent", "first"]);
        }
        ok(self.run(&all, ""))
    }
    /// A command that the guard saw first, as the harness runs it.
    fn seen(&self, agent: Option<(&str, &str)>, args: &[&str], stdin: &str) -> Out {
        let mut call = json!({"tool_name": "Bash", "session_id": self.session, "cwd": self.root,
            "tool_input": {"command": format!("bf {}", args.join(" "))}});
        if let Some((id, kind)) = agent {
            call["agent_id"] = json!(id);
            call["agent_type"] = json!(kind);
        }
        let said = ok(self.run(&["guard"], &call.to_string()));
        assert!(!said.stdout.contains("\"deny\""), "{}", said.all());
        ok(self.run(args, stdin))
    }
    fn hook(&self, event: &str) -> Value {
        let payload = json!({"session_id": self.session, "cwd": self.root});
        let o = ok(self.run(&["hook", event], &payload.to_string()));
        serde_json::from_str(&o.stdout).unwrap_or(Value::Null)
    }
    /// The end of a turn that nothing holds: a machine that syncs there has done so.
    fn turn_ends(&self) -> Value {
        let said = self.hook("stop");
        assert!(said["decision"].is_null(), "{said}");
        said
    }
    fn human(&self, words: &str) {
        let payload = json!({"session_id": self.session, "cwd": self.root,
            "hook_event_name": "UserPromptSubmit", "prompt": words});
        ok(self.run(&["human-turn"], &payload.to_string()));
    }
    fn project(&self) -> Project {
        let mut p = Project::discover_in(&self.root, "default", "first").unwrap();
        p.state_base = Some(self.state.clone());
        p.reload_policy().unwrap();
        p
    }
    fn standing(&self) -> Standing {
        let p = self.project();
        let g = gather_any(&mut Cx::new(&p), Want::default()).unwrap();
        decide(&g.input())
    }
    fn head(&self) -> String {
        git(&self.root, &["rev-parse", "HEAD"]).trim().to_string()
    }
    fn policy(&self) -> String {
        fs::read_to_string(self.root.join("factory/policy.md")).unwrap()
    }
    fn gate(&self, name: &str, kind: &str) {
        self.must(&["gate", "open", name, "--kind", kind]);
        self.must(&[
            "page",
            "set",
            &format!("gate-{name}"),
            "https://example.com/x",
        ]);
    }
    fn approve(&self, gate: &str) {
        self.human(&format!("Yes, I approve the {gate}."));
        let quote = format!("I approve the {gate}");
        self.must(&["gate", "approve", gate, "--quote", &quote]);
    }
    /// The session takes up the intent on the human's words, with the command that does it.
    fn take_up_the_intent(&self) {
        self.human("Work on the intent first.");
        let quote = "Work on the intent first";
        let o = self.seen(None, &["intent", "use", "first", "--quote", quote], "");
        assert!(
            o.stdout.contains("This session now works on first"),
            "{}",
            o.all()
        );
        assert!(o.stdout.contains("space: none"), "it was tied before: {}", o.all());
    }
    fn tool_call(&self) -> String {
        let call = json!({"tool_name": "Read", "session_id": self.session, "cwd": self.root,
            "tool_input": {"file_path": "README.md"}});
        ok(self.run(&["guard"], &call.to_string())).stdout
    }
    fn write(&self, rel: &str, text: &str) {
        fs::write(self.root.join(rel), text).unwrap();
    }
}

/// The lasting machine after its first turn and its design gate, synced with a bare repository. The
/// helper that runs a command ties the session to the intent before its first message.
fn net() -> Net {
    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    let bare = tmp.path().join("bare.git");
    fx.write_judge_and_policy();
    // The history that the fixture is copied with holds the log of an earlier fixture.
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    git(
        &fx.root,
        &["remote", "add", "origin", bare.to_str().unwrap()],
    );
    let n = Net { fx, tmp };
    let p = n.fx.project();
    fs::create_dir_all(p.records_dir()).unwrap();
    fs::write(p.records_dir().join("design.md"), DESIGN).unwrap();
    n.fx.commit_all("the project");
    let a = n.lasting();
    a.hook("prompt");
    a.turn_ends();
    a.gate("plan", "design");
    a.approve("plan");
    git(&a.root, &["push", "-q", "-u", "origin", "main"]);
    a.must(&["sync"]);
    n
}

trait Setup {
    fn write_judge_and_policy(&self);
}

impl Setup for Fx {
    fn write_judge_and_policy(&self) {
        let agents = self.root.join(".claude/agents");
        fs::create_dir_all(&agents).unwrap();
        let judge =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md");
        fs::copy(judge, agents.join("judge.md")).unwrap();
        fs::write(self.root.join("factory/policy.md"), POLICY).unwrap();
    }
}

#[test]
fn three_clones_and_a_bare_remote() {
    let n = net();
    let a = n.lasting();

    // 1. The lasting machine starts a verification and syncs.
    let start = a.seen(None, &["verify", "start", "--json"], "").json();
    let token = start["token"].as_str().unwrap().to_string();
    registered(&a.project(), "works", &["true"]);
    a.must(&["sync"]);

    // 2. A cloud machine with an empty state folder rebuilds it, and records the verification with the token.
    let b = n.cloud("cloud-1");
    let started = b.hook("start").to_string();
    assert!(started.contains("made again from the log"), "{started}");
    b.take_up_the_intent();
    assert!(!b.project().key_path().exists(), "no key file is written");
    b.hook("prompt");
    b.seen(
        VERIFIER,
        &["verify", "run", "--token", &token, "works"],
        "",
    );
    let results = n.tmp.path().join("results.md");
    fs::write(&results, "- N-1 | pass | It works.\n  steps: Opened it.\n").unwrap();
    let file = results.to_string_lossy().to_string();
    let record = [
        "verify", "record", "--token", &token, "--file", &file, "--json",
    ];
    let done = b.seen(VERIFIER, &record, "").json();
    assert_eq!(done["passing"], true, "{done}");

    // Meanwhile the lasting machine writes lines too, and sends them first.
    a.must(&[
        "decision",
        "add",
        "--note",
        "--what",
        "Named the page.",
        "--why",
        "It had none.",
    ]);
    a.human("How far are you?");
    a.must(&["next"]);
    a.must(&["sync"]);

    // The end of the cloud turn syncs, which joins the two logs, and the final gate opens there.
    // Claude is told once that its lines got new numbers, and the sync is done by then.
    let joined = b.hook("stop");
    assert!(
        joined["reason"].as_str().unwrap().contains("new numbers"),
        "{joined}"
    );
    assert_eq!(b.head(), n.tip(), "the turn end pushed");
    b.must(&["log", "--verify"]);
    // The gate opens only on a passing verification that counts in the joined log.
    b.gate("done", "final");
    b.turn_ends();
    let log = "main:factory/log/events.jsonl";
    let at_remote = git(&n.tmp.path().join("bare.git"), &["show", log]);
    let opened = |l: &str| l.contains("\"gate.opened\"") && l.contains("\"done\"");
    assert!(at_remote.lines().any(opened), "the turn end carried the gate");

    // 3. The cloud machine loses its disk, is cloned again and goes on.
    fs::remove_dir_all(&b.root).unwrap();
    fs::remove_dir_all(&b.state).unwrap();
    let again = n.cloud("cloud-2");
    again.hook("start");
    again.hook("prompt");
    // The gate was opened in the checkout that is gone. The new clone holds the same files, so the human's yes
    // counts here without a second page.
    again.approve("done");
    again.turn_ends();
    assert_eq!(again.head(), n.tip());
    a.must(&["sync"]);
    assert!(a.standing().final_approved, "the approval travelled");
    a.must(&["log", "--verify"]);

    // 4. A clone without the key edits the policy, and the text goes back at the end of its turn.
    let c = n.clone_of_remote("reader", None, READER);
    c.hook("start");
    c.hook("prompt");
    c.write("factory/policy.md", "# Policy\n\nRelease freely.\n");
    let said = c.hook("stop");
    assert_eq!(c.policy(), POLICY, "{said}");
    assert!(
        said["reason"].as_str().unwrap().contains("hand-back"),
        "{said}"
    );
    c.must(&["sync"]);
    a.must(&["sync"]);
    let list = a.must(&["decision", "list", "--json"]).json();
    let open = list["open"].as_array().unwrap();
    let row = open
        .iter()
        .find(|r| r["id"].as_str().unwrap().starts_with("from-"))
        .unwrap_or_else(|| panic!("no proposal in {list}"));
    assert!(
        row["what"].as_str().unwrap().contains("not sealed"),
        "{row}"
    );
    assert_eq!(row["was"], POLICY);

    // 5. The human asks for a stricter rule in a recorded message. The judge finds it asked, it travels, and the
    // session on the third clone gets the line.
    let words = "From now on never release on a Friday.";
    a.hook("prompt");
    a.human(words);
    a.write("factory/policy.md", STRICTER);
    let ask = [
        "verdict",
        "ask",
        "--json",
        "--rule",
        "factory/policy.md",
        "--quote",
        "never release on a Friday",
    ];
    let asked = a.seen(None, &ask, "").json();
    let token = asked["token"].as_str().unwrap().to_string();
    let give = ["verdict", "give", "--token", &token, "--file", "-"];
    a.seen(
        JUDGE,
        &give,
        "- factory/policy.md | asked | The words ask for it.",
    );
    a.turn_ends();
    assert_eq!(a.policy(), STRICTER);
    a.must(&["sync"]);
    assert!(!c.tool_call().contains("The rules changed"));
    c.must(&["sync"]);
    assert_eq!(c.policy(), STRICTER);
    let heard = c.tool_call();
    assert!(
        heard.contains("The rules changed: factory/policy.md."),
        "{heard}"
    );
}
