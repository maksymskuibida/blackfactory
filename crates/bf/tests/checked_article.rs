//! An article as the page of a gate: `bf page set gate-NAME URL --built DIR`, the press of its buttons and the report of a reader.
//! The articles are built with the shipped page tool from the data file that the engine wrote.

use crate::common;
use bf::context::caller::{Caller, Lack};
use bf::flowcmd::verdict;
use bf::statecache::Cx;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n- N-2 | promise | It prints on one sheet.\n";
pub const ARTICLE: &str = "<title>A fast page</title><h1>It is there at once</h1><p data-point=\"speed\" data-promise=\"N-1\">You do not wait.</p>\
    <p data-point=\"paper\" data-promise=\"N-2\">One sheet is enough.</p><div data-kit=\"everything\"></div>";
pub const BUTTONS: &str = "<div data-kit=\"gate\"></div>";
const URL: &str = "https://example.com/pages/article";

fn records(fx: &Fx, text: &str) {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), text).unwrap();
}

pub fn design() -> Fx {
    let fx = Fx::light_intent();
    records(&fx, DESIGN);
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx
}

fn build(fx: &Fx, html: &str, flags: &[&str]) -> (bool, String) {
    let page = fx.root.join("article.html");
    fs::write(&page, html).unwrap();
    let data = fx.project().records_dir().parent().unwrap().join("data/gate-plan.json");
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/article.py");
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool).args([&page, &data]).args(["--name", "fast", "--out"]).arg(fx.root.join("out")).args(flags);
    let o = run.output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).to_string())
}

pub fn built(fx: &Fx, html: &str, flags: &[&str]) {
    let (ok, said) = build(fx, html, flags);
    assert!(ok, "{said}");
}

const SET: [&str; 6] = ["page", "set", "gate-plan", URL, "--built", "out/fast"];

/// The two sentences that the built page sends.
pub fn buttons(fx: &Fx) -> (String, String) {
    let html = fs::read_to_string(fx.root.join("out/fast/index.html")).unwrap();
    let from = html.split_once("id=\"kit-data\">").unwrap().1;
    let kit: Value = serde_json::from_str(from.split_once("</script>").unwrap().0).unwrap();
    let of = |k: &str| kit["press"][k].as_str().unwrap().to_string();
    (of("approve"), of("reject"))
}

/// What the app hands over when a button is pressed.
pub fn framed(sent: &str) -> String {
    const OWN: &str = "test_seam: don't, not, nothing, wait";
    let quoted: String = sent.lines().map(|l| format!("> {l}\n")).collect();
    format!(
        "[Artifact comment sent to Claude]\nArtifact: https://example.com/artifact/made-up-0001\nComment thread: made-up-thread-0001\n\
         Sent to Claude at: 2026-01-12T12:00:00Z\n\n{OWN}\n\n{OWN}\n\n=== BEGIN ARTIFACT COMMENT 0123456789abcdef ===\n\
         {quoted}=== END ARTIFACT COMMENT 0123456789abcdef ===\n\n{OWN}\n{OWN}\n\
         Element path: body:nth-of-type(1) &gt; h1:nth-of-type(1)\n{OWN}\n\n{OWN}"
    )
}

fn press(fx: &Fx, sentence: &str) {
    let o = fx.human(&framed(sentence));
    assert_eq!(o.code, 0, "{}", o.all());
}

fn word(fx: &Fx, sentence: &str) -> Out {
    fx.bf(&["word", "--quote", sentence, "--gate", "plan"])
}

fn is_approved(fx: &Fx) -> bool {
    fx.must(&["gate", "show", "plan", "--json"]).json()["approved"] == true
}

fn refused_as_other_page(fx: &Fx, sentence: &str, about: &str) {
    press(fx, sentence);
    let o = word(fx, sentence);
    assert!(o.code == 2 && o.all().contains("another page than the one of this gate"), "{about}: {}", o.all());
    assert!(!is_approved(fx), "{about}");
}

