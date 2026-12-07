//! The UI/UX verifier role, the contracts and the driver guides are in the harness, call no
//! skill, and name their tools.

use std::fs;
use std::path::Path;

fn read(file: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(file);
    fs::read_to_string(&p).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn has(file: &str, needles: &[&str]) {
    let t = read(file);
    for n in needles {
        assert!(t.contains(n), "{file} should contain `{n}`");
    }
}

const ROLE: &str = "harness/claude/agents/uiux-verifier.md";
const DRIVERS: [(&str, &[&str]); 6] = [
    ("desktop", &["claude", "frames/run.sh", "bf waiting --json"]),
    ("web", &["playwright", "node", "curl"]),
    ("ios", &["xcrun", "simctl", "xcodebuild"]),
    ("android", &["adb", "emulator", "uiautomator"]),
    ("terminal", &["bash", "tmux", "exit"]),
    ("macos", &["osascript", "screencapture", "System Events", "Accessibility", "Screen Recording"]),
];
const SECTIONS: [&str; 4] = ["## Tools needed", "## Start the product", "## Act", "## Capture evidence"];

#[test]
fn the_role_file_has_its_name_and_limits() {
    let t = read(ROLE);
    assert!(t.starts_with("---\nname: uiux-verifier\n"));
    has(
        ROLE,
        &[
            "model: sonnet",
            "command-line tools only",
            "unreachable",
            "Never turn unreachable into met",
            "bf evidence attach",
            "Never approve a gate or an amendment",
        ],
    );
}

#[test]
fn the_role_file_has_the_amendment_stage_paragraph() {
    has(
        ROLE,
        &[
            "UI/UX stage review of an amendment",
            "judge only the screens and journeys the amendment names",
            "File each problem as a finding of the amendment",
            "stage token",
            "--outcome met|failed",
        ],
    );
}

#[test]
fn the_role_file_names_every_driver_and_contract() {
    let mut needles = vec![
        ".claude/ux/journey-contract.md",
        ".claude/ux/report-contract.md",
        ".claude/ux/accessibility-checklist.md",
    ];
    for (d, _) in DRIVERS {
        needles.push(Box::leak(format!("drivers/{d}.md").into_boxed_str()));
    }
    has(ROLE, &needles);
}

#[test]
fn each_driver_tells_start_act_capture_and_tools() {
    for (d, tools) in DRIVERS {
        let f = format!("harness/claude/ux/drivers/{d}.md");
        let t = read(&f);
        for s in SECTIONS {
            assert!(t.contains(s), "{f} should contain `{s}`");
        }
        for tool in tools {
            assert!(t.contains(tool), "{f} should name `{tool}`");
        }
        assert!(t.contains("bf evidence unreachable"), "{f}: a missing tool is unreachable");
        assert!(t.lines().count() <= 200, "{f} is over 200 lines");
    }
}

#[test]
fn the_desktop_guide_says_what_the_frames_prove_and_the_role_names_it() {
    has(
        "harness/claude/ux/drivers/desktop.md",
        &["pixels are not seen", "unreachable", "waiting.json", "status.json", "frames.txt"],
    );
    has(ROLE, &["`desktop` uses `drivers/desktop.md`"]);
    let role = read(ROLE);
    assert!(
        !role.contains("(desktop, voice, api)"),
        "a desktop screen has a driver now"
    );
}

#[test]
fn the_contracts_exist_and_stay_within_the_cap() {
    for f in ["journey-contract", "report-contract", "accessibility-checklist"] {
        let file = format!("harness/claude/ux/{f}.md");
        let t = read(&file);
        assert!(t.lines().count() <= 200 && t.len() > 200, "{file}");
    }
    has("harness/claude/ux/journey-contract.md", &["--says", "J-id> step", "unreachable"]);
    has("harness/claude/ux/report-contract.md", &["met", "failed", "unreachable"]);
    has("harness/claude/ux/accessibility-checklist.md", &["WCAG 2.2 level AA", "Perceivable"]);
}

#[test]
fn no_file_calls_a_skill() {
    let mut files = vec![ROLE.to_string()];
    for f in ["journey-contract", "report-contract", "accessibility-checklist"] {
        files.push(format!("harness/claude/ux/{f}.md"));
    }
    for (d, _) in DRIVERS {
        files.push(format!("harness/claude/ux/drivers/{d}.md"));
    }
    for f in files {
        let t = read(&f).to_lowercase();
        for bad in ["skill tool", "/skill", "invoke the", "use the skill", "superpowers", "frontend-design"] {
            assert!(!t.contains(bad), "{f} should not mention `{bad}`");
        }
        assert!(!t.contains("call a skill") || f == ROLE, "{f}");
    }
}

#[test]
fn the_notice_says_the_ux_files_were_written_new() {
    has(
        "NOTICE.md",
        &["harness/claude/ux/", "journey-contract.md", "report-contract.md", "accessibility-checklist.md", "written new", "WCAG 2.2"],
    );
}

#[test]
fn the_notice_makes_no_unattributed_mit_claim() {
    let n = read("NOTICE.md");
    let i = n.find("## UI/UX mode contracts").unwrap();
    assert!(!n[i..].contains("MIT"), "no MIT claim without a named source");
}

#[test]
fn the_driver_and_role_fixes_stay_pinned() {
    has("harness/claude/ux/drivers/web.md", &["npx --no-install playwright --version"]);
    has(
        ROLE,
        &["the bounded start-up waits the driver guides describe (a fixed number of tries) are allowed"],
    );
}

#[test]
fn the_default_driver_uses_only_the_tools_the_human_approved() {
    let f = "harness/claude/ux/drivers/default.md";
    let t = read(f);
    for s in SECTIONS {
        assert!(t.contains(s), "{f} should contain `{s}`");
    }
    has(
        f,
        &[
            "## Propose the tools (ui stage)",
            "bf uiux drivers",
            "driver = \"<kind>\"",
            "approving the gate approves the tools",
            "Approved drivers",
            "no approved tools",
            "bf evidence unreachable",
            "Never turn unreachable into met",
            "(via <tool>)",
        ],
    );
    assert!(t.lines().count() <= 200, "{f} is over 200 lines");
    has(ROLE, &["drivers/default.md", "a kind with no approved tools is unreachable"]);
    has("harness/claude/agents/uiux-designer.md", &["drivers/default.md", "bf uiux drivers"]);
}

#[test]
fn the_macos_driver_says_what_needs_each_permission_and_how_a_missing_one_is_reported() {
    has(
        "harness/claude/ux/drivers/macos.md",
        &[
            "`platform` is `macos`",
            "menu bar 2",
            "click menu item",
            "get name of every window",
            "get value of",
            "Accessibility",
            "Screen Recording",
            "permission missing for desktop screen",
            "never worked around",
            "quit",
        ],
    );
}

#[test]
fn the_desktop_driver_is_chosen_by_platform() {
    has(ROLE, &["`desktop` with `platform = \"macos\"` uses `drivers/macos.md`"]);
    has("harness/claude/agents/uiux-designer.md", &["its `platform`"]);
}

#[test]
fn the_installer_puts_the_ux_files_where_the_role_files_say() {
    let tmp = tempfile::tempdir().unwrap();
    let proj = tmp.path().join("proj");
    fs::create_dir(&proj).unwrap();
    assert!(std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&proj)
        .status()
        .unwrap()
        .success());
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/install.sh");
    let o = std::process::Command::new("bash")
        .arg(script)
        .arg(&proj)
        .env("BF_STATE_HOME", tmp.path().join("state-home"))
        .env("BF_INSTALL_BUILD_COMMAND", "true")
        .env(
            "BF_INSTALL_BIN",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/standin_bf_release.sh"
            ),
        )
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/ux");
    let mut names = vec!["journey-contract.md".to_string(), "report-contract.md".to_string(), "accessibility-checklist.md".to_string()];
    for e in fs::read_dir(src.join("drivers")).unwrap() {
        names.push(format!("drivers/{}", e.unwrap().file_name().to_string_lossy()));
    }
    for n in &names {
        let got = fs::read_to_string(proj.join(".claude/ux").join(n)).unwrap_or_else(|e| panic!("{n}: {e}"));
        assert_eq!(got, fs::read_to_string(src.join(n)).unwrap(), "{n} differs");
    }
    // The installed role files name the installed path, never the source tree.
    for role in ["uiux-verifier", "uiux-designer"] {
        let t = fs::read_to_string(proj.join(format!(".claude/agents/{role}.md"))).unwrap();
        assert!(t.contains(".claude/ux/"), "{role} should name .claude/ux/");
        assert!(!t.contains("harness/claude/ux"), "{role} names the source tree");
    }
    // Every `.claude/ux/<file>` an installed role or the conductor's design stages name exists.
    for f in ["agents/uiux-verifier.md", "agents/uiux-designer.md", "skills/factory/design-stages.md"] {
        let t = fs::read_to_string(proj.join(".claude").join(f)).unwrap();
        for w in t.split(|c: char| c == '`' || c.is_whitespace()) {
            if let Some(rest) = w.strip_prefix(".claude/ux/") {
                let rest = rest.trim_end_matches(['.', ',', ';', ':']);
                assert!(proj.join(".claude/ux").join(rest).is_file(), "{f} names a missing file: {w}");
            }
        }
    }
}

