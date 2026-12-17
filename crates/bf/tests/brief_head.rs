//! U-154 (C-30, R-83): the head of a brief, written by `head::stamp` and by `bf brief`, opens each brief
//! with the role, the kind, the skills of its batch and the note the kind allows. Each test works in a
//! fresh temporary project with its own `bf init` and a stand-in `.claude/agents/implementer.md`, which
//! makes the project one with the new harness; the old-harness case writes none. No test calls the claim.

mod common;
use bf::roles::kinds;
use bf::run::head;
use common::*;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

const BEGIN: &str = "<!-- bf:brief-head:begin -->";
const END: &str = "<!-- bf:brief-head:end -->";

/// The stand-in the new harness is told by.
fn new_harness(fx: &Fx) {
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::write(agents.join("implementer.md"), "stand-in\n").unwrap();
}

/// The tiny project with a run started, a stand-in new harness and the plan of one checkpoint that lists
/// a security audit (X-4) and a plain agent check (X-6).
fn audited(harness: bool) -> Fx {
    let fx = Fx::new();
    if harness {
        new_harness(&fx);
    }
    let recs: Vec<(&str, String)> = vec![
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"A file exists\"\nacceptance=[\"src/a.txt exists\"]\n".to_string()),
        ("journey", "id=\"J-1\"\nkind=\"journey\"\ntitle=\"Say hello\"\nsteps=[\"open\"]\n".to_string()),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\",\"J-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n".to_string()),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n".to_string()),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("check", "id=\"X-3\"\nkind=\"check\"\ntitle=\"review\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"checkpoint-review\"\n".to_string()),
        ("check", "id=\"X-4\"\nkind=\"check\"\ntitle=\"security\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\nnamed=\"security-audit\"\n".to_string()),
        ("check", "id=\"X-6\"\nkind=\"check\"\ntitle=\"plain\"\nhow=\"agent\"\nproves=[\"R-1\",\"J-1\"]\nscope=\"checkpoint\"\n".to_string()),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\",\"J-1\"]\nchecks=[\"X-2\",\"X-3\",\"X-4\",\"X-6\"]\n".to_string()),
    ];
    for (k, t) in recs {
        let r = fx.put(k, &t);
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
    fx
}

/// U-1 built, reviewed and landed, so that the checkpoint's audit rounds can be briefed.
fn landed(fx: &Fx) {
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
    // The checkpoint review runs and files nothing: the audits may start.
    fx.must(&["brief", "K-1", "--role", "reviewer"]);
    fx.must_in(
        &fx.work("K-1-review"),
        &["evidence", "run", "X-2", "--", "test", "-f", "src/a.txt"],
    );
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
        &json!({"areas": [{"area": "the close rule", "how": "read"}], "findings": []}).to_string(),
    );
    assert_eq!(o.code, 0, "{}", o.all());
}

/// The text of the brief `bf brief` wrote.
fn brief_text(o: &Out) -> String {
    fs::read_to_string(o.json()["path"].as_str().unwrap()).unwrap()
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

/// The head a brief opens with: from the begin mark to the end mark.
fn head_of(text: &str) -> &str {
    let at = text.find(BEGIN).expect("the brief has a head");
    let end = text.find(END).expect("the head has an end") + END.len();
    &text[at..end]
}

fn skill_paths(kind: &str, task: &str) -> Vec<String> {
    kinds::get(kind)
        .unwrap()
        .skills_for(task)
        .into_iter()
        .map(|s| format!(".claude/skills/{s}/SKILL.md"))
        .collect()
}

/// A brief the test writes itself into the briefs folder of the project.
fn write_brief(fx: &Fx, file: &str, text: &str) -> PathBuf {
    let dir = fx.project().briefs_dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(file);
    fs::write(&path, text).unwrap();
    path
}

/// The head names the role, the kind and each skill of the batch, in the order of the batch.
fn assert_head(head: &str, role: &str, kind: &str, skills: &[String]) {
    assert!(head.contains(&format!("Role: `{role}`")), "{head}");
    assert!(head.contains(&format!("Kind of work: `{kind}`")), "{head}");
    let mut from = 0;
    for s in skills {
        let at = head[from..]
            .find(s.as_str())
            .unwrap_or_else(|| panic!("{s} missing or out of order in {head}"));
        from += at + s.len();
    }
}

#[test]
fn stamp_opens_the_brief_of_one_kind_of_each_role_with_its_role_kind_and_skills() {
    let fx = audited(true);
    let p = fx.project();
    // The builder, the design reviewer and the verifier of an audit round: the file is there, the stamp
    // puts the head on top of it.
    let cases = [
        (
            "U-1:builder",
            "U-1-builder.md",
            "implementer",
            "builder",
            "",
        ),
        (
            "design:design-reviewer:requirements",
            "design-design-reviewer-requirements.md",
            "reviewer",
            "design-reviewer",
            "requirements",
        ),
        (
            "K-1:audit:X-6",
            "K-1-audit-X-6.md",
            "verifier",
            "verifier",
            "",
        ),
    ];
    for (key, file, role, kind, task) in cases {
        let path = write_brief(&fx, file, "# Brief\n\nThe body of the brief.\n");
        head::stamp(&p, key).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(BEGIN), "{key}: {text}");
        assert!(
            text.contains("# Brief\n\nThe body of the brief.\n"),
            "{key}"
        );
        assert_head(head_of(&text), role, kind, &skill_paths(kind, task));
    }
    // The design reviewer's head names the review guide with the part of the task's review kind.
    let text = fs::read_to_string(
        p.briefs_dir()
            .join("design-design-reviewer-requirements.md"),
    )
    .unwrap();
    assert!(
        text.contains("Review guide: `.claude/skills/review-design/SKILL.md`; read its part for the review kind `requirements`"),
        "{text}"
    );
    // A kind with no review guide names none.
    let text = fs::read_to_string(p.briefs_dir().join("U-1-builder.md")).unwrap();
    assert!(!text.contains("Review guide"), "{text}");
}