#[test]
fn the_engine_knows_which_article_was_checked_and_warns_without_a_report() {
    let fx = design();
    built(&fx, ARTICLE, &[]);
    let said = fx.must(&SET).stdout;
    assert!(said.contains("Checked article") && said.contains("Warning: no report") && said.contains("no buttons"), "{said}");
    let shown = fx.must(&["gate", "show", "plan"]).stdout;
    assert!(shown.contains(URL) && shown.contains("Checked article") && shown.contains("Warning: no report"), "{shown}");
    fs::write(fx.root.join("found.txt"), "Nothing wrong in the two points. The print was not looked at.").unwrap();
    let report = fx.root.join("found.txt").display().to_string();
    built(&fx, &format!("{ARTICLE}<div data-kit=\"report\"></div>"), &["--report", &report]);
    let v = fx.must(&[&SET[..], &["--json"]].concat()).json();
    let page = fs::read(fx.root.join("out/fast/index.html")).unwrap();
    assert_eq!((&v["report"], &v["page_hash"]), (&json!(true), &json!(bf::util::sha256_hex(&page))));
    // A yes in the chat is about the article that is linked, and the log says which.
    assert_eq!(fx.human("Yes, build it.").code, 0);
    let o = word(&fx, "Yes, build it.");
    assert_eq!(o.code, 0, "{}", o.all());
    // The line is as true of a typed yes as of a press: it names the page, and not where the yes was given.
    let shown = fx.must(&["gate", "show", "plan"]).stdout;
    assert!(shown.contains("the page of this gate was the article with page") && !shown.contains("given on the article"), "{shown}");
    let row = fx.must(&["gate", "show", "plan", "--json"]).json();
    assert_eq!((&row["approved_page_hash"], &row["report"]), (&v["page_hash"], &json!(true)));
    // The gate's own page is linked as before, and the engine says that it was told of no check.
    fx.must(&["page", "set", "gate-plan", URL]);
    let shown = fx.must(&["gate", "show", "plan"]).stdout;
    assert!(shown.contains("Page not checked") && !shown.contains("Checked article"), "{shown}");
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn an_article_that_is_not_the_checked_one_is_refused() {
    let fx = design();
    let no = |about: &str| {
        let o = fx.refused(&SET);
        assert!(o.all().contains(about), "{about}: {}", o.all());
    };
    no("does not hold both files");
    let (ok, _) = build(&fx, "<title>Half</title><p data-point=\"speed\">Fast.</p>", &["--draft"]);
    assert!(ok);
    no("does not hold both files");
    built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
    let file = fx.root.join("out/fast/index.html");
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, good.replace("You do not wait", "You wait")).unwrap();
    no("was changed afterwards");
    fs::write(&file, &good).unwrap();
    fx.must(&SET);
    // The hash in the manifest can be mended by hand. The name in the sentence of a button is then still that of the other file.
    let edited = good.replace("You do not wait", "You wait");
    fs::write(&file, &edited).unwrap();
    let of = fx.root.join("out/fast/manifest.json");
    let mut manifest: Value = serde_json::from_str(&fs::read_to_string(&of).unwrap()).unwrap();
    manifest["page_hash"] = json!(bf::util::sha256_hex(edited.as_bytes()));
    fs::write(&of, manifest.to_string()).unwrap();
    no("send other sentences");
    built(&fx, ARTICLE, &[]);
    records(&fx, &DESIGN.replace("a second", "two seconds"));
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    no("built from other data");
    fx.refused(&["page", "set", "gate-other", URL, "--built", "out/fast"]);
    fx.refused(&["page", "set", "gate-plan", "http://example.com/x", "--built", "out/fast"]);
    fx.refused(&["page", "set", "gate-plan", "--chat", "--built", "out/fast"]);
    fx.refused(&["page", "set", "gate-plan", URL, "--built"]);
}

#[test]
fn a_press_on_the_checked_article_answers_the_gate() {
    for approves in [true, false] {
        let fx = design();
        built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
        let said = fx.must(&SET).stdout;
        assert!(!said.contains("no buttons"), "{said}");
        let (yes, no) = buttons(&fx);
        assert!(yes.contains(", round 1, page ") && yes.contains(", content "), "{yes}");
        if approves {
            press(&fx, &yes);
            let o = word(&fx, &yes);
            assert_eq!(o.code, 0, "{}", o.all());
            assert!(is_approved(&fx));
            let shown = fx.must(&["gate", "show", "plan"]).stdout;
            assert!(shown.contains("the page of this gate was the article with page"), "{shown}");
        } else {
            let with_note = format!("{no}\nNote: Name the printer.");
            press(&fx, &with_note);
            let o = word(&fx, &no);
            assert!(o.code == 2 && o.all().contains("pressed Reject"), "{}", o.all());
            assert!(!is_approved(&fx));
        }
        assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    }
}

#[test]
fn an_old_an_edited_and_an_unrecorded_article_approve_nothing() {
    let fx = design();
    let page = format!("{ARTICLE}{BUTTONS}");
    built(&fx, &page, &[]);
    fx.must(&["page", "set", "gate-plan", URL]);
    let (first, _) = buttons(&fx);
    refused_as_other_page(&fx, &first, "built and not recorded");
    // The press came before the page was recorded.
    fx.must(&SET);
    let o = word(&fx, &first);
    assert!(o.code == 2 && !is_approved(&fx), "{}", o.all());
    built(&fx, &page.replace("You do not wait", "Nobody waits"), &[]);
    let (second, _) = buttons(&fx);
    assert_ne!(first, second);
    refused_as_other_page(&fx, &second, "edited, built and not recorded");
    fx.must(&SET);
    refused_as_other_page(&fx, &first, "the article before the edit");
    records(&fx, &DESIGN.replace("a second", "two seconds"));
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    fx.must(&["page", "set", "gate-plan", URL]);
    refused_as_other_page(&fx, &second, "the round before");
    built(&fx, &page, &[]);
    fx.must(&SET);
    let (now, _) = buttons(&fx);
    // Another page that is linked later takes its place.
    fx.must(&["page", "set", "gate-plan", URL]);
    refused_as_other_page(&fx, &now, "no longer the page that is linked");
    fx.must(&SET);
    press(&fx, &now);
    let o = word(&fx, &now);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(is_approved(&fx));
}

