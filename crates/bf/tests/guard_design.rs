//! U-97: a designer and a design reviewer design and judge only (D-111, D-113). The guard refuses them
//! cargo, `bf evidence run` and a copy of a repository; their briefs and role files say so.

mod common;
use bf::guard::decide;
use bf::strings::t;
use common::Fx;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

const ROOT: &str = "/nonexistent-root";
const TYPES: &[&str] = &["designer", "design-reviewer", "uiux-designer"];

fn table() -> Value {
    json!({
        "v": 1,
        "root": ROOT,
        "allow": "abstain",
        "protected": [],
        "repos": [{"path": ROOT}, {"path": "/nonexistent-code"}],
        "work_prefix": "/nonexistent-root/.bf/work",
        "deny_commands": [],
    })
}

fn run(agent: Option<&str>, cmd: &str) -> bf::guard::Decision {
    let mut v = json!({"tool_name": "Bash", "tool_input": {"command": cmd},
        "session_id": "s1", "cwd": ROOT});
    if let Some(a) = agent {
        v["agent_type"] = json!(a);
    }
    decide(&v, &table())
}

const REFUSED: &[&str] = &[
    "cargo build",
    "CARGO_ALIAS_X=test cargo x",
    "export CARGO_ALIAS_X=test; cargo x",
    "cargo --config 'alias.x=\"test\"' x",
    "cargo t",
    "cargo b --release",
    "cargo c",
    "cargo r -- x",
    "cargo-nextest nextest run",
    "cargo-clippy clippy",
    "/usr/bin/cargo-nextest nextest run",
    "cargo check --workspace",
    "cargo clippy",
    "cargo test foo",
    "cargo nextest run --package=bf",
    "cargo +stable run -- x",
    "cargo --manifest-path a/Cargo.toml bench",
    "bf evidence run X-1 --unit U-1 -- true",
    "cd /x && cargo test",
    "cp -R /nonexistent-code /tmp/c",
    "cp -r /nonexistent-root/.bf/work/U-1 /tmp/c",
    "cp -a /nonexistent-code /tmp/c",
    "rsync -a /nonexistent-code/ /tmp/c/",
    "ditto /nonexistent-code /tmp/c",
    "tar cf /tmp/c.tar /nonexistent-code",
    "tar -C /nonexistent-code -cf /tmp/c.tar .",
    "git clone /nonexistent-code /tmp/c",
    "git clone -b main /nonexistent-code /tmp/c",
    "git clone --depth 1 /nonexistent-code /tmp/c",
    "git clone file:///nonexistent-code /tmp/c",
    "git clone --revision main /nonexistent-code /tmp/c",
    "git clone /nonexistent-code/.git /tmp/c",
    "cp -R /nonexistent-code/.git /tmp/c",
    "rustup run --install stable cargo test",
    "rustup run stable cargo test",
    "git worktree add /tmp/c",
    "rustup +nightly run stable cargo test",
    "rustup run stable -- cargo test",
    "rustup run -- stable cargo test",
    "rustup run stable --install cargo test",
    "rustup run stable -- cargo nextest run",
    "echo test | xargs cargo",
    "cargo install --path /nonexistent-code",
    "cargo miri test",
    "cargo llvm-cov",
    "git -C /nonexistent-code bundle create /tmp/x.bundle --all",
    "git -C /nonexistent-code archive -o /tmp/x.tar HEAD",
    "zip -r /tmp/c.zip /nonexistent-code",
    // The program form of a subcommand is judged by the same allow list, behind a wrapper too.
    "cargo-llvm-cov llvm-cov",
    "cargo-miri miri test",
    "cargo-tarpaulin",
    "rustup run stable cargo-llvm-cov llvm-cov",
    "env RUSTFLAGS=-g cargo-nextest nextest run",
    // A long option, a shortened one and `--name=value` mean what the short letter means.
    "zip --recurse-patterns /tmp/c.zip '*.rs'",
    "zip --recurse-patt /tmp/c.zip '*.rs'",
    "zip --recurse-paths /tmp/c.zip /nonexistent-code",
    "cp --recursive /nonexistent-code /tmp/c",
    "cp --recur /nonexistent-code /tmp/c",
    "cp --archive /nonexistent-code /tmp/c",
    "cp -r -t /tmp/c /nonexistent-code",
    "cp --target-directory=/tmp/c -R /nonexistent-code",
    "tar --create --file=/tmp/c.tar /nonexistent-code",
    "tar --directory=/nonexistent-code --create -f /tmp/c.tar README.md",
    "cd /tmp && tar --directory=/nonexistent-code -cf /tmp/x.tar .",
    "git clone --branch=main /nonexistent-code /tmp/c",
    // A folder change earlier in the line moves the folder relative paths are read from.
    "cd / && cp -r nonexistent-code /tmp/c",
    "cd / && tar -cf /tmp/c.tar nonexistent-code",
    "cd / && zip -r /tmp/c.zip nonexistent-code",
    "cd / && rsync -a nonexistent-code /tmp/c",
    "cd / && git clone nonexistent-code /tmp/c",
    "pushd / && cp -r nonexistent-code /tmp/c",
    "cd /tmp; cd /nonexistent-code && cp -r . /tmp/c",
    "cd /nonexistent-code && cd /tmp && cd - && tar -cf /tmp/c.tar .",
    "pushd /nonexistent-code && pushd /tmp && popd && zip -r /tmp/c.zip .",
    "D=/nonexistent-code; cd $D && cp -r . /tmp/c",
    "env -C / cp -r nonexistent-code /tmp/c",
    "sh -c 'cd / && cp -r nonexistent-code /tmp/c'",
    "cd /tmp && git --git-dir=/nonexistent-code/.git bundle create /tmp/x.bundle --all",
    "cd /tmp && git --git-dir /nonexistent-code/.git bundle create /tmp/x.bundle --all",
    "cd /tmp && GIT_DIR=/nonexistent-code/.git git bundle create /tmp/x.bundle --all",
    "cd /tmp && git -C /nonexistent-code archive -o /tmp/x.tar HEAD",
    "cd /tmp && export GIT_DIR=/nonexistent-code/.git; git bundle create /tmp/x.bundle --all",
    // A folder change inside `( )` or `$( )` holds only there.
    "OUT=$(cd /tmp && pwd); zip -r /tmp/r.zip .",
    "(cd /tmp); cp -r . /tmp/c",
    "cd /tmp && (cd /nonexistent-code && ls) && cd /nonexistent-code && tar -cf /tmp/c.tar .",
    // rsync takes whole option names only, so `--partial` and `--backup` take no value.
    "rsync --partial -a /nonexistent-code /tmp/c",
    "rsync --backup -a /nonexistent-code /tmp/c",
    // `$PWD`, and every value a loop gives its variable.
    "cd / && cp -r $PWD/nonexistent-code /tmp/c",
    "cd / && cp -r ${PWD}/nonexistent-code /tmp/c",
    "for d in /tmp/a /nonexistent-code; do cp -r $d /tmp/c; done",
];