#[test]
fn text_gives_the_head_of_a_judges_key_and_names_no_brief() {
    let fx = audited(true);
    let p = fx.project();
    let head = head::text(&p, "K-1:judge:1").expect("a judge's key has a head");
    assert!(head.starts_with(BEGIN), "{head}");
    assert_head(
        &head,
        "judge",
        "findings-judge",
        &skill_paths("findings-judge", ""),
    );
    assert!(
        head.contains(".claude/skills/judge-verdict/SKILL.md"),
        "{head}"
    );
    // The repair judge's key and the release judge's key have theirs too.
    let repair = head::text(&p, "A-1:judge").unwrap();
    assert_head(
        &repair,
        "judge",
        "repair-judge",
        &skill_paths("repair-judge", ""),
    );
    let release = head::text(&p, "K-1:judge-release:2").unwrap();
    assert_head(
        &release,
        "judge",
        "release-judge",
        &skill_paths("release-judge", ""),
    );
    // A judge's key writes no file: stamp leaves the briefs folder alone.
    head::stamp(&p, "K-1:judge:1").unwrap();
    assert!(!p.briefs_dir().join("K-1-judge-1.md").exists());
    // The head of a designer of a stage lists the skills of that stage only.
    let stage = head::text(&p, "A-1:designer:requirements").unwrap();
    assert!(
        stage.contains(".claude/skills/design-requirements/SKILL.md"),
        "{stage}"
    );
    assert!(
        !stage.contains(".claude/skills/design-architecture/SKILL.md"),
        "{stage}"
    );
    // The designer of the design stage gets the skill of the first design gate not passed: the idea.
    let design = head::text(&p, "design:designer").unwrap();
    assert!(
        design.contains(".claude/skills/design-idea/SKILL.md"),
        "{design}"
    );
    assert!(
        !design.contains(".claude/skills/design-requirements/SKILL.md"),
        "{design}"
    );
    assert!(
        !design.contains(".claude/skills/design-plan/SKILL.md"),
        "{design}"
    );
    assert!(
        design.contains(".claude/skills/design-consistency/SKILL.md"),
        "{design}"
    );
}