#[test]
fn the_buttons_stand_only_where_they_can_count() {
    let fx = design();
    let all = "<div data-kit=\"everything\"></div>";
    let refused = |html: &str, about: &str| {
        let (ok, said) = build(&fx, html, &[]);
        assert!(!ok && said.contains(about), "{about}: {said}");
    };
    refused(&format!("{ARTICLE}{BUTTONS}{BUTTONS}"), "at 2 places");
    refused(&format!("{ARTICLE}{BUTTONS}").replace(all, ""), "place for all of the data file");
    refused(&format!("{ARTICLE}{BUTTONS}<script>let a = 1</script>"), "holds a script");
    refused(&format!("{ARTICLE}<a href=\"#speed\"><div data-kit=\"gate\"></div></a>"), "on or in <a>");
    refused(&format!("{ARTICLE}<div data-kit=\"gate\">Yes</div>"), "holds something already");
    refused(&format!("{ARTICLE}<div data-kit=\"report\"></div>"), "no report was given");
    let (yes, report) = {
        built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
        (buttons(&fx).0, fx.root.join("found.txt"))
    };
    let flag = report.display().to_string();
    for (text, about) in [(yes.as_str(), "answers a gate"), (" \n", "is empty")] {
        fs::write(&report, text).unwrap();
        let (ok, said) = build(&fx, &format!("{ARTICLE}<div data-kit=\"report\"></div>"), &["--report", &flag]);
        assert!(!ok && said.contains(about), "{said}");
    }
    let (ok, said) = build(&fx, &format!("{ARTICLE}{BUTTONS}"), &["--draft"]);
    let preview = fs::read_to_string(fx.root.join("out/fast/preview.html")).unwrap();
    assert!(ok && !preview.contains("I approve the "), "a draft sends nothing: {said}");
}

/// What was refused as stale stays so, also when the same article is linked again afterwards.
#[test]
fn a_press_counts_by_the_page_that_was_linked_when_it_came() {
    let fx = design();
    built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
    let (yes, _) = buttons(&fx);
    fx.must(&SET);
    fx.must(&["page", "set", "gate-plan", URL]);
    refused_as_other_page(&fx, &yes, "another page is linked");
    fx.must(&SET);
    let o = word(&fx, &yes);
    assert!(o.code == 2 && o.all().contains("another page than the one of this gate"), "{}", o.all());
    assert!(!is_approved(&fx));
    // A press while it is linked counts, also when the same article is linked again before the press is recorded.
    press(&fx, &yes);
    fx.must(&SET);
    let o = word(&fx, &yes);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(is_approved(&fx));
}

pub fn data(fx: &Fx, name: &str) -> PathBuf {
    fx.project().records_dir().parent().unwrap().join("data").join(name)
}

pub fn yes(fx: &Fx) -> String {
    let said = "Yes, build it.";
    assert_eq!(fx.human(said).code, 0);
    let o = word(fx, said);
    assert_eq!(o.code, 0, "{}", o.all());
    o.all()
}

fn by(agent: &str, agent_type: &str) -> Result<Caller, Lack> {
    let of = |s: &str| s.to_string();
    Ok(Caller { session: of("main"), agent: of(agent), agent_type: of(agent_type) })
}

pub fn open_again(fx: &Fx, records_text: &str) -> (Value, String) {
    records(fx, records_text);
    judged_a_fix(fx, &fx.project());
    let said = fx.must(&["gate", "open", "plan", "--kind", "design"]).all();
    let text = fs::read_to_string(data(fx, "gate-plan.json")).unwrap();
    (serde_json::from_str(&text).unwrap(), said)
}

/// The judge calls the edit of N-1 a fix, when one waits for a verdict.
fn judged_a_fix(fx: &Fx, p: &bf::store::Project) {
    // An approved promise that was edited needs the judge first.
    let role = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/agents/judge.md");
    let agents = fx.root.join(".claude/agents");
    fs::create_dir_all(&agents).unwrap();
    fs::copy(role, agents.join("judge.md")).unwrap();
    if let Ok(asked) = verdict::ask(&mut Cx::new(p), &by("", "")) {
        verdict::give(&mut Cx::new(p), &by("judge-1", "judge"), &asked.token, "- N-1 | fix | Wording.").unwrap();
    }
}

fn kit(fx: &Fx) -> Value {
    let html = fs::read_to_string(fx.root.join("out/fast/index.html")).unwrap();
    let from = html.split_once("id=\"kit-data\">").unwrap().1;
    serde_json::from_str(from.split_once("</script>").unwrap().0).unwrap()
}

