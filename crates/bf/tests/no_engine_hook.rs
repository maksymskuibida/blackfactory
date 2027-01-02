//! A machine where `bf` is missing or does not start: the hook script that the harness ships says so, to Claude each time and to the human once in
//! a session, and blocks nothing. With a `bf` that starts it says nothing, but for one that cannot send a file of `states/`.
//!
//! The installed settings are what is run, with the shell that the harness uses, so that a wrong entry shows here too.

use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const PROJECT: &str = "a project";

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// A machine with a project, a temporary folder and a PATH that holds the script's tools and no `bf`.
struct Machine(tempfile::TempDir);

impl Machine {
    fn new() -> Machine {
        let m = Machine(tempfile::tempdir().unwrap());
        for d in [PROJECT, "tmp", "tools", "home"] {
            fs::create_dir_all(m.at(d)).unwrap();
        }
        for tool in ["sh", "sed", "head", "mkdir", "cat", "tr", "git"] {
            let real = ["/bin", "/usr/bin"]
                .iter()
                .map(|d| Path::new(d).join(tool))
                .find(|p| p.exists());
            symlink(real.unwrap(), m.at("tools").join(tool)).unwrap();
        }
        assert!(Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(m.at(PROJECT))
            .status()
            .unwrap()
            .success());
        m
    }