#[test]
fn bf_brief_writes_the_head_for_a_builder_and_for_the_verifier_of_an_audit_round() {
    let fx = audited(true);
    landed(&fx);
    // The verifier of an audit round.
    let o = fx.must(&[
        "brief", "K-1", "--role", "verifier", "--check", "X-6", "--json",
    ]);
    let text = brief_text(&o);
    assert!(text.starts_with(BEGIN), "{text}");
    assert_head(
        head_of(&text),
        "verifier",
        "verifier",
        &skill_paths("verifier", ""),
    );
    // The brief quotes each unit's brief of the checkpoint, and a quoted brief loses its head: the unit's
    // builder head, which tells its reader to load the builder's skills, is not in the audit round's brief,
    // so the one head is the audit round's own (F-743).
    let own = head_of(&text);
    assert!(!text[own.len()..].trim_start().starts_with(BEGIN), "{text}");
    assert_eq!(count(&text, own), 1, "{text}");
    assert_eq!(count(&text, BEGIN), 1, "{text}");
    assert_eq!(count(&text, END), 1, "{text}");
    assert!(!text.contains("Kind of work: `builder`"), "{text}");
    assert!(!text.contains(".claude/skills/builder/SKILL.md"), "{text}");
    assert!(text.contains("<summary>U-1</summary>"), "{text}");
    assert!(!text.contains("## Code knowledge"), "{text}");
    let builder = fs::read_to_string(fx.project().briefs_dir().join("U-1-builder.md")).unwrap();
    assert!(
        builder.starts_with(BEGIN),
        "the builder's own brief keeps its head: {builder}"
    );
    // The security auditor of the audit round: a reviewer's kind with its guide.
    let o = fx.must(&[
        "brief",
        "K-1",
        "--role",
        "security-auditor",
        "--check",
        "X-4",
        "--json",
    ]);
    let text = brief_text(&o);
    assert_head(
        head_of(&text),
        "reviewer",
        "security-auditor",
        &skill_paths("security-auditor", ""),
    );
    assert!(
        text.contains("Review guide: `.claude/skills/audit-security/SKILL.md`."),
        "{text}"
    );
    // The builder: the head comes with the brief written again after the unit's state changed.
    let o = fx.must(&["brief", "U-1", "--role", "builder", "--json"]);
    let text = brief_text(&o);
    assert!(text.starts_with(BEGIN), "{text}");
    assert_head(
        head_of(&text),
        "implementer",
        "builder",
        &skill_paths("builder", ""),
    );
    assert_eq!(count(&text, BEGIN), 1);
}

#[test]
fn a_second_brief_or_stamp_leaves_one_head() {
    let fx = audited(true);
    let p = fx.project();
    let first = brief_text(&fx.must(&["brief", "U-1", "--role", "builder", "--json"]));
    let second = brief_text(&fx.must(&["brief", "U-1", "--role", "builder", "--json"]));
    assert_eq!(count(&second, BEGIN), 1, "{second}");
    assert_eq!(count(&second, END), 1);
    assert_eq!(first, second);
    head::stamp(&p, "U-1:builder").unwrap();
    head::stamp(&p, "U-1:builder").unwrap();
    let third = fs::read_to_string(p.briefs_dir().join("U-1-builder.md")).unwrap();
    assert_eq!(count(&third, BEGIN), 1, "{third}");
    assert_eq!(second, third);
    // The place line the engine stamps stays once, and the title stays right below the head.
    assert_eq!(count(&third, "Space: "), 1, "{third}");
}

#[test]
fn the_head_sits_below_the_human_absent_block_so_its_own_check_still_finds_it() {
    let fx = audited(true);
    let p = fx.project();
    let block = bf::absent::brief_block();
    let path = write_brief(
        &fx,
        "U-1-builder.md",
        &format!("{block}# Brief\n\nThe body.\n"),
    );
    head::stamp(&p, "U-1:builder").unwrap();
    let once = fs::read_to_string(&path).unwrap();
    assert!(once.starts_with(&block), "{once}");
    let below = &once[block.len()..];
    assert!(below.starts_with(BEGIN), "{once}");
    assert!(below.contains("# Brief\n\nThe body.\n"), "{once}");
    // A second stamp leaves one head in the same place.
    head::stamp(&p, "U-1:builder").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), once);
    // The block's own stamp finds its block on the first line and changes nothing.
    bf::absent::stamp_briefs(std::slice::from_ref(&path)).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), once);
    // A brief stamped with the head first takes the block above it.
    let path = write_brief(&fx, "U-1-reviewer.md", "# Brief\n\nThe body.\n");
    head::stamp(&p, "U-1:reviewer").unwrap();
    bf::absent::stamp_briefs(std::slice::from_ref(&path)).unwrap();
    head::stamp(&p, "U-1:reviewer").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(&block), "{text}");
    assert!(text[block.len()..].starts_with(BEGIN), "{text}");
    assert_eq!(count(&text, BEGIN), 1, "{text}");
}

#[test]
fn a_body_that_quotes_the_head_marks_stays_whole_after_a_stamp() {
    let fx = audited(true);
    let p = fx.project();
    let body = format!("# Brief\n\nA finding quotes {BEGIN} and then {END} in its text.\n");
    let path = write_brief(&fx, "U-1-builder.md", &body);
    head::stamp(&p, "U-1:builder").unwrap();
    let once = fs::read_to_string(&path).unwrap();
    assert!(once.starts_with(BEGIN), "{once}");
    assert!(once.ends_with(&body), "{once}");
    head::stamp(&p, "U-1:builder").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), once);
    assert!(once.ends_with(&body), "{once}");
}

