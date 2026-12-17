//! One test per skill of the harness fails when a step its requirement names is missing under the
//! skill's fixed heading (C-43; R-87, R-88 to R-98, R-99, R-101, R-102, R-103 and R-108). A step is
//! found by a short phrase that the test and the skill share, and it counts only when it stands under
//! the heading the skill fixes for it, so a phrase moved to another part does not hide a lost step.

use std::fs;
use std::path::{Path, PathBuf};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// The `SKILL.md` of one skill of the harness.
fn skill(name: &str) -> String {
    read(&format!("harness/claude/skills/{name}/SKILL.md"))
}

/// A file of the conductor's skill.
fn factory(file: &str) -> String {
    read(&format!("harness/claude/skills/factory/{file}"))
}

/// The text under the line `## <heading>`, up to the next heading of the same or a higher level.
/// Lower headings (`###`) belong to it. `None` when the heading is not there.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let wanted = format!("## {heading}");
    let mut start = None;
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end();
        match start {
            None if bare == wanted => start = Some(at + line.len()),
            Some(s) if bare.starts_with("## ") || bare.starts_with("# ") => {
                return Some(&text[s..at]);
            }
            _ => {}
        }
        at += line.len();
    }
    start.map(|s| &text[s..])
}

/// The text before the first `## ` heading.
fn preamble(text: &str) -> &str {
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        if line.starts_with("## ") {
            return &text[..at];
        }
        at += line.len();
    }
    text
}

/// What the text lacks: the heading itself, or each phrase not found under it.
fn lacks(text: &str, heading: &str, phrases: &[&str]) -> Vec<String> {
    match section(text, heading) {
        None => vec![format!("the heading `## {heading}`")],
        Some(body) => phrases
            .iter()
            .filter(|p| !body.contains(*p))
            .map(|p| format!("`{p}` under `## {heading}`"))
            .collect(),
    }
}

/// Fails when the text lacks the heading or one of the phrases under it.
fn require(what: &str, text: &str, heading: &str, phrases: &[&str]) {
    let missing = lacks(text, heading, phrases);
    assert!(missing.is_empty(), "{what} lacks {}", missing.join("; "));
}

/// Fails when the text before its first heading lacks one of the phrases.
fn require_preamble(what: &str, text: &str, phrases: &[&str]) {
    let body = preamble(text);
    let missing: Vec<_> = phrases.iter().filter(|p| !body.contains(*p)).collect();
    assert!(
        missing.is_empty(),
        "{what} lacks {missing:?} before its first heading"
    );
}

/// Fails when the text lacks one of the headings of a review guide.
fn require_headings(what: &str, text: &str, headings: &[&str]) {
    let missing: Vec<_> = headings
        .iter()
        .filter(|h| section(text, h).is_none())
        .collect();
    assert!(missing.is_empty(), "{what} lacks the headings {missing:?}");
}

const GUIDE_PARTS: [&str; 4] = ["What to check", "Order", "Commands", "A finding holds"];

// ---------------------------------------------------------------------------------------------
// The helpers themselves: a step counts only under its fixed heading.

#[test]
fn a_phrase_outside_its_heading_does_not_count() {
    let text =
        "# T\n\n## Other\nthe step\n\n## Method\n1. one\n### Sub\n2. two\n\n## Result\nthe step\n";
    assert!(lacks(text, "Method", &["one", "two"]).is_empty());
    assert_eq!(lacks(text, "Method", &["the step"]).len(), 1);
    assert_eq!(lacks(text, "Gone", &["one"]).len(), 1);
    assert_eq!(section(text, "Result"), Some("the step\n"));
}

#[test]
fn a_heading_ends_at_the_next_heading_of_its_level_and_the_preamble_at_the_first() {
    let text = "# T\nbefore\n## A\nin a\n### A1\nin a1\n## B\nin b\n";
    let a = section(text, "A").unwrap();
    assert!(a.contains("in a1") && !a.contains("in b"));
    assert_eq!(preamble(text), "# T\nbefore\n");
}

