//! C-1, C-13, R-2, T-7, TH-2, TH-10: the page build step joins the shell, the parts, the tokens and the strings into
//! the one page template, gives the same bytes every time, fails a check when the page differs, escapes the strings
//! block as page data is, and the harness installs the joined page.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn live() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn read(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    let st = Command::new("cp")
        .arg("-R")
        .arg(from)
        .arg(to)
        .status()
        .unwrap();
    assert!(st.success());
}

/// A copy of what the build step reads and writes, so a test can change a source without touching the live files:
/// `views/` and the panel's tokens module. The copy's own `build.py` works on the copy.
fn sandbox() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::TempDir::new().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("copy");
    fs::create_dir_all(root.join("harness/claude/panel")).unwrap();
    copy_dir(&live().join("views"), &root);
    copy_dir(
        &live().join("harness/claude/panel/src"),
        &root.join("harness/claude/panel"),
    );
    (tmp, root)
}

fn build(root: &Path, args: &[&str]) -> Output {
    Command::new("python3")
        .arg(root.join("views/dev/build.py"))
        .args(args)
        .output()
        .expect("python3 is needed to run the build step")
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// The raw text of the strings block of a joined page.
fn strings_block(page: &str) -> String {
    let open = "<script type=\"application/json\" id=\"bf-strings\">";
    let i = page.find(open).expect("the page holds a strings block") + open.len();
    let j = page[i..].find("</script>").unwrap();
    page[i..i + j].to_string()
}

#[test]
fn the_check_passes_on_the_files_of_the_repository() {
    let o = build(&live(), &["--check"]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
}

#[test]
fn the_page_is_what_the_build_step_joins_and_two_builds_give_the_same_bytes() {
    let (_t, root) = sandbox();
    let (a, b) = (root.join("out-a"), root.join("out-b"));
    for d in [&a, &b] {
        let o = build(&root, &["--out", d.to_str().unwrap()]);
        assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    }
    for f in ["page.html", "strings.json"] {
        assert_eq!(fs::read(a.join(f)).unwrap(), fs::read(b.join(f)).unwrap());
    }
    assert_eq!(
        read(&a.join("page.html")),
        read(&live().join("views/templates/page.html")),
        "views/templates/page.html is not what the build step joins"
    );
    assert_eq!(
        read(&a.join("strings.json")),
        read(&live().join("views/contract/strings.json")),
        "views/contract/strings.json is not what the build step joins"
    );
    // writing into the other folder leaves the sources as they were
    assert_eq!(
        read(&root.join("views/templates/page.html")),
        read(&live().join("views/templates/page.html"))
    );
}

#[test]
fn the_check_exits_one_when_the_page_or_the_strings_differ() {
    let (_t, root) = sandbox();
    assert_eq!(build(&root, &["--check"]).status.code(), Some(0));
    let page = root.join("views/templates/page.html");
    let good = read(&page);
    fs::write(&page, format!("{good} ")).unwrap();
    let o = build(&root, &["--check"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("page.html is out of date"));
    fs::write(&page, good).unwrap();
    let strings = root.join("views/contract/strings.json");
    fs::write(&strings, "{}\n").unwrap();
    let o = build(&root, &["--check"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("strings.json is out of date"));
    // the plain run writes both back
    assert_eq!(build(&root, &[]).status.code(), Some(0));
    assert_eq!(build(&root, &["--check"]).status.code(), Some(0));
}

#[test]
fn a_comment_opener_in_a_string_is_escaped_in_the_block_and_given_back_by_the_parse() {
    let (_t, root) = sandbox();
    let value = "a <!-- b </script> c \u{2028} d \u{2029} e \"q\" \\ f";
    fs::write(
        root.join("views/contract/strings/zz-test.json"),
        serde_json::to_string(&serde_json::json!({ "test.opener": value })).unwrap(),
    )
    .unwrap();
    let out = root.join("out");
    let o = build(&root, &["--out", out.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0), "{}", text(&o));
    let page = read(&out.join("page.html"));
    let block = strings_block(&page);
    assert!(!block.contains("<!--"), "a literal comment opener is left");
    assert!(
        !block.contains("</"),
        "a literal closing-tag opener is left"
    );
    assert!(!block.contains('\u{2028}') && !block.contains('\u{2029}'));
    assert!(block.contains("<\\u0021--"));
    let parsed: Value = serde_json::from_str(&block).expect("the strings block is JSON");
    assert_eq!(parsed["test.opener"].as_str(), Some(value));
    // the joined strings file carries the value as written, and the page holds each marker once
    let joined: Value = serde_json::from_str(&read(&out.join("strings.json"))).unwrap();
    assert_eq!(joined["test.opener"].as_str(), Some(value));
    assert_eq!(page.matches("/*BF_DATA*/").count(), 1);
    assert!(!page.contains("/*PARTS*/"));
}

#[test]
fn a_key_in_two_files_a_marker_in_a_part_and_a_marker_in_a_string_are_refused() {
    let (_t, root) = sandbox();
    let out = root.join("out");
    let run = |root: &Path| build(root, &["--out", out.to_str().unwrap()]);

    let dup = root.join("views/contract/strings/zz-dup.json");
    fs::write(&dup, "{\"context.label\": \"Again\"}").unwrap();
    let o = run(&root);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("context.label"));
    fs::remove_file(&dup).unwrap();

    let s = root.join("views/contract/strings/zz-marker.json");
    for m in ["/*BF_DATA*/", "/*PARTS*/"] {
        fs::write(&s, format!("{{\"x\": \"a {m} b\"}}")).unwrap();
        let o = run(&root);
        assert_eq!(o.status.code(), Some(1), "{m}: {}", text(&o));
        assert!(text(&o).contains(m));
    }
    fs::remove_file(&s).unwrap();

    let p = root.join("views/templates/parts/zz-marker.html");
    for m in ["/*BF_DATA*/", "/*PARTS*/"] {
        fs::write(&p, format!("<script>\n// {m}\n</script>\n")).unwrap();
        let o = run(&root);
        assert_eq!(o.status.code(), Some(1), "{m}: {}", text(&o));
        assert!(text(&o).contains(m));
    }
    fs::remove_file(&p).unwrap();
    assert_eq!(run(&root).status.code(), Some(0));
}

#[test]
fn the_shared_parts_come_first_and_then_the_rest_by_name() {
    let (_t, root) = sandbox();
    let dir = root.join("views/templates/parts");
    for (name, tag) in [
        ("common-b", "CB"),
        ("common-a", "CA"),
        ("zz", "ZZ"),
        ("aa", "AA"),
    ] {
        fs::write(
            dir.join(format!("{name}.html")),
            format!("<!-- {tag} -->\n"),
        )
        .unwrap();
    }
    // a part goes into a page only through the page plan, so the plan names these four
    let plan_path = root.join("views/templates/page-parts.json");
    let mut plan: Value = serde_json::from_str(&read(&plan_path)).unwrap();
    plan["when"]["zz-test"] = serde_json::json!(["common-b", "common-a", "zz", "aa"]);
    fs::write(&plan_path, serde_json::to_string(&plan).unwrap()).unwrap();
    let out = root.join("out");
    assert_eq!(
        build(&root, &["--out", out.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    let page = read(&out.join("page.html"));
    let at = |t: &str| page.find(&format!("<!-- {t} -->")).unwrap();
    assert!(at("CA") < at("CB") && at("CB") < at("AA") && at("AA") < at("ZZ"));
    // every part comes before the page's own script, which starts the parts
    assert!(at("ZZ") < page.find("window.BF.start(").unwrap());
}

#[test]
fn the_shell_holds_the_frame_and_no_page_kind_and_the_parts_exist() {
    let shell = read(&live().join("views/templates/shell.html"));
    assert_eq!(shell.matches("/*PARTS*/").count(), 1);
    assert_eq!(shell.matches("/*BF_DATA*/").count(), 1);
    assert!(shell.contains("window.BF = "), "the part registry");
    assert!(shell.contains("id=\"bf-strings\""));
    // the shell calls the renderer the data's kind names, and compares no kind itself
    assert!(shell.contains("window.BF.spec(kind)"));
    assert!(!shell.contains("kind === '") && !shell.contains("kind !== '"));
    // the end space of D-51: aria-hidden, nothing focusable inside
    assert!(shell.contains("K.endSpace") && shell.contains("'aria-hidden': 'true'"));
    // no user-facing word is added by the build: the shell's words are the strings block's or the page data's
    let parts = live().join("views/templates/parts");
    for name in [
        "common-read",
        "common-records",
        "common-sections",
        "common-text",
        "gate-architecture",
        "gate",
        "gate-ui",
        "questions",
        "index",
        "ledger",
        "plan",
        "run",
        "checkpoint",
        "coverage",
        "report",
        "workspace",
        "space",
        "rules",
        "map",
        "amendment",
    ] {
        assert!(
            read(&parts.join(format!("{name}.html"))).contains(&format!("window.BF.part('{name}'")),
            "{name}"
        );
    }
    for name in [
        "gate",
        "architecture",
        "ui",
        "questions",
        "amendment",
        "map",
        "index",
        "ledger",
        "plan",
        "run",
        "checkpoint",
        "coverage",
        "report",
        "workspace",
        "space",
        "rules",
    ] {
        assert!(
            live()
                .join(format!("crates/bf/tests/page_{name}.rs"))
                .is_file(),
            "page_{name}.rs"
        );
    }
}

#[test]
fn the_page_makes_one_outside_request_the_font_stylesheet_with_no_referrer_and_no_script() {
    let page = read(&live().join("views/templates/page.html"));
    let links: Vec<&str> = page
        .match_indices("<link")
        .map(|(i, _)| &page[i..])
        .collect();
    assert_eq!(links.len(), 1, "one link element");
    let link = &links[0][..links[0].find('>').unwrap()];
    assert!(link.contains("rel=\"stylesheet\""));
    assert!(link.contains("referrerpolicy=\"no-referrer\""));
    assert!(link.contains("href=\"https://fonts.googleapis.com/"));
    assert!(!page.contains("<script src") && !page.contains("<script type=\"module\" src"));
    assert!(!page.contains("<img src=\"http") && !page.contains("@import"));
    assert!(!page.contains("fetch(") && !page.contains("XMLHttpRequest"));
}

#[test]
fn the_installed_copy_of_the_page_is_the_joined_page() {
    let tmp = tempfile::TempDir::new().unwrap();
    let base = fs::canonicalize(tmp.path()).unwrap();
    let copy = base.join("copy");
    fs::create_dir_all(copy.join("harness")).unwrap();
    fs::create_dir_all(copy.join("views")).unwrap();
    copy_dir(&live().join("harness/claude"), &copy.join("harness"));
    copy_dir(&live().join("views/templates"), &copy.join("views"));
    let project = base.join("proj");
    fs::create_dir_all(&project).unwrap();
    let g = Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(&project)
        .status()
        .unwrap();
    assert!(g.success());
    let o = Command::new("bash")
        .arg(copy.join("harness/claude/install.sh"))
        .arg(&project)
        .env("BF_STATE_HOME", base.join("state-home"))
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
    assert!(o.status.success(), "{}", text(&o));
    let installed = read(&project.join(".claude/skills/factory/page.html"));
    assert_eq!(installed, read(&live().join("views/templates/page.html")));
    assert!(!installed.contains("/*PARTS*/"), "the shell was installed");
    // the joined page is what the build step makes, so the installed copy is too
    let out = base.join("out");
    let b = build(&live(), &["--out", out.to_str().unwrap()]);
    assert_eq!(b.status.code(), Some(0), "{}", text(&b));
    assert_eq!(installed, read(&out.join("page.html")));
}

/// Draws a joined page with one sample through `render_dom.js` (a small DOM, no browser): the drawn tree as text.
fn draw(page: &Path, sample: &str) -> String {
    let o = Command::new("node")
        .arg(live().join("views/dev/render_dom.js"))
        .arg(page)
        .arg(live().join("views/samples").join(sample))
        .output()
        .expect("node is needed to draw a sample");
    assert!(o.status.success(), "{}", text(&o));
    String::from_utf8_lossy(&o.stdout).to_string()
}

#[test]
fn a_word_of_the_page_comes_from_the_strings_block() {
    let (_t, root) = sandbox();
    let file = root.join("views/contract/strings/shell.json");
    let mut v: Value = serde_json::from_str(&read(&file)).unwrap();
    v["shell.open_all"] = Value::String("Every row zq".into());
    v["shell.mark_all"] = Value::String("Read them all zq".into());
    fs::write(&file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let out = root.join("out");
    assert_eq!(
        build(&root, &["--out", out.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    let drawn = draw(&out.join("page.html"), "plan.json");
    assert!(drawn.contains("Every row zq") && drawn.contains("Read them all zq"));
    // a key that is missing draws nothing: no word is made up
    v.as_object_mut().unwrap().remove("shell.mark_all");
    fs::write(&file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    assert_eq!(
        build(&root, &["--out", out.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    let drawn = draw(&out.join("page.html"), "plan.json");
    assert!(drawn.contains("Every row zq") && !drawn.contains("Read them all zq"));
}

#[test]
fn the_shell_holds_no_user_facing_word_of_its_own() {
    let shell = read(&live().join("views/templates/shell.html"));
    for w in [
        "Loading the page",
        "No page data",
        "Mark all read",
        "Needs you",
        "Add a note",
        "Your answer",
        "Mark read",
        "Saving",
        "Ready to answer",
    ] {
        assert!(!shell.contains(w), "the shell holds the word {w:?}");
    }
    assert!(shell.contains("<title></title>"));
}

#[test]
fn every_page_carries_the_one_bar_with_the_theme_switch() {
    let (_t, root) = sandbox();
    let out = root.join("out");
    let page = out.join("page.html");
    assert_eq!(
        build(&root, &["--out", out.to_str().unwrap()])
            .status
            .code(),
        Some(0)
    );
    for sample in [
        "rules.json",
        "index.json",
        "map-empty.json",
        "questions.json",
        "amendment-filled.json",
    ] {
        let drawn = draw(&page, sample);
        assert!(drawn.contains("sb-bar"), "{sample} has the one bar");
        assert!(
            drawn.contains("themebtn") && drawn.contains("Dark mode"),
            "{sample} has the theme switch"
        );
    }
}

#[test]
fn a_shell_whose_parts_marker_has_no_new_line_and_an_out_with_no_folder_are_refused() {
    let (_t, root) = sandbox();
    let o = build(&root, &["--out"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("--out needs a folder") && !text(&o).contains("Traceback"));
    let shell = root.join("views/templates/shell.html");
    let good = read(&shell);
    fs::write(&shell, good.replace("/*PARTS*/\n", "/*PARTS*/ \n")).unwrap();
    let o = build(&root, &["--check"]);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("/*PARTS*/ marker"));
}

#[test]
fn a_part_no_page_kind_uses_and_a_plan_that_names_no_part_are_refused() {
    let (_t, root) = sandbox();
    let out = root.join("out");
    let run = |root: &Path| build(root, &["--out", out.to_str().unwrap()]);
    let plan_path = root.join("views/templates/page-parts.json");
    let live: Value = serde_json::from_str(&read(&plan_path)).unwrap();
    let put = |v: &Value| fs::write(&plan_path, serde_json::to_string(v).unwrap()).unwrap();

    // a part that no kind lists would never reach a page
    let lonely = root.join("views/templates/parts/zz-lonely.html");
    fs::write(&lonely, "<!-- lonely -->\n").unwrap();
    let o = run(&root);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(
        text(&o).contains("zz-lonely") && text(&o).contains("no page kind"),
        "{}",
        text(&o)
    );
    fs::remove_file(&lonely).unwrap();

    // a name that is no part
    let mut ghost = live.clone();
    ghost["kinds"]["ledger"]["parts"]
        .as_array_mut()
        .unwrap()
        .push("ghost".into());
    put(&ghost);
    let o = run(&root);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("ghost"), "{}", text(&o));

    // a section block type that names no part, and one that names nothing at all
    let mut block = live.clone();
    block["blocks"]["meter"] = serde_json::json!(["ghost"]);
    put(&block);
    let o = run(&root);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(
        text(&o).contains("blocks.meter") && text(&o).contains("ghost"),
        "{}",
        text(&o)
    );
    block["blocks"]["meter"] = serde_json::json!([]);
    put(&block);
    assert_eq!(run(&root).status.code(), Some(1));

    // a kind with nothing in it, and a plan that is not an object
    let mut empty = live.clone();
    empty["kinds"]["ledger"]["parts"] = serde_json::json!([]);
    put(&empty);
    assert_eq!(run(&root).status.code(), Some(1));
    fs::write(&plan_path, "[]").unwrap();
    assert_eq!(run(&root).status.code(), Some(1));

    put(&live);
    assert_eq!(run(&root).status.code(), Some(0));
}

#[test]
fn a_part_or_the_shell_that_holds_a_page_plan_comment_is_refused() {
    let (_t, root) = sandbox();
    let out = root.join("out");
    let run = |root: &Path| build(root, &["--out", out.to_str().unwrap()]);
    let p = root.join("views/templates/parts/zz-comment.html");
    for m in ["<!--bf:part x-->", "<!--/bf:part-->", "<!--bf:pages {}-->"] {
        fs::write(&p, format!("<!-- {m} -->\n")).unwrap();
        let o = run(&root);
        assert_eq!(o.status.code(), Some(1), "{m}: {}", text(&o));
    }
    fs::remove_file(&p).unwrap();
    let shell = root.join("views/templates/shell.html");
    let live = read(&shell);
    fs::write(&shell, format!("{live}\n<!--bf:part x-->\n")).unwrap();
    let o = run(&root);
    assert_eq!(o.status.code(), Some(1), "{}", text(&o));
    assert!(text(&o).contains("<!--bf:"), "{}", text(&o));
}