const ALLOWED: &[&str] = &[
    "cargo --version",
    "git log",
    "bf record get R-1",
    "cat /nonexistent-code/README.md",
    "grep -rn foo /nonexistent-code",
    "cp notes.md /tmp/notes.md",
    "tar tf /tmp/c.tar",
    "cargo tree",
    "cargo metadata --format-version 1",
    "cargo --explain E0308",
    // Copies of what is not a checkout, from a folder the line names.
    "cd /tmp && cp -r mocks /tmp/review",
    "cd /tmp && zip -r /tmp/m.zip mocks",
    "cd /tmp && tar -cf m.tar mocks",
    "cd /tmp && git clone /tmp/other /tmp/c",
    "T=$(mktemp -d); cd $T && cp -r /tmp/mocks .",
    "cd \"$(mktemp -d)\" && git clone https://example.invalid/x.git",
    // Listing or unpacking an archive copies no checkout.
    "tar -C /nonexistent-code -tf /tmp/c.tar",
    "tar -xf /tmp/c.tar -C /tmp/out",
    // A folder change inside `( )` ends with it, and `$PWD` is the folder the command runs in.
    "cd /tmp && (cd /nonexistent-code && git log -1); tar -czf /tmp/n.tgz .",
    "(cd /tmp && cp -r mocks /tmp/review)",
    "cd /tmp && cp -r $PWD/mocks /tmp/review",
    "for d in /tmp/a /tmp/b; do cp -r $d /tmp/c; done",
];