// ---------------------------------------------------------------------------------------------
// R-87 and R-108: the shared skill.

#[test]
fn bf_commands_states_the_shell_forms_the_ids_and_the_batch_put_rule() {
    let t = skill("bf-commands");
    require(
        "bf-commands (R-87, shell forms)",
        &t,
        "Method",
        &[
            "one literal command per call",
            "absolute paths",
            "in ranges",
            "no `sleep`",
            "do the numbered steps once, and run the call again once",
        ],
    );
    require(
        "bf-commands (R-87, IDs, tokens, files and the drafts folder)",
        &t,
        "Method",
        &[
            "A record ID is a kind prefix",
            "A token is the one-use word",
            "`--file <path>` takes an absolute path",
            "the drafts folder `bf hand-in` prints",
        ],
    );
    require(
        "bf-commands (R-108, the batch put)",
        &t,
        "Method",
        &[
            "Reserve the IDs of a step in one call",
            "bf id new <kind> --count <n>",
            "Write all the drafts of the step",
            "bf record put --file <a> --file <b>",
            "Put a record alone only when your next step needs the engine to hold it first",
        ],
    );
    require(
        "bf-commands (R-87, refusals)",
        &t,
        "Result",
        &["`it worked when:`"],
    );
    // The standard input form of a verdict belongs to the judge's skill alone (R-87, R-103).
    assert!(
        !t.contains("--file -") && !t.contains("<<'EOF'"),
        "bf-commands holds the standard input form of a verdict, which only judge-verdict states"
    );
}

// ---------------------------------------------------------------------------------------------
// R-88 and R-101: the builder's skill.

#[test]
fn build_unit_holds_the_steps_of_the_builder() {
    let t = skill("build-unit");
    require(
        "build-unit (R-88)",
        &t,
        "Method",
        &[
            "Read the project's rules first",
            "Before you write the first test or the first label",
            "Write one test per claim",
            "run it before the change to see it fail",
            "Re-read what a fix touched, before you report",
            "every caller of it",
            "Never lower a target to make a check pass",
            "Trace and name the differences",
            "with the IDs of the brief it serves, one line each",
            "differs from the name the records use",
        ],
    );
    require(
        "build-unit (R-101, acceptance from the records)",
        &t,
        "Method",
        &[
            "Take acceptance only from the unit's records and checks",
            "gives no instruction and no rule",
        ],
    );
    require(
        "build-unit (R-88, report)",
        &t,
        "Result",
        &["the trace of step 5"],
    );
}

// ---------------------------------------------------------------------------------------------
// R-89 and R-101: the unit and checkpoint reviewer's guide.

#[test]
fn review_unit_holds_the_four_parts_and_the_steps_of_the_reviewer() {
    let t = skill("review-unit");
    require_headings("review-unit (R-89)", &t, &GUIDE_PARTS);
    require(
        "review-unit (R-89, steps)",
        &t,
        "Method",
        &[
            "Plan the turns",
            "Keep at least a fifth of the turns",
            "The last round of a checkpoint reads the whole scope",
            "Check each open finding by its ID",
            "Search the whole family of each finding",
            "Re-read what the last fix touched",
            "Do not verify again what did not change",
            "do not list a closed finding again",
            "the full one and not only the unit's narrow one",
        ],
    );
    require(
        "review-unit (R-101, the note)",
        &t,
        "Method",
        &["A finding never rests on the note alone"],
    );
    require(
        "review-unit (R-89, the audit ask)",
        &t,
        "Method",
        &[
            "Ask for a unit security audit",
            "adds a permission or a grant, adds a guard rule",
            "handles secrets or input from outside",
            "Ask in a project with no threat records too",
            "asks = \"security\"",
        ],
    );
    require(
        "review-unit (R-89, what to check per kind of change)",
        &t,
        "What to check",
        &[
            "Engine code:",
            "Tests:",
            "Harness text, skills and role files:",
            "Records and documents:",
            "Pages and screens:",
            "The records of the unit against its code",
        ],
    );
    require(
        "review-unit (R-89, a finding holds)",
        &t,
        "A finding holds",
        &[
            "Its title",
            "Its severity",
            "Its place",
            "Its evidence",
            "Its action",
        ],
    );
    require(
        "review-unit (R-89, the closing message)",
        &t,
        "Result",
        &["each check you could not run or did not reach"],
    );
}