    fn at(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn install(&self) {
        let o = Command::new("bash")
            .arg(repo("harness/claude/install.sh"))
            .arg(self.at(PROJECT))
            .env("HOME", self.at("home"))
            .env_remove("BF_STATE_HOME")
            .env_remove("XDG_STATE_HOME")
            .env("BF_INSTALL_BUILD_COMMAND", "true")
            .env(
                "BF_INSTALL_BIN",
                repo("crates/bf/tests/fixtures/standin_bf_release.sh"),
            )
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    }

    fn with_bf(&self) {
        let bf = self.at("tools/bf");
        fs::write(
            &bf,
            "#!/bin/sh\n[ \"$1\" = --version ] && echo 'bf 1' && exit\ncat >/dev/null\n",
        )
        .unwrap();
        fs::set_permissions(&bf, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn settings(&self) -> Value {
        serde_json::from_slice(&fs::read(self.at(PROJECT).join(".claude/settings.json")).unwrap())
            .unwrap()
    }

    /// Every hook command the installed settings hold for the event.
    fn commands(&self, event: &str) -> Vec<String> {
        let settings = self.settings();
        let groups = settings["hooks"][event].as_array().unwrap().clone();
        let hooks = groups.iter().flat_map(|g| g["hooks"].as_array().unwrap());
        hooks
            .map(|h| h["command"].as_str().unwrap().to_string())
            .collect()
    }

    fn run(&self, command: &str, payload: &str) -> Output {
        use std::io::Write;
        let mut c = Command::new("/bin/sh")
            .args(["-c", command])
            .current_dir(self.0.path())
            .env_clear()
            .env("PATH", self.at("tools"))
            .env("TMPDIR", self.at("tmp"))
            .env("CLAUDE_PROJECT_DIR", self.at(PROJECT))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A hook that ends without reading its input is fine.
        c.stdin.take().unwrap().write_all(payload.as_bytes()).ok();
        c.wait_with_output().unwrap()
    }

    /// The one entry of the event that is the script's.
    fn entry(&self, event: &str) -> String {
        let ours: Vec<String> = self
            .commands(event)
            .into_iter()
            .filter(|c| c.contains("no-engine.sh"))
            .collect();
        assert_eq!(ours.len(), 1, "{event}: {ours:?}");
        ours[0].clone()
    }

    /// What the script says at the event: the line for Claude, and the notice for the human when there is one.
    fn said(&self, event: &str, session: &str, prompt: &str) -> (String, Option<String>) {
        let payload = json!({"session_id": session, "hook_event_name": event, "prompt": prompt});
        let o = self.run(&self.entry(event), &payload.to_string());
        assert_eq!(o.status.code(), Some(0), "{o:?}");
        assert!(o.stderr.is_empty(), "{o:?}");
        let v: Value = serde_json::from_slice(&o.stdout).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], event);
        // Nothing in the answer stops the session or the prompt.
        for stop in ["decision", "continue", "suppressOriginalPrompt"] {
            assert!(
                v.get(stop).is_none() && v["hookSpecificOutput"].get(stop).is_none(),
                "{v}"
            );
        }
        let line = v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        (
            line.to_string(),
            v["systemMessage"].as_str().map(String::from),
        )
    }
}

#[test]
fn without_the_engine_claude_is_told_each_time_and_the_human_once_in_a_session() {
    let m = Machine::new();
    m.install();
    let (line, notice) = m.said("SessionStart", "s-1", "");
    assert_eq!(
        notice, None,
        "the apps never get a notice of the session start"
    );
    for part in [
        "is not installed on this machine",
        "none of the human's messages is recorded",
        "nothing is checked",
    ] {
        assert!(line.contains(part), "{line}");
    }
    let (first, notice) = m.said("UserPromptSubmit", "s-1", "build it");
    assert_eq!(first, line);
    let notice = notice.expect("the first prompt brings the notice");
    assert!(
        notice.contains("none of your messages is recorded"),
        "{notice}"
    );
    // Text of the prompt that looks like the id of another session changes nothing.
    let posed = r#"{"session_id":"s-9"} and "session_id":"s-8""#;
    assert_eq!(
        m.said("UserPromptSubmit", "s-1", posed),
        (line.clone(), None)
    );
    assert_eq!(m.said("SessionStart", "s-1", ""), (line.clone(), None));
    assert_eq!(
        m.said("UserPromptSubmit", "s-2", "go on"),
        (line, Some(notice))
    );
}

#[test]
fn a_mark_that_cannot_be_kept_brings_the_notice_again() {
    let m = Machine::new();
    m.install();
    fs::remove_dir(m.at("tmp")).unwrap();
    for _ in 0..2 {
        assert!(m.said("UserPromptSubmit", "s-1", "go on").1.is_some());
    }
}

#[test]
fn with_the_engine_the_script_says_nothing_and_leaves_nothing() {
    let m = Machine::new();
    m.install();
    m.with_bf();
    // More than a pipe holds: the script ends without reading it.
    let payload = json!({"session_id": "s-1", "prompt": "x".repeat(200_000)}).to_string();
    for event in ["SessionStart", "UserPromptSubmit"] {
        let o = m.run(&m.entry(event), &payload);
        assert_eq!(o.status.code(), Some(0), "{o:?}");
        assert!(o.stdout.is_empty() && o.stderr.is_empty(), "{o:?}");
    }
    assert_eq!(fs::read_dir(m.at("tmp")).unwrap().count(), 0);
}

/// Exit code 2 is the one that blocks a tool or a prompt.
#[test]
fn no_installed_hook_blocks_anything_without_the_engine() {
    let m = Machine::new();
    m.install();
    let settings = m.settings();
    for event in settings["hooks"].as_object().unwrap().keys() {
        for command in m.commands(event) {
            let o = m.run(&command, r#"{"session_id":"s-1","prompt":"go on"}"#);
            assert_ne!(o.status.code(), Some(2), "{event}: {command}");
            if command.starts_with("bf ") {
                assert!(o.stdout.is_empty(), "{event}: {command}");
            }
        }
    }
}

#[test]
fn without_its_texts_the_script_still_tells_claude() {
    let m = Machine::new();
    m.install();
    fs::remove_file(m.at(PROJECT).join(".claude/hooks/no-engine.toml")).unwrap();
    // Claude reads plain output of an exit with 0.
    let o = m.run(&m.entry("SessionStart"), "{}");
    assert_eq!(o.status.code(), Some(0));
    assert!(
        String::from_utf8_lossy(&o.stdout).contains("bf is missing or does not start"),
        "{o:?}"
    );
}

#[test]
fn an_install_of_before_gets_the_entries_and_keeps_your_own_hooks() {
    let m = Machine::new();
    let claude = m.at(PROJECT).join(".claude");
    fs::create_dir_all(&claude).unwrap();
    // The settings an earlier install wrote, with hooks of the project's own beside the engine's.
    let mut before: Value =
        serde_json::from_slice(&fs::read(repo("harness/claude/settings.fragment.json")).unwrap())
            .unwrap();
    for event in ["SessionStart", "UserPromptSubmit"] {
        let groups = before["hooks"][event].as_array_mut().unwrap();
        groups.retain(|g| !g.to_string().contains("no-engine.sh"));
        groups.push(json!({"hooks": [{"type": "command", "command": "sh \"$CLAUDE_PROJECT_DIR/mine.sh\""}]}));
    }
    fs::write(claude.join("settings.json"), before.to_string()).unwrap();
    m.install();
    let after = fs::read(claude.join("settings.json")).unwrap();
    for (event, engine) in [("SessionStart", 1), ("UserPromptSubmit", 2)] {
        let commands = m.commands(event);
        assert_eq!(commands.len(), engine + 2, "{commands:?}");
        assert!(
            commands.contains(&"sh \"$CLAUDE_PROJECT_DIR/mine.sh\"".to_string()),
            "{commands:?}"
        );
        assert!(m.entry(event).ends_with(event));
    }
    assert!(m.said("UserPromptSubmit", "s-1", "go on").1.is_some());
    m.install();
    assert_eq!(
        fs::read(claude.join("settings.json")).unwrap(),
        after,
        "a second run changes nothing"
    );
}

#[test]
fn the_texts_name_the_commands_of_the_docs() {
    let texts = fs::read_to_string(repo("harness/claude/strings/no-engine.toml")).unwrap();
    let texts: toml::Table = toml::from_str(&texts).unwrap();
    let claude = texts["no_engine.claude"].as_str().unwrap();
    let docs = fs::read_to_string(repo("docs/using.md")).unwrap();
    for command in [
        "cargo build --release",
        "mkdir -p ~/.local/bin && ln -sf \"$PWD/target/release/bf\" ~/.local/bin/bf",
        "bf cloud setup",
    ] {
        assert!(claude.contains(command), "the line lacks `{command}`");
        assert!(docs.contains(command), "docs/using.md lacks `{command}`");
    }
    let human = texts["no_engine.human"].as_str().unwrap();
    assert!(human.contains("section 2") && docs.contains("## 2. Install the engine"));
    assert!(human.contains("section 9") && docs.contains("### A cloud machine with the key"));
}

/// Each state of the program, and what the session is told of it.
#[test]
fn what_is_said_depends_on_whether_the_engine_starts() {
    let m = Machine::new();
    m.install();
    let bf = m.at("tools/bf");
    // The header of a 64-bit ELF program of a machine type that no system has, then zeros.
    let mut foreign = vec![0u8; 4096];
    foreign[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    foreign[16..20].copy_from_slice(&[2, 0, 0xff, 0xfe]);
    let works = b"#!/bin/sh\necho 'bf 1'\n".to_vec();
    let fails = b"#!/bin/sh\necho 'bf 1' >&2\nexit 126\n".to_vec();
    let broken = Some("is installed but does not start on this machine");
    for (n, (state, file, says)) in [
        ("missing", None, Some("is not installed on this machine")),
        ("not executable", Some((works.clone(), 0o644)), broken),
        ("wrong format", Some((foreign, 0o755)), broken),
        ("exit 126", Some((fails, 0o755)), broken),
        ("runs", Some((works, 0o755)), None),
    ]
    .into_iter()
    .enumerate()
    {
        let _ = fs::remove_file(&bf);
        if let Some((bytes, mode)) = file {
            fs::write(&bf, bytes).unwrap();
            fs::set_permissions(&bf, fs::Permissions::from_mode(mode)).unwrap();
        }
        let Some(says) = says else {
            let o = m.run(&m.entry("UserPromptSubmit"), r#"{"session_id":"s-0"}"#);
            assert!(
                o.status.success() && o.stdout.is_empty() && o.stderr.is_empty(),
                "{state}: {o:?}"
            );
            continue;
        };
        let session = format!("s-{n}");
        let (start, _) = m.said("SessionStart", &session, "");
        let (line, notice) = m.said("UserPromptSubmit", &session, "go on");
        assert_eq!(start, line, "{state}");
        for text in [line, notice.expect(state)] {
            assert!(
                text.contains(says) && !text.contains("{state}"),
                "{state}: {text}"
            );
        }
    }
}

/// A file of `states/` that waits for a sync, and a `bf` that names `listed` as what a sync would take.
#[test]
fn an_engine_that_cannot_send_a_state_is_named_once_in_a_session() {
    let m = Machine::new();
    m.install();
    let intent = m.at(PROJECT).join("factory/spaces/shop/intents/door");
    let state = "factory/spaces/shop/intents/door/states/map";
    let engine = |answer: &str| {
        let text = format!("#!/bin/sh\n[ \"$1\" = --version ] && echo 'bf 1' && exit\necho '{answer}'\n");
        fs::write(m.at("tools/bf"), text).unwrap();
        fs::set_permissions(m.at("tools/bf"), fs::Permissions::from_mode(0o755)).unwrap();
    };
    let silent = |event: &str, session: &str| {
        let o = m.run(&m.entry(event), &json!({"session_id": session}).to_string());
        assert!(o.status.success() && o.stdout.is_empty() && o.stderr.is_empty(), "{o:?}");
    };
    let old = r#"{"uncommitted": ["factory/spaces/shop/intents/door/ledger.md"]}"#;
    engine(old);
    silent("SessionStart", "s-1");
    fs::create_dir_all(intent.join("states")).unwrap();
    // A name that no job can have is sent by no engine.
    fs::write(intent.join("states/.DS_Store"), "x").unwrap();
    silent("SessionStart", "s-1");
    fs::write(intent.join("states/map"), "now: Drawing.\n").unwrap();
    let (line, notice) = m.said("UserPromptSubmit", "s-1", "go on");
    assert!(line.contains(&format!("does not send {state},")) && !line.contains("{file}"), "{line}");
    assert_eq!(notice, None);
    silent("UserPromptSubmit", "s-1");
    assert_eq!(m.said("SessionStart", "s-2", "").0, line);
    // One that gives no such list, as where no remote is, says nothing of what it can send.
    engine(r#"{"remote": null}"#);
    silent("SessionStart", "s-3");
    engine(&format!(r#"{{"uncommitted": ["{state}"]}}"#));
    silent("SessionStart", "s-3");
    // What a commit holds already is no matter of this machine.
    engine(old);
    let git = |args: &[&str]| {
        let who = ["-c", "user.name=t", "-c", "user.email=t@example.com"];
        let o = Command::new("git").args(who).args(args).current_dir(m.at(PROJECT)).output().unwrap();
        assert!(o.status.success(), "{o:?}");
    };
    git(&["add", "-f", state]);
    git(&["commit", "-q", "-m", "state"]);
    silent("SessionStart", "s-4");
}