#[test]
fn a_brief_that_has_no_file_yet_gets_no_file_from_stamp() {
    let fx = audited(true);
    let p = fx.project();
    head::stamp(&p, "U-1:builder").unwrap();
    assert!(!p.briefs_dir().join("U-1-builder.md").exists());
}

#[test]
fn missing_names_the_bf_brief_command_for_the_keys_bf_brief_writes() {
    let fx = audited(true);
    let p = fx.project();
    let dir = p.briefs_dir();
    let show = |key: &str| head::missing(&p, key).unwrap().unwrap_or_default();

    // The audit round of the plain check.
    let m = show("K-1:audit:X-6");
    assert!(m.starts_with(BEGIN), "{m}");
    assert!(
        m.contains("bf brief K-1 --role verifier --check X-6"),
        "{m}"
    );
    assert!(
        m.contains(&dir.join("K-1-audit-X-6.md").display().to_string()),
        "{m}"
    );
    // The audit round of the security audit follows the role the plan gives the check.
    let m = show("K-1:audit:X-4");
    assert!(
        m.contains("bf brief K-1 --role security-auditor --check X-4"),
        "{m}"
    );
    // A builder.
    let m = show("U-1:builder");
    assert!(m.contains("`bf brief U-1 --role builder`"), "{m}");
    assert_head(&m, "implementer", "builder", &skill_paths("builder", ""));
    // The knowledge writer: its brief is the design stage's.
    let m = show("KN-app:knowledge-writer");
    assert!(
        m.contains("`bf brief design --role knowledge-writer`"),
        "{m}"
    );
    assert!(
        m.contains(&dir.join("design-knowledge-writer.md").display().to_string()),
        "{m}"
    );
    // The design roles and the roles of an amendment.
    assert!(show("design:lawyer").contains("`bf brief design --role lawyer`"));
    assert!(show("A-1:designer").contains("`bf brief A-1 --role designer`"));
    // A judge's key names no brief: the head alone.
    let m = show("K-1:judge:1");
    assert!(m.starts_with(BEGIN) && !m.contains("bf brief"), "{m}");
}

#[test]
fn missing_refuses_for_the_keys_only_the_conductor_writes() {
    let fx = audited(true);
    let p = fx.project();
    for key in [
        "design:design-reviewer:requirements",
        "design:design-reviewer:plan",
    ] {
        let err = head::missing(&p, key).expect_err(key);
        let text = err.to_string();
        assert!(text.contains("bf review brief"), "{key}: {text}");
        assert!(text.contains("conductor"), "{key}: {text}");
        assert_four_parts(&text);
    }
    // A stage designer's key of an amendment: the conductor writes it with `bf review brief` before the start.
    let err = head::missing(&p, "A-1:designer:requirements")
        .unwrap_err()
        .to_string();
    assert!(err.contains("conductor"), "{err}");
    assert!(
        err.contains("bf review brief requirements --subject A-1 --role designer"),
        "{err}"
    );
    assert_four_parts(&err);
}

#[test]
fn with_the_old_harness_bf_brief_writes_the_brief_as_at_the_base() {
    let old = audited(false);
    assert!(!kinds::new_harness(&old.project()));
    let text = brief_text(&old.must(&["brief", "U-1", "--role", "builder", "--json"]));
    assert!(
        !text.contains(BEGIN) && !text.contains("brief-head"),
        "{text}"
    );
    assert!(!text.contains(".claude/skills/"), "{text}");
    let p = old.project();
    assert_eq!(head::text(&p, "U-1:builder"), None);
    assert_eq!(head::missing(&p, "U-1:builder").unwrap(), None);
    head::stamp(&p, "U-1:builder").unwrap();
    assert_eq!(
        fs::read_to_string(p.briefs_dir().join("U-1-builder.md")).unwrap(),
        text
    );
    // The same project with the stand-in installed gets the head on the next brief.
    new_harness(&old);
    let text = brief_text(&old.must(&["brief", "U-1", "--role", "builder", "--json"]));
    assert!(text.starts_with(BEGIN), "{text}");
}

// The tests below need a project that has a code note, so a workspace of one repository.

const SESSION: &str = "0b6f1c3e-aaaa-bbbb-cccc-1234567890ab";
const NOTE_HEADING: &str = "## Code knowledge";