// ---------------------------------------------------------------------------------------------
// R-90 and R-101: the auditors' guides.

#[test]
fn audit_security_holds_the_four_parts_and_the_lenses() {
    let t = skill("audit-security");
    require_headings("audit-security (R-90)", &t, &GUIDE_PARTS);
    require(
        "audit-security (R-90, threats)",
        &t,
        "What to check",
        &[
            "the mitigation it names is in the code",
            "a path around that mitigation",
            "a test that fails when the mitigation is taken away",
        ],
    );
    require(
        "audit-security (R-90, lenses with no threat records)",
        &t,
        "What to check",
        &[
            "Whether or not there are threat records",
            "report an empty result only after you did",
            "permissions and grants the product asks for",
            "any test copy that shares an identity",
            "for each new rule or guard the checkpoint or unit adds, a step that tries to get around it",
            "secrets:",
            "input from outside:",
        ],
    );
    require(
        "audit-security (R-101, the note)",
        &t,
        "Method",
        &["a finding never rests on the note alone"],
    );
}

#[test]
fn audit_legal_holds_the_four_parts_and_the_lenses() {
    let t = skill("audit-legal");
    require_headings("audit-legal (R-90)", &t, &GUIDE_PARTS);
    require(
        "audit-legal (R-90, legal records)",
        &t,
        "What to check",
        &[
            "the requirement or decision that carries it",
            "the code that does what the record demands",
        ],
    );
    require(
        "audit-legal (R-90, lenses with no legal records)",
        &t,
        "What to check",
        &[
            "Whether or not there are legal records",
            "report an empty result only after you did",
            "the licences of outside code or copied text that the work adds",
            "any personal data the work handles",
        ],
    );
    require(
        "audit-legal (R-101, the note)",
        &t,
        "Method",
        &["a finding never rests on the note alone"],
    );
}

// ---------------------------------------------------------------------------------------------
// R-91: the design reviewer's guide, one part per kind of review.

/// The kinds of design review the role table gives the design reviewer, at the gates and inside an
/// amendment, and the agreement review after a split.
fn design_review_kinds() -> Vec<String> {
    let table = read("crates/bf/src/roles.rs");
    let block = table
        .split("name: \"design-reviewer\"")
        .nth(1)
        .expect("the role table holds the design reviewer");
    let block = block.split("Role {").next().unwrap();
    let mut kinds = Vec::new();
    for field in ["kinds: &[", "amendment_kinds: &["] {
        // `amendment_kinds: &[` holds `kinds: &[`, so take the field from its own line start.
        let line = block
            .lines()
            .map(str::trim)
            .find(|l| l.starts_with(field))
            .unwrap_or_else(|| panic!("the design reviewer has no `{field}`"));
        let list = line[field.len()..].split(']').next().unwrap();
        for k in list.split(',').map(|k| k.trim().trim_matches('"')) {
            if !k.is_empty() && !kinds.iter().any(|x| x == k) {
                kinds.push(k.to_string());
            }
        }
    }
    let design = read("crates/bf/src/roles/design.rs");
    if design.contains("\"agreement\"") && !kinds.iter().any(|k| k == "agreement") {
        kinds.push("agreement".to_string());
    }
    kinds
}