#[test]
fn each_design_type_is_refused_each_named_command_with_the_keys_text() {
    for agent in TYPES {
        for cmd in REFUSED {
            let d = run(Some(agent), cmd);
            assert!(!d.allow, "{agent}: {cmd} passed");
            let key = if cmd.contains("evidence") {
                "guard_design.evidence.because"
            } else if cmd.contains("cargo") {
                "guard_design.cargo.because"
            } else {
                "guard_design.copy.because"
            };
            assert!(
                d.reason.contains(&t(key, &[])),
                "{agent}: {cmd}: {}",
                d.reason
            );
        }
    }
}

#[test]
fn reading_and_small_commands_stay_free_for_the_design_types() {
    for agent in TYPES {
        for cmd in ALLOWED {
            let d = run(Some(agent), cmd);
            assert!(d.allow, "{agent}: {cmd}: {}", d.reason);
        }
    }
}

#[test]
fn a_session_of_another_type_is_judged_as_before() {
    for agent in [None, Some("builder"), Some("reviewer")] {
        for cmd in REFUSED {
            if cmd.contains("evidence") || cmd.contains("cargo") {
                continue;
            }
            let d = run(agent, cmd);
            assert!(
                !d.reason.contains(&t("guard_design.copy.because", &[])),
                "{agent:?}: {cmd}"
            );
        }
        for cmd in [
            "cargo build",
            "cargo nextest run --package=bf",
            "bf evidence run X-1 --unit U-1 -- true",
        ] {
            let d = run(agent, cmd);
            for k in ["cargo", "evidence", "copy"] {
                assert!(
                    !d.reason
                        .contains(&t(&format!("guard_design.{k}.because"), &[])),
                    "{agent:?}: {cmd}"
                );
            }
        }
    }
}

fn brief_at(fx: &Fx, args: &[&str]) -> String {
    let mut a = args.to_vec();
    a.push("--json");
    let path = fx.must(&a).json()["path"].as_str().unwrap().to_string();
    fs::read_to_string(path).unwrap()
}

#[test]
fn the_three_kinds_of_brief_hold_the_section() {
    let fx = Fx::new();
    fx.tiny();
    fx.must(&["amend", "open", "R-2", "C-1", "--json"]);
    let title = t("guard_design.brief.title", &[]);
    let designer = t("guard_design.brief.designer", &[]);
    let reviewer = t("guard_design.brief.reviewer", &[]);
    assert!(!title.is_empty() && !designer.is_empty() && !reviewer.is_empty());
    let rev = brief_at(&fx, &["review", "brief", "amendment", "--subject", "A-1"]);
    assert!(
        rev.contains(&title) && rev.contains(reviewer.trim()),
        "{rev}"
    );
    let g = bf::run::issue_token(&fx.project(), "A-1:designer").unwrap();
    fx.must(&[
        "review",
        "split",
        "A-1",
        "--stage",
        "requirements=R-2",
        "--token",
        &g,
    ]);
    let stage = brief_at(
        &fx,
        &[
            "review",
            "brief",
            "requirements",
            "--subject",
            "A-1",
            "--role",
            "designer",
        ],
    );
    assert!(
        stage.contains(&title) && stage.contains(designer.trim()),
        "{stage}"
    );
    let general = brief_at(&fx, &["brief", "A-1", "--role", "designer"]);
    assert!(
        general.contains(&title) && general.contains(designer.trim()),
        "{general}"
    );
}

fn harness_file(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::read_to_string(root.join("harness/claude").join(path)).unwrap()
}