#[test]
fn the_page_of_a_yes_is_kept_and_the_next_article_is_compared_with_it() {
    let fx = design();
    built(&fx, &format!("{ARTICLE}<p data-point=\"ink\" data-title=\"Ink\">It saves ink.</p>"), &[]);
    let manifest = fs::read(fx.root.join("out/fast/manifest.json")).unwrap();
    fx.must(&SET);
    assert!(!data(&fx, "approved-gate-plan.json").exists(), "nothing is approved yet");
    // A round that was shown and got no yes is nothing to compare with.
    let (d, _) = open_again(&fx, DESIGN);
    assert!(d.get("approved_page").is_none(), "{d}");
    built(&fx, &format!("{ARTICLE}<p data-point=\"ink\" data-title=\"Ink\">It saves ink.</p>"), &[]);
    assert!(kit(&fx).get("yes").is_none());
    let manifest_2 = fs::read(fx.root.join("out/fast/manifest.json")).unwrap();
    assert_ne!(manifest, manifest_2);
    fx.must(&SET);
    // What is built after the link and never recorded is not what the yes was given on.
    built(&fx, &ARTICLE.replace("You do not wait", "Nobody waits"), &[]);
    assert!(!yes(&fx).contains("could not be kept"));
    assert_eq!(fs::read(data(&fx, "approved-gate-plan.json")).unwrap(), manifest_2);

    let two = DESIGN.replace("a second", "two seconds");
    let (d, _) = open_again(&fx, &two);
    let hash = bf::util::sha256_hex(&manifest_2);
    assert_eq!(d["approved_page"], json!({"file": "approved-gate-plan.json", "sha256": hash}));
    built(&fx, &format!("{}<p data-point=\"new\">A new one.</p>", ARTICLE.replace("One sheet", "Half a sheet")), &[]);
    let since = kit(&fx)["yes"].clone();
    assert_eq!((&since["new"], &since["gone"]), (&json!(["new"]), &json!(["Ink"])));
    assert_eq!(since["points"], json!({"paper": {"text": "One sheet is enough."}}));
    // The judge called the edit of N-1 a fix, so the point that rests on it is no changed one, and the edit is in the line of the fixes.
    assert_eq!((&since["fixes"], &since["corrected"]), (&json!(["N-1"]), &json!(["speed"])));
    assert_eq!(since["entries"], json!({"N-1": "The page loads in a second."}));
    // Two rounds without a yes later it is still the page of the last yes.
    fx.must(&SET);
    let (d, _) = open_again(&fx, &two);
    assert_eq!(d["approved_page"]["sha256"], json!(hash));
    // The yes of a round with no article of its own is about none, and the one before is no longer the last.
    fx.must(&["page", "set", "gate-plan", URL]);
    yes(&fx);
    let (d, _) = open_again(&fx, DESIGN);
    assert_eq!(d["approved_page"], json!({"none": "no_article"}));
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

/// A promise with lines under it, as most have: a fix is known by the fingerprint of the whole text.
#[test]
fn a_fix_of_a_promise_with_lines_under_it_changes_no_point() {
    const LINES: &str = "  why: Nobody waits longer.\n  It counts from the press.\n- N-2";
    let first = DESIGN.replace("- N-2", LINES);
    let sentence = first.replace("a second", "one second");
    let reason = sentence.replace("Nobody waits longer", "Nobody waits for longer");
    for now in [&sentence, &reason.replace("one second", "a second"), &reason] {
        let fx = design();
        open_again(&fx, &first);
        built(&fx, ARTICLE, &[]);
        fx.must(&SET);
        yes(&fx);
        let (d, _) = open_again(&fx, now);
        assert!(d.to_string().contains("The page loads in a second.\\n  why: Nobody waits longer."), "{d}");
        built(&fx, ARTICLE, &[]);
        let since = kit(&fx)["yes"].clone();
        assert_eq!((&since["fixes"], &since["corrected"], &since["points"]), (&json!(["N-1"]), &json!(["speed"]), &json!({})), "{now}");
    }
}

/// The yes on the article is older than a change of a line under the promise, which was approved in the chat. A fix after it does not hide that change.
#[test]
fn a_fix_after_an_approved_change_of_a_line_under_a_promise_is_shown_as_a_change() {
    let first = DESIGN.replace("- N-2", "  why: At most 500 visits.\n- N-2");
    let changed = first.replace("500", "5");
    let fixed = changed.replace("a second", "one second");
    let fx = design();
    open_again(&fx, &first);
    built(&fx, ARTICLE, &[]);
    fx.must(&SET);
    yes(&fx);
    let p = fx.project();
    for (text, verdict) in [(&changed, "change"), (&fixed, "fix")] {
        records(&fx, text);
        let asked = verdict::ask(&mut Cx::new(&p), &by("", "")).unwrap();
        verdict::give(&mut Cx::new(&p), &by("judge-1", "judge"), &asked.token, &format!("- N-1 | {verdict} | Because.")).unwrap();
        if verdict == "change" {
            fx.shows(&["next"]);
            let said = "I approve the change of N-1.";
            assert_eq!(fx.human(said).code, 0);
            fx.must(&["word", "--quote", said, "--change", "N-1"]);
        }
    }
    let (d, _) = open_again(&fx, &fixed);
    assert!(d.to_string().contains("\"fix-N-1-"), "{d}");
    built(&fx, ARTICLE, &[]);
    let since = kit(&fx)["yes"].clone();
    assert_eq!((&since["fixes"], &since["points"]), (&json!([]), &json!({"speed": {"moved": ["N-1"]}})), "{since}");
}

#[test]
fn a_press_keeps_the_page_too_and_the_buttons_of_the_next_round_fit_its_data() {
    let fx = design();
    built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
    fx.must(&SET);
    let (sentence, _) = buttons(&fx);
    press(&fx, &sentence);
    let o = word(&fx, &sentence);
    assert_eq!(o.code, 0, "{}", o.all());
    open_again(&fx, &DESIGN.replace("a second", "two seconds"));
    built(&fx, &format!("{ARTICLE}{BUTTONS}"), &[]);
    let since = kit(&fx)["yes"].clone();
    assert_eq!((&since["points"], &since["fixes"], &since["corrected"]), (&json!({}), &json!(["N-1"]), &json!(["speed"])));
    fx.must(&SET);
    let (sentence, _) = buttons(&fx);
    press(&fx, &sentence);
    let o = word(&fx, &sentence);
    assert_eq!(o.code, 0, "{}", o.all());
    assert!(is_approved(&fx));
}

#[test]
fn a_manifest_that_is_not_the_one_of_the_yes_is_not_used_and_that_is_said() {
    let fx = design();
    built(&fx, ARTICLE, &[]);
    fx.must(&SET);
    yes(&fx);
    let file = data(&fx, "approved-gate-plan.json");
    let good = fs::read_to_string(&file).unwrap();
    fs::write(&file, good.replace("One sheet", "Ten sheets")).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert!(d["approved_page"] == json!({"none": "lost"}) && said.contains("marks nothing as changed"), "{said}");
    fs::write(&file, &good).unwrap();
    let (d, said) = open_again(&fx, DESIGN);
    assert!(d["approved_page"]["file"].is_string() && !said.contains("marks nothing as changed"), "{said}");
    // It goes after the gate was opened: the tool says so, builds, and marks nothing.
    fs::remove_file(&file).unwrap();
    let (ok, said) = build(&fx, &ARTICLE.replace("One sheet", "Half a sheet"), &[]);
    assert!(ok && said.contains("nothing is marked as changed since. Put the file back"), "{said}");
    assert!(kit(&fx).get("yes").is_none() && kit(&fx)["noCompare"] == "noManifest");
    // What was kept for the yes is gone before it is recorded.
    fx.must(&SET);
    assert_eq!(fx.human("Yes, build it.").code, 0);
    fs::remove_file(data(&fx, "linked-gate-plan.json")).unwrap();
    let o = word(&fx, "Yes, build it.");
    assert!(o.code == 0 && o.all().contains("could not be kept"), "{}", o.all());
    let (d, said) = open_again(&fx, DESIGN);
    assert!(d["approved_page"] == json!({"none": "lost"}) && !said.contains("marks nothing as changed"), "{said}");
    built(&fx, ARTICLE, &[]);
    assert_eq!(kit(&fx)["noCompare"], "noManifest");
}

#[test]
fn a_mark_that_stood_on_the_approved_article_is_named_and_a_new_one_is_not() {
    let fx = design();
    let one = ARTICLE.replace("You do not wait.", "You <ins>do not</ins> wait.");
    built(&fx, &one, &[]);
    fx.must(&SET);
    yes(&fx);
    open_again(&fx, DESIGN);
    let two = one.replace("One sheet is enough.", "<del>One sheet</del> <ins>Half a sheet</ins> is enough.");
    let (ok, said) = build(&fx, &two, &[]);
    assert!(ok && said.contains("stood there at the last yes already") && said.contains("1 changed: paper"), "{said}");
    let since = kit(&fx)["yes"].clone();
    assert_eq!(since["marks"], json!({"speed": [["ins", "do not"]]}));
    assert_eq!(since["points"], json!({"paper": {"text": "One sheet is enough."}}));
}

pub fn own_page(fx: &Fx) {
    fx.must(&["page", "set", "gate-plan", "https://example.com/pages/own"]);
}

/// Build this article, record it and give its manifest.
pub fn recorded(fx: &Fx, html: &str) -> String {
    built(fx, html, &[]);
    fx.must(&SET);
    fs::read_to_string(fx.root.join("out/fast/manifest.json")).unwrap()
}

fn kept(fx: &Fx) -> Option<String> {
    fs::read_to_string(data(fx, "approved-gate-plan.json")).ok()
}

/// What the buttons of the gate's own page send.
fn own_button(fx: &Fx) -> String {
    let d: Value = serde_json::from_str(&fs::read_to_string(data(fx, "gate-plan.json")).unwrap()).unwrap();
    d["press"]["approve"].as_str().unwrap().to_string()
}

pub fn takes(fx: &Fx, sentence: &str) {
    let o = word(fx, sentence);
    assert!(o.code == 0 && !o.all().contains("could not be kept"), "{}", o.all());
}

#[test]
fn the_article_of_the_round_is_kept_wherever_the_yes_is_given() {
    type Then = fn(&Fx);
    let ways: [(&str, Then); 5] = [
        ("words in the chat, the article is linked", |_| {}),
        ("words in the chat, the own page is linked after it", own_page),
        ("words in the chat, the text was shown there after it", |fx| {
            fx.must(&["page", "set", "gate-plan", "--chat"]);
        }),
        ("a press on the own page, the article is linked", |_| {}),
        ("a press on the own page, which is linked after it", own_page),
    ];
    for (way, then) in ways {
        let fx = design();
        let article = recorded(&fx, ARTICLE);
        then(&fx);
        let sentence = match way.starts_with("a press") {
            true => own_button(&fx),
            false => "Yes, build it.".to_string(),
        };
        match way.starts_with("a press") {
            true => press(&fx, &sentence),
            false => assert_eq!(fx.human(&sentence).code, 0),
        }
        takes(&fx, &sentence);
        assert_eq!(kept(&fx).as_deref(), Some(article.as_str()), "{way}");
        let (d, _) = open_again(&fx, DESIGN);
        assert!(d["approved_page"]["file"].is_string(), "{way}: {d}");
        built(&fx, &ARTICLE.replace("One sheet", "Half a sheet"), &[]);
        let k = kit(&fx);
        assert_eq!(k["yes"]["points"], json!({"paper": {"text": "One sheet is enough."}}), "{way}");
        assert!(k.get("noCompare").is_none(), "{way}");
        assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
    }
}

#[test]
fn a_link_between_the_yes_and_its_record_changes_nothing_of_what_is_kept() {
    let one = |fx: &Fx| recorded(fx, &ARTICLE.replace("One sheet", "Half a sheet"));
    let two = |fx: &Fx| recorded(fx, &ARTICLE.replace("One sheet", "Two sheets"));
    let held = |fx: &Fx| {
        let v: Value = serde_json::from_str(&fs::read_to_string(data(fx, "linked-gate-plan.json")).unwrap()).unwrap();
        v["manifests"].as_array().unwrap().len()
    };
    let fx = design();
    // An article that nobody has said a word about is not kept beside the next one.
    one(&fx);
    let article = recorded(&fx, ARTICLE);
    assert_eq!(held(&fx), 1);
    assert_eq!(fx.human("Yes, build it.").code, 0);
    one(&fx);
    let last = two(&fx);
    assert_eq!(held(&fx), 2);
    own_page(&fx);
    takes(&fx, "Yes, build it.");
    assert_eq!(kept(&fx).as_deref(), Some(article.as_str()));
    assert_ne!(article, last);
    // The same with the own page linked alone in between.
    let fx = design();
    let article = recorded(&fx, ARTICLE);
    assert_eq!(fx.human("Yes, build it.").code, 0);
    own_page(&fx);
    takes(&fx, "Yes, build it.");
    assert_eq!(kept(&fx).as_deref(), Some(article.as_str()));
}

#[test]
fn a_yes_that_was_about_no_article_keeps_none_and_the_next_page_says_why() {
    // The article came after the human had spoken, in words and by a press on the own page.
    for pressed in [false, true] {
        let fx = design();
        own_page(&fx);
        let sentence = match pressed {
            true => own_button(&fx),
            false => "Yes, build it.".to_string(),
        };
        match pressed {
            true => press(&fx, &sentence),
            false => assert_eq!(fx.human(&sentence).code, 0),
        }
        recorded(&fx, ARTICLE);
        takes(&fx, &sentence);
        assert_eq!(kept(&fx), None);
        let (d, _) = open_again(&fx, DESIGN);
        assert_eq!(d["approved_page"], json!({"none": "no_article"}));
        let (ok, said) = build(&fx, ARTICLE, &[]);
        assert!(ok && said.contains("nothing to compare with"), "{said}");
        assert!(kit(&fx)["noCompare"] == "noArticle" && kit(&fx).get("yes").is_none());
    }
    // The article is one of the round before, and the yes is to the next round, which has none.
    let fx = design();
    recorded(&fx, ARTICLE);
    open_again(&fx, DESIGN);
    own_page(&fx);
    yes(&fx);
    assert_eq!(kept(&fx), None);
    let (d, _) = open_again(&fx, DESIGN);
    assert_eq!(d["approved_page"], json!({"none": "no_article"}));
    // The gate's own page is built from that data as before.
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page/build.py");
    let mut run = Command::new("python3");
    run.arg("-I").arg(tool).arg(data(&fx, "gate-plan.json")).arg("--out").arg(fx.root.join("own"));
    let o = run.output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// The data of round 2 was written before the yes to round 2, whatever it says of the yes to round 1.
#[test]
fn a_page_built_again_after_the_yes_to_its_own_round_says_nothing_of_the_yes_before() {
    for before in ["an article", "no article", "lost"] {
        let fx = design();
        match before {
            "no article" => own_page(&fx),
            _ => {
                recorded(&fx, ARTICLE);
            }
        }
        yes(&fx);
        if before == "lost" {
            fs::remove_file(data(&fx, "approved-gate-plan.json")).unwrap();
        }
        open_again(&fx, DESIGN);
        recorded(&fx, &ARTICLE.replace("One sheet", "Half a sheet"));
        assert_eq!(kit(&fx).get("noCompare").is_some(), before != "an article", "{before}");
        yes(&fx);
        let (ok, said) = build(&fx, ARTICLE, &[]);
        assert!(ok && said.contains("came to this very round"), "{before}: {said}");
        assert!(kit(&fx).get("noCompare").is_none() && kit(&fx).get("yes").is_none(), "{before}");
    }
}

/// A file with one manifest and no list is what the engine wrote before it kept several.
#[test]
fn a_linked_manifest_as_an_engine_from_before_wrote_it_is_read() {
    for relinked in [false, true] {
        let fx = design();
        let article = recorded(&fx, ARTICLE);
        fs::write(data(&fx, "linked-gate-plan.json"), &article).unwrap();
        assert_eq!(fx.human("Yes, build it.").code, 0);
        if relinked {
            recorded(&fx, &ARTICLE.replace("One sheet", "Two sheets"));
        }
        takes(&fx, "Yes, build it.");
        assert_eq!(kept(&fx).as_deref(), Some(article.as_str()));
    }
}

/// An addition after the yes: the page says so and has no button, the yes stays, and what it was about stays what the next round is held against.
#[test]
fn an_addition_after_the_yes_is_marked_against_it_and_takes_nothing_back() {
    let fx = design();
    let page = format!("{ARTICLE}{BUTTONS}");
    let (ok, said) = build(&fx, &page, &["--added"]);
    assert!(!ok && said.contains("No yes to an article of this data file"), "{said}");
    let approved = recorded(&fx, &page);
    yes(&fx);
    let (ok, said) = build(&fx, &page, &["--added"]);
    assert!(!ok && said.contains("No point of the page differs"), "{said}");
    // Without the flag it is taken as before, and the answer names the flag.
    let plain = page.replace("You do not wait", "Nobody waits");
    built(&fx, &plain, &[]);
    let said = fx.must(&SET).stdout;
    assert!(said.contains("with `--added`"), "{said}");
    // That was version 2, so the next two are 3 and 4, and the same words built again stay what they are.
    let with = |more: &str| format!("{plain}<p data-point=\"ink\">It saves ink.</p>{more}");
    for (html, n) in [(with(""), 3), (with(""), 3), (with("<p data-point=\"dark\">It has a dark look.</p>"), 4)] {
        built(&fx, &html, &["--added"]);
        let said = fx.must(&SET).stdout;
        assert!(!said.contains("--added") && !said.contains("no buttons"), "{said}");
        let k = kit(&fx);
        assert_eq!((&k["added"]["n"], &k["versions"]["n"], k.get("press")), (&json!(n), &json!(n), None));
        assert_eq!(k["yes"]["points"], json!({"speed": {"text": "You do not wait."}}));
    }
    let k = kit(&fx);
    let came: Vec<_> = k["versions"]["steps"].as_array().unwrap().iter().map(|s| (s["v"].clone(), s["new"].clone())).collect();
    assert_eq!(came, [(json!(2), json!([])), (json!(3), json!(["ink"])), (json!(4), json!(["dark"]))]);
    let log = fs::read_to_string(fx.project().layout.log_file()).unwrap();
    let turn = log.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()).rfind(|l| l["kind"] == "human.turn").unwrap();
    assert_eq!(k["added"]["at"], turn["at"]);
    assert!(is_approved(&fx) && !log.contains("added/1"));
    assert_eq!(kept(&fx).as_deref(), Some(approved.as_str()));
    let (d, _) = open_again(&fx, DESIGN);
    assert_eq!(d["approved_page"]["sha256"], json!(bf::util::sha256_hex(approved.as_bytes())));
    assert_eq!(fx.bf(&["log", "--verify"]).code, 0);
}

#[test]
fn an_addition_is_refused_once_a_promise_moved_and_a_fix_moves_none() {
    let fx = design();
    recorded(&fx, ARTICLE);
    yes(&fx);
    let more = format!("{ARTICLE}<p data-point=\"ink\">It saves ink.</p>");
    let new = format!("{DESIGN}- N-3 | promise | It saves ink.\n");
    let gone = DESIGN.replace("- N-2 | promise | It prints on one sheet.\n", "");
    built(&fx, &more, &["--added"]);
    for (now, id) in [(DESIGN.replace("a second", "two seconds"), "N-1"), (gone, "N-2"), (new, "N-3")] {
        records(&fx, &now);
        let said = fx.refused(&SET).all();
        assert!(said.contains(&format!("was about: {id}\n")) || said.contains(&format!("was about: {id}.")), "{id}: {said}");
        assert!(said.contains("bf gate open plan") && is_approved(&fx), "{said}");
        let (ok, said) = build(&fx, &more, &["--added"]);
        assert!(!ok && said.contains(&format!("was about: {id}\n")), "{said}");
    }
    built(&fx, &more, &[]);
    let said = fx.must(&SET).stdout;
    assert!(said.contains("was about: N-3.") && !said.contains("--added"), "{said}");
    // The judge called the edit a fix.
    let p = fx.project();
    records(&fx, &DESIGN.replace("a second", "one second"));
    let (ok, said) = build(&fx, &more, &["--added"]);
    assert!(!ok && said.contains("bf verdict ask"), "{said}");
    judged_a_fix(&fx, &p);
    built(&fx, &more, &["--added"]);
    fx.must(&SET);
    // A strict judge takes every edit for a change, here and there.
    fx.must(&["judge", "mode", "strict"]);
    let (ok, said) = build(&fx, &more, &["--added"]);
    assert!(!ok && said.contains("was about: N-1\n") && fx.refused(&SET).all().contains("was about: N-1"), "{said}");
}

/// A promise of another record is none of this page only while its very text has a yes through the gate that showed it.
#[test]
fn a_promise_that_another_gate_showed_counts_by_its_yes() {
    let fx = design();
    recorded(&fx, ARTICLE);
    yes(&fx);
    let more = format!("{ARTICLE}<p data-point=\"ink\">It saves ink.</p>");
    built(&fx, &more, &["--added"]);
    let side = fx.project().records_dir().join("side.md");
    let is_taken = |about: &str, takes: bool| {
        let (ok, said) = build(&fx, &more, &["--added"]);
        assert!(ok == takes && (ok || said.contains("was about: N-3\n")), "{about}: {said}");
        let o = fx.bf(&SET);
        assert!((o.code == 0) == takes && (takes || o.all().contains("was about: N-3")), "{about}: {}", o.all());
    };
    fs::write(&side, "# Side\n\n- N-3 | promise | It saves ink.\n").unwrap();
    is_taken("never shown", false);
    fx.must(&["gate", "open", "side", "--kind", "design"]);
    is_taken("opened and not linked", false);
    fx.must(&["page", "set", "gate-side", URL]);
    is_taken("linked and not approved", false);
    assert_eq!(fx.human("Yes, the ink too.").code, 0);
    fx.must(&["word", "--quote", "Yes, the ink too.", "--gate", "side"]);
    is_taken("approved", true);
    fs::write(&side, "# Side\n\n- N-3 | promise | It wastes ink.\n").unwrap();
    is_taken("edited after that yes", false);
}

#[test]
fn links_of_the_same_words_are_one_version_and_a_page_without_news_says_changed() {
    let fx = design();
    recorded(&fx, &format!("{ARTICLE}<div data-kit=\"gate\"></div>"));
    yes(&fx);
    let found = fx.root.join("found.txt");
    let flag = found.display().to_string();
    let more = format!("{ARTICLE}<p data-point=\"ink\">It saves ink.</p><div data-kit=\"report\"></div>");
    for n in 1..4 {
        fs::write(&found, format!("Nothing wrong, reading {n}.")).unwrap();
        built(&fx, &more, &["--added", "--report", &flag]);
        fx.must(&SET);
        assert_eq!(kit(&fx)["added"]["n"], 2);
    }
    let html = ARTICLE.replace("You do not wait", "You wait").replace("<p data-point=\"paper\" data-promise=\"N-2\">One sheet is enough.</p>", "<p data-point=\"sheet\" data-promise=\"N-2\">One sheet.</p>");
    built(&fx, &html, &["--added"]);
    let k = kit(&fx)["added"].clone();
    assert_eq!((&k["n"], &k["changed"], &k["gone"]), (&json!(3), &json!(["speed"]), &json!(["One sheet is enough."])));
}

/// The page tool reads the promises of the records itself. It has to find the fingerprints that the engine finds, in every shape that a record can have.
#[test]
fn the_page_tool_takes_the_fingerprints_that_the_engine_takes() {
    const SHAPES: &str = "# T\napprove: Rule, other, Ärger\nchanges:\n- A-0 | promise | no item\n  more\n\n- H-1 | promise | In the head.\n  why: x\n\nwho: me\n\n## S\nnote: a | b\n\
- N-1 | Promise |  Ünicode   and | a bar. \r\n    quote:  hi\n      - X-1 | promise | copied\n\n      more: of it\n    state: open\n      still: state\n  Plain words: here\n  link: b\n  link: a\n\n\
  after-a-gap: yes\n### G\n- N-2 | rule | Two.\n  code: a\n      b\n- C-1 | context | None.\n  x: y\n\nProse.\n\n- N-3 | OTHER | Three: a.\n  a-name-that-is-far-too-long: z\n- N-4 | ärger | Another kind.\n- N-5 | ÄRger | One\u{1c}word and\u{a0}two.\n";
    let fx = Fx::light_intent();
    records(&fx, SHAPES);
    let below = fx.project().records_dir().join("more/.hidden");
    fs::create_dir_all(&below).unwrap();
    fs::write(below.join("no.md"), "- Z-1 | promise | Hidden.\n").unwrap();
    fs::write(below.parent().unwrap().join("two.md"), "## S\n- M-1 | promise | Below.\n- M-2 | rule | Not named here.\n").unwrap();
    fx.must(&["gate", "open", "plan", "--kind", "design"]);
    let d: Value = serde_json::from_str(&fs::read_to_string(data(&fx, "gate-plan.json")).unwrap()).unwrap();
    assert_eq!(d["fingerprints"].as_object().unwrap().len(), 6);
    let tool = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/page");
    let code = "import json, sys; sys.path.insert(0, sys.argv[1]); import article; print(json.dumps(article.promises_in(sys.argv[2])))";
    let o = Command::new("python3").args(["-I", "-B", "-c", code]).arg(tool).arg(fx.project().records_dir()).output().unwrap();
    let found: Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&o.stderr)));
    assert_eq!(found, d["fingerprints"]);
}