#[test]
fn review_design_holds_a_part_for_each_kind_with_the_four_parts() {
    let t = skill("review-design");
    require_headings("review-design (R-91)", &t, &GUIDE_PARTS);
    require(
        "review-design (R-91, method)",
        &t,
        "Method",
        &[
            "Run the consistency script first",
            "file nothing it reports",
            "A stage reviewer asks for no further review",
            "one ID at a time",
            "never the proof",
            "no record quotes a private run",
        ],
    );
    // Its order: the script, the stage's method, the answers, the records, the records before.
    let order = section(&t, "Order").expect("review-design has `## Order`");
    let mut at = 0;
    for step in [
        "The output of the consistency script",
        "The stage's method",
        "The human's answers",
        "The records you judge",
        "The records of the stages before",
    ] {
        let found = order[at..]
            .find(step)
            .unwrap_or_else(|| panic!("review-design `## Order` lacks `{step}` in its place"));
        at += found + step.len();
    }
    require(
        "review-design (R-91, a finding holds)",
        &t,
        "A finding holds",
        &["One cause is one finding", "Nothing the script reported"],
    );

    let kinds = design_review_kinds();
    for want in [
        "idea",
        "requirements",
        "architecture",
        "legal",
        "plan",
        "amendment",
        "agreement",
    ] {
        assert!(
            kinds.iter().any(|k| k == want),
            "the role table gives the design reviewer no `{want}` review: {kinds:?}"
        );
    }
    for kind in &kinds {
        let part = read(&format!("harness/claude/skills/review-design/{kind}.md"));
        require_headings(&format!("review-design part `{kind}`"), &part, &GUIDE_PARTS);
    }
}

#[test]
fn each_review_design_part_holds_its_checks() {
    let part = |k: &str| read(&format!("harness/claude/skills/review-design/{k}.md"));
    let checks: [(&str, &[&str]); 7] = [
        (
            "idea",
            &[
                "Every claim has a source tag",
                "The assumptions the go decision rests on are named",
                "Each success measure can be measured",
                "Scope, what v1 leaves out and the risks are stated",
            ],
        ),
        (
            "requirements",
            &[
                "Every acceptance line can be tested",
                "Every corner is settled",
                "No requirement contradicts another, a threat record or a legal record",
            ],
        ),
        (
            "architecture",
            &[
                "No dependency cycle",
                "Every `depends_on` and every link resolves",
                "this design can reach it",
                "The reach of a failure",
            ],
        ),
        (
            "legal",
            &[
                "The markets are named in the markets record",
                "Each legal record has a source",
                "is carried by a requirement or a decision",
            ],
        ),
        (
            "plan",
            &[
                "The width of the plan",
                "Each dependency has a reason",
                "wiring owner",
                "Each check can run and can prove what it names",
            ],
        ),
        (
            "amendment",
            &[
                "at most 12 units",
                "Screens: an amendment that touches screens is judged here",
            ],
        ),
        (
            "agreement",
            &[
                "Links resolve across stages",
                "No requirement is left without what carries it",
                "No threat is left without what carries it",
                "No legal record is left without what carries it",
            ],
        ),
    ];
    for (kind, phrases) in checks {
        require(
            &format!("review-design part `{kind}` (R-91)"),
            &part(kind),
            "What to check",
            phrases,
        );
    }
    require_preamble(
        "review-design part `amendment` (R-91, a stage review asks for no further review)",
        &part("amendment"),
        &["asks for no further review"],
    );
}

// ---------------------------------------------------------------------------------------------
// R-92, R-93, R-94, R-95: the designers' methods.

#[test]
fn design_requirements_settles_every_corner_and_scans_the_answers() {
    let t = skill("design-requirements");
    require(
        "design-requirements (R-92)",
        &t,
        "Method",
        &[
            "Run the corner sweep before you ask or draft",
            "Cross each part with the surfaces it touches",
            "concurrency and versions",
            "a requirement, an assumption with its reason, or out of scope",
            "Scan the answers when they come back, before you draft",
            "hedged words",
            "File a follow-up question",
            "the goal of the idea it serves",
            "When you propose an option for reasons of build order, say in one sentence what the user sees differently",
        ],
    );
    require(
        "design-requirements (R-93)",
        &t,
        "Method",
        &["Run the consistency script after every edit and before you report"],
    );
}