#[test]
fn the_design_skills_hold_the_sentences() {
    let d = harness_file("skills/design-architecture/SKILL.md");
    for s in [
        "You design only",
        "you measure nothing and build no prototype",
        "name the gap in your report",
    ] {
        assert!(d.contains(s), "design-architecture lacks `{s}`");
    }
    let c = harness_file("skills/factory/amendments.md");
    assert!(
        c.contains("start an investigator for that one question"),
        "amendments.md lacks the investigator sentence"
    );
    let r = harness_file("skills/review-design/SKILL.md");
    for s in [
        "is checked against that code and those receipts",
        "You run no build tool, no suite and no check, and you copy no checkout",
        "Do not repeat a measurement a receipt already holds",
        "When a claim has no measurement, file a finding that names the claim",
    ] {
        assert!(r.contains(s), "review-design lacks `{s}`");
    }
}

/// `resolve` is shared by every guard rule: the engine-call reading sees `bf` through the same rustup forms.
#[test]
fn the_engine_calls_are_read_through_every_rustup_form() {
    for cmd in [
        "rustup run stable bf evidence run X-1",
        "rustup +nightly run stable bf evidence run X-1",
        "rustup run stable -- bf evidence run X-1",
        "rustup run -- stable bf evidence run X-1",
        "rustup run stable --install bf evidence run X-1",
        "rustup -v run --install stable -- bf evidence run X-1",
    ] {
        let calls = bf::shellparse::engine_calls(cmd);
        assert!(
            calls
                .iter()
                .any(|c| c.words.first().map(String::as_str) == Some("bf")
                    && c.words.get(1).map(String::as_str) == Some("evidence")),
            "{cmd}: {calls:?}"
        );
    }
}

#[test]
fn a_relative_copy_in_a_folder_the_line_does_not_show_is_refused_by_its_own_text() {
    for cmd in [
        "cd \"$(git rev-parse --show-toplevel)\" && cp -r . /tmp/c",
        "cd $SOMEWHERE && tar -cf /tmp/c.tar .",
        "popd && zip -r /tmp/c.zip src",
        "cd - && git bundle create /tmp/x.bundle --all",
        "cd /tmp && cd ~- && cp -r mocks /tmp/c",
        "CDPATH=/; cd /tmp && cd nonexistent-code && cp -r . /tmp/c",
    ] {
        let d = run(Some("designer"), cmd);
        assert!(!d.allow, "{cmd} passed");
        assert!(
            d.reason
                .contains(&t("guard_design.copy_unknown.because", &[])),
            "{cmd}: {}",
            d.reason
        );
    }
    // A source named in full, or a remote one, is judged where it is.
    for cmd in [
        "cd $SOMEWHERE && cp -r /tmp/mocks /tmp/review",
        "cd $SOMEWHERE && git clone https://example.invalid/x.git",
        "cd $SOMEWHERE && rsync -a host:/srv/x /tmp/x",
    ] {
        let d = run(Some("designer"), cmd);
        assert!(d.allow, "{cmd}: {}", d.reason);
    }
}

#[test]
fn the_git_dir_forms_of_a_bundle_are_refused_to_every_agent_by_the_rule_that_names_them() {
    // For a design role the copy rule reads `--git-dir` and `GIT_DIR` as the repository itself.
    // For every other caller the main rules refuse them: `--git-dir` points git at another
    // repository, and `GIT_DIR` is a git location variable.
    for agent in [None, Some("builder"), Some("reviewer")] {
        for (cmd, key) in [
            (
                "cd /tmp && git --git-dir=/nonexistent-code/.git bundle create /tmp/x.bundle --all",
                "sweep_core.guard.judge_git.5",
            ),
            (
                "cd /tmp && git --git-dir /nonexistent-code/.git bundle create /tmp/x.bundle --all",
                "sweep_core.guard.judge_git.5",
            ),
            (
                "cd /tmp && GIT_DIR=/nonexistent-code/.git git bundle create /tmp/x.bundle --all",
                "guard_recommended.gitenv.because",
            ),
            (
                "export GIT_DIR=/nonexistent-code/.git; git bundle create /tmp/x.bundle --all",
                "guard_recommended.gitenv.because",
            ),
        ] {
            let d = run(agent, cmd);
            assert!(!d.allow, "{agent:?}: {cmd} passed");
            assert!(
                d.reason.contains(&t(key, &[])),
                "{agent:?}: {cmd}: {}",
                d.reason
            );
        }
    }
}