fn sbf(fx: &Fx, args: &[&str]) -> Out {
    fx.bf_env(&fx.root, args, "", &[("BF_SESSION", SESSION)])
}

/// A note with its parts, each holding one entry on `README.md`.
fn note() -> String {
    let mut s = String::new();
    for (i, part) in bf::knowledge::note::PARTS.iter().enumerate() {
        s.push_str(&format!(
            "## {part}\n\n### Entry {i}\n\nFiles: `README.md`\n"
        ));
        match i {
            0 => s.push_str("\nThe parts: one readme.\n"),
            5 => s.push_str("Pinned by: none\n"),
            6 => s.push_str("Read: deeply\n"),
            _ => {}
        }
        s.push('\n');
    }
    s
}

/// A workspace project of the space `docs` and the intent `one`, with a note taken for the repository
/// `app` and the stand-in of the new harness, and its project.
fn with_note() -> (Fx, bf::store::Project) {
    let fx = Fx::workspace(&["app"]);
    new_harness(&fx);
    let words = "Make a new space called docs.";
    fx.human(words);
    let o = sbf(&fx, &["space", "new", "docs", "--quote", words]);
    assert_eq!(o.code, 0, "{}", o.all());
    let words = "Start the work one in space docs.";
    fx.human(words);
    let o = sbf(
        &fx,
        &["--space", "docs", "intent", "new", "one", "--quote", words],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let o = sbf(
        &fx,
        &["--space", "docs", "--intent", "one", "next", "--json"],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let d = o.json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["role"] == "knowledge-writer")
        .cloned()
        .expect("a directive of the writer");
    let draft = PathBuf::from(d["draft"].as_str().unwrap());
    fs::create_dir_all(draft.parent().unwrap()).unwrap();
    fs::write(&draft, note()).unwrap();
    let copy = PathBuf::from(d["working_copy"].as_str().unwrap());
    let o = fx.bf_env(
        &copy,
        &[
            "knowledge",
            "put",
            "app",
            "--file",
            draft.to_str().unwrap(),
            "--full",
            "--token",
            d["token"].as_str().unwrap(),
        ],
        "",
        &[],
    );
    assert_eq!(o.code, 0, "{}", o.all());
    let mut p = bf::store::Project::discover_in(&fx.root, "docs", "one").unwrap();
    p.state_base = Some(fx.state_base.clone());
    p.reload_policy().unwrap();
    (fx, p)
}

#[test]
fn a_quoted_note_does_not_keep_the_briefs_own_note_out_of_its_head() {
    let (_fx, p) = with_note();
    // An audit or review brief quotes unit briefs inside details blocks, and one of them carries a note
    // section; the brief's own head still brings the note, since the quoted one is not the brief's own.
    let body = format!(
        "# Brief\n\n<details><summary>U-1</summary>\n\n{NOTE_HEADING}\n\nquoted\n</details>\n\nEnd.\n"
    );
    let dir = p.briefs_dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("U-1-builder.md");
    fs::write(&path, &body).unwrap();
    head::stamp(&p, "U-1:builder").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(head_of(&text).contains(NOTE_HEADING), "{text}");
    assert_eq!(count(&text, NOTE_HEADING), 2, "{text}");
    // A note section the brief pushes itself, outside any block, is not written twice.
    let own = format!("# Brief\n\n{NOTE_HEADING}\n\nown\n");
    fs::write(&path, &own).unwrap();
    head::stamp(&p, "U-1:builder").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(!head_of(&text).contains(NOTE_HEADING), "{text}");
    assert_eq!(count(&text, NOTE_HEADING), 1, "{text}");
}

#[test]
fn strip_takes_the_head_and_its_note_out_of_a_brief_that_is_quoted() {
    let (_fx, p) = with_note();
    let body = "# Brief\n\nThe unit's text.\n";
    let dir = p.briefs_dir();
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("U-1-builder.md");
    fs::write(&path, body).unwrap();
    head::stamp(&p, "U-1:builder").unwrap();
    let text = fs::read_to_string(&path).unwrap();
    assert!(
        head_of(&text).contains(NOTE_HEADING),
        "the builder's head carries the note: {text}"
    );
    let quoted = head::strip(&text);
    assert_eq!(quoted, body);
    assert!(
        !quoted.contains(BEGIN) && !quoted.contains(NOTE_HEADING),
        "{quoted}"
    );
    // A brief with no head is left as it is.
    assert_eq!(head::strip(body), body);
}