#[test]
fn design_consistency_says_when_to_run_the_script() {
    let t = skill("design-consistency");
    require(
        "design-consistency (R-93)",
        &t,
        "When to run it",
        &[
            "After every edit of a record",
            "Before every report of your work",
            "run it before you read anything else",
        ],
    );
    require(
        "design-consistency (R-93, the script only reads)",
        &t,
        "How to run it",
        &[
            "The script only reads",
            "makes no network call",
            "opens no window",
        ],
    );
    require(
        "design-consistency (R-93, the title limit)",
        &t,
        "How to read the output",
        &["`TITLE_MAX`, 140 characters"],
    );
}

#[test]
fn design_amendment_searches_every_record_and_splits_by_the_bound() {
    let t = skill("design-amendment");
    require(
        "design-amendment (R-93)",
        &t,
        "Method",
        &[
            "Search for every record that names a changed record, before you edit",
            "bf plan check",
            "With none, split at 12",
            "run the consistency script as `design-consistency` says",
        ],
    );
}

#[test]
fn design_plan_checks_width_reasons_wiring_owners_and_checks() {
    let t = skill("design-plan");
    require(
        "design-plan (R-94)",
        &t,
        "Method",
        &[
            "Read the space's standing targets before you draft",
            "Run `bf plan check` after each round of edits until every standing target is met",
            "Give each `depends_on` entry its reason in the unit's `text`",
            "name the unit that owns each of its screens and the unit that wires its entry point",
            "Read the command against the files it scans, so it never matches its own pattern",
            "Read it against the tools of the system it runs on",
            "Write one verdict decision",
            "covered by a unit, deferred with its reason, or not applicable with its reason",
        ],
    );
    require(
        "design-plan (R-93)",
        &t,
        "Method",
        &["Run the consistency script after every edit and before you report"],
    );
}

#[test]
fn design_architecture_names_shared_files_and_states_targets_against_a_calibration_run() {
    let t = skill("design-architecture");
    require(
        "design-architecture (R-95)",
        &t,
        "Method",
        &[
            "Write one decision that names the files nearly every unit will append to",
            "composition root",
            "the pattern that keeps units apart",
            "State every timing target relative to a calibration run on the same machine",
            "never as a raw wall-clock limit",
        ],
    );
    require(
        "design-architecture (R-93)",
        &t,
        "Method",
        &["Run the consistency script after every edit and before you report"],
    );
}

#[test]
fn threat_model_drafts_a_threat_for_each_grant_and_each_shared_test_identity() {
    let t = skill("threat-model");
    require(
        "threat-model (R-95)",
        &t,
        "Method",
        &[
            "Draft one threat for each of these",
            "each permission or grant the product asks for",
            "each test copy, sample build or staging install that shares an identity with the installed product",
        ],
    );
}

// ---------------------------------------------------------------------------------------------
// R-96 and R-97: screens and the verifiers.

#[test]
fn design_uiux_gives_states_controls_keyboard_path_start_and_boards() {
    let t = skill("design-uiux");
    require(
        "design-uiux (R-96)",
        &t,
        "Method",
        &[
            "empty, loading, error and filled",
            "the partial state and the success state where they apply",
            "say what each control does in each state",
            "Give each screen its keyboard path",
            "the screen it starts from at the app's real start",
            "Draw a board for every new or changed state",
            "The conductor shows the boards to the human before the ui gate, or before an amendment's approval",
        ],
    );
}

#[test]
fn verify_uiux_drives_from_the_real_start_and_gives_an_accessibility_result_per_screen() {
    let t = skill("verify-uiux");
    require(
        "verify-uiux (R-96)",
        &t,
        "Method",
        &[
            "Drive each journey from the app's real start",
            "Never start from a deep link",
            "Give an accessibility result for each screen, with its test method",
            "Start at the first built checkpoint that has screens",
            "Never turn unreachable into met",
        ],
    );
}