#[test]
fn the_designer_draws_the_boards_and_the_conductor_only_publishes_them() {
    has(
        "harness/claude/agents/uiux-designer.md",
        &["boards/<artboard>.dc.html", "never inside `.bf/`", "Write and Edit only"],
    );
    has(
        "harness/claude/skills/factory/design-stages.md",
        &["publish the designer's `boards/<artboard>.dc.html`", "Artifact tool", "Never draw or edit a board", "goes back to the UI/UX designer"],
    );
}

#[test]
fn no_ask_goes_out_before_its_page_and_the_files_point_at_the_one_rule() {
    has(
        "harness/claude/skills/factory/SKILL.md",
        &[
            "11. Never ask the human to approve, decide or answer something that has a page",
            "before that page is rendered and published",
            "in the same message as the ask",
            "chat fallback in `asking.md`",
        ],
    );
    for f in ["amendments.md", "design-stages.md", "checkpoint.md"] {
        has(&format!("harness/claude/skills/factory/{f}"), &["rule 11 of `SKILL.md`"]);
    }
    // The old sentence of the amendment step is gone: the rule is stated once.
    let t = read("harness/claude/skills/factory/amendments.md");
    assert!(!t.contains("Before you ask, render the amendment page"), "amendments.md still states the rule itself");
    has("harness/claude/skills/factory/asking.md", &["or a publish fails, say so once"]);
}

#[test]
fn the_conductor_and_every_role_check_before_they_say_they_cannot() {
    let rule = "Before you tell the human that you cannot do something (draw a board, publish a page, use a tool), try it or check your tools; if you truly cannot, say what you tried.";
    let mut files = vec!["harness/claude/skills/factory/SKILL.md".to_string()];
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents");
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.extension().is_some_and(|x| x == "md") {
            files.push(format!("harness/claude/agents/{}", p.file_name().unwrap().to_string_lossy()));
        }
    }
    assert!(files.len() >= 16, "{files:?}");
    for f in &files {
        has(f, &[rule]);
    }
}