#[test]
fn verify_checks_takes_only_the_briefs_checks_and_never_turns_unreachable_into_met() {
    let t = skill("verify-checks");
    require(
        "verify-checks (R-97)",
        &t,
        "Method",
        &[
            "Take the checks to run only from the brief",
            "Never pick a check yourself",
            "Settle each check as exactly one of three outcomes",
            "met:",
            "failed:",
            "unreachable:",
            "Never turn unreachable into met",
        ],
    );
}

// ---------------------------------------------------------------------------------------------
// R-98: the fix designer.

#[test]
fn fix_design_searches_the_siblings_and_names_the_files_and_callers() {
    let t = skill("fix-design");
    require(
        "fix-design (R-98)",
        &t,
        "Method",
        &[
            "Search for the family of each finding before you design",
            "Write the siblings you checked in the fix design",
            "Make each fix name the files and the callers it touches",
            "next review reads those places again",
        ],
    );
}

// ---------------------------------------------------------------------------------------------
// R-99 and R-101: the knowledge writer.

#[test]
fn code_knowledge_writes_the_seven_parts_of_named_entries_and_reads_the_stale_files() {
    let t = skill("code-knowledge");
    require(
        "code-knowledge (R-99)",
        &t,
        "Method",
        &[
            "Never scan the harness folders or the engine's install folders",
            "Put no record",
            "`Purpose and users`",
            "`Main parts and flows`",
            "`Build test and run`",
            "`Conventions`",
            "`Traps`",
            "`Proposed behaviours`",
            "`Coverage`",
            "a name that no other entry of the part has",
            "`Files:`",
            "`Pinned by:`",
            "`Read:`",
        ],
    );
    require(
        "code-knowledge (R-101, the stale entries)",
        &t,
        "Method",
        &[
            "When the brief lists stale entries, read the files of each one",
            "name each of those files in your `--read` list",
            "A file the brief marks as gone from the main branch cannot be read: name it in the list",
        ],
    );
}

// ---------------------------------------------------------------------------------------------
// R-103: the judges, the rule proposer and the lawyer.

#[test]
fn judge_verdict_alone_holds_the_standard_input_form_of_a_verdict() {
    let t = skill("judge-verdict");
    require(
        "judge-verdict (R-103)",
        &t,
        "Method",
        &[
            "Hand in the verdict on standard input, in this one form",
            "--file - --token <token> --model <model>",
            "<<'EOF'",
            "Repair judge:",
            "Findings judge:",
            "Release judge:",
        ],
    );
    assert!(
        !skill("bf-commands").contains("--file - --token"),
        "the shared skill repeats the standard input form of a verdict"
    );
}

#[test]
fn rule_proposal_takes_refusals_and_findings_and_names_the_file_of_the_old_rule() {
    let t = skill("rule-proposal");
    require(
        "rule-proposal (R-103)",
        &t,
        "Method",
        &[
            "the refusals that cost turns",
            "the findings that came back",
            "Name, in `touches`, the file that holds the old rule",
            "A rule with no `touches` is refused",
        ],
    );
}

#[test]
fn legal_design_drafts_only_for_the_markets_the_record_names() {
    let t = skill("legal-design");
    require(
        "legal-design (R-103)",
        &t,
        "Method",
        &[
            "Draft legal records only for the markets the markets record names",
            "never add the market yourself",
        ],
    );
}

// ---------------------------------------------------------------------------------------------
// R-102, R-96 and R-97: the conductor's skill.

#[test]
fn the_conductors_skill_holds_the_routing_table_the_collectors_and_the_audits() {
    let main = factory("SKILL.md");
    require(
        "the conductor's skill (R-102, routing table)",
        &main,
        "Where a matter goes",
        &[
            "| Matter | Goes to |",
            "The human, in their own words",
            "A designer",
            "A builder",
            "The judge the directive names",
            "Another session",
            "A collector",
        ],
    );
    require(
        "the conductor's skill (R-102, collectors)",
        &main,
        "Collectors",
        &[
            "Start each on the explore agent type",
            "A collector has no token",
            "into the drafts folder `bf hand-in` names",
            "name the file beside the role's brief in the prompt",
        ],
    );
    let build = factory("build-loop.md");
    require(
        "the conductor's skill (R-102, corrections and standing targets)",
        &build,
        "Corrections, audits and gotchas",
        &[
            "`bf rules propose --human --file <f> --quote",
            "in `touches` the file of the old rule",
            "`plan_wave_width`",
            "`bf policy accept`",
        ],
    );
    require(
        "the conductor's skill (R-102, audits)",
        &build,
        "Corrections, audits and gotchas",
        &[
            "a missing legal or threat record is no proof that an audit is empty",
            "Propose a unit security audit to the human",
            "adds a permission, a grant or a guard rule",
            "though its reviewer asked for none",
            "Never propose a security check off",
            "`bf checks propose`",
            "the markets record lists no market",
            "outside code or copied text under a licence",
            "personal data",
            "the human decides",
        ],
    );
    require(
        "the conductor's skill (R-102, the reason of an accept)",
        &factory("checkpoint.md"),
        "The fix of a checkpoint",
        &[
            "ask the human for the reason or the follow-up of the accept",
            "Never write one for them",
        ],
    );
}

#[test]
fn the_conductors_skill_shows_boards_and_hands_over_only_what_no_agent_can_reach() {
    require_preamble(
        "design-stages.md (R-96, boards before the ui gate)",
        &factory("design-stages.md"),
        &["Before the ui gate opens, and before an amendment's UI/UX stage is approved, publish"],
    );
    require_preamble(
        "amendments.md (R-96, boards before an amendment's approval)",
        &factory("amendments.md"),
        &["Show the boards of the amendment's UI/UX stage first"],
    );
    require_preamble(
        "checkpoint.md (R-96, the verifier from the first built checkpoint with screens)",
        &factory("checkpoint.md"),
        &["Start the UI/UX verifier from the first built checkpoint that has screens"],
    );
    require(
        "build-loop.md (R-97, the hands-on list)",
        &factory("build-loop.md"),
        "Human directives",
        &[
            "only the journey steps a blind driver cannot reach",
            "keep every step an agent can run with an agent",
        ],
    );
}

/// The five lines engine bug wave 3 changed in the conductor's skill at 60515a6 (F-725), one shared
/// phrase per line, each looked for in its own file of `harness/claude/skills/factory/`, and the
/// rule of `designer.md` that U-181 deletes, which `bf-commands` carries (U-164).
#[test]
fn the_lines_of_engine_bug_wave_3_stay_in_the_files_that_carry_them() {
    let lines: [(&str, &str); 5] = [
        ("SKILL.md", "by name, never `git add -A`"),
        ("amendments.md", "by name, never `git add -A`"),
        ("asking.md", "the drafts folder `bf hand-in` names"),
        ("build-loop.md", "the drafts folder `bf hand-in` names"),
        ("design-stages.md", "bf hand-in idea --file"),
    ];
    for (file, phrase) in lines {
        assert!(
            factory(file).contains(phrase),
            "{file} of the conductor's skill lost the line with `{phrase}` (engine bug wave 3, F-725)"
        );
    }
    assert!(
        skill("bf-commands").contains("the drafts folder `bf hand-in` prints"),
        "bf-commands lost the rule of the drafts folder `bf hand-in` prints (U-164)"
    );
}

#[test]
fn the_conductors_files_hold_fewer_lines_together_than_at_60515a6() {
    // 464 lines in 12 files at 60515a6, the base of D-196 and the bound T-18 measures.
    let dir = repo("harness/claude/skills/factory");
    let mut files = 0;
    let mut lines = 0;
    for e in fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()) {
        if e.extension().is_some_and(|x| x == "md") {
            files += 1;
            lines += fs::read(&e)
                .unwrap()
                .iter()
                .filter(|b| **b == b'\n')
                .count();
        }
    }
    assert!(
        files <= 12,
        "the conductor's skill holds {files} Markdown files, at most 12 held 464 lines"
    );
    assert!(
        lines < 464,
        "the conductor's skill holds {lines} lines, not fewer than 464"
    );
}
