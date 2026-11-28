//! U-85 (R-76 acceptance 13 and 14, D-104): the builder's line of variables in the brief of a unit and
//! the lines of `bf doctor`. A fake program stands for sccache. Every test sets the account's home
//! through the test seam `BF_TEST_ACCOUNT_HOME` to a folder of its own, so none reads or writes the
//! account's real cache folder.

mod common;
use bf::sandbox::compile_cache::{self as cc};
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};

/// A short home: the builder's socket path may not be longer than 100 bytes.
fn own_home() -> (tempfile::TempDir, PathBuf) {
    let t = tempfile::Builder::new()
        .prefix("h")
        .tempdir_in("/tmp")
        .unwrap();
    let h = fs::canonicalize(t.path()).unwrap();
    // Every command of this test, and the test itself, asks this home.
    std::env::set_var("BF_TEST_ACCOUNT_HOME", &h);
    (t, h)
}

fn fake_program(dir: &Path) -> String {
    let f = dir.join("fake-sccache");
    fs::write(&f, "#!/bin/sh\nexec \"$@\"\n").unwrap();
    fs::set_permissions(&f, fs::Permissions::from_mode(0o755)).unwrap();
    f.to_string_lossy().to_string()
}

fn switch_on(fx: &Fx, program: &str) {
    fx.set_policy(
        "compile_cache = \"\"",
        &format!("compile_cache = \"{program}\""),
    );
}

fn start_unit(fx: &Fx) -> PathBuf {
    PathBuf::from(
        fx.must(&["unit", "start", "U-1", "--json"]).json()["working_copy"]
            .as_str()
            .unwrap(),
    )
}

fn brief_of(fx: &Fx, unit: &str, role: &str) -> String {
    let o = fx.must(&["brief", unit, "--role", role]);
    fs::read_to_string(o.stdout.trim()).unwrap()
}

fn title() -> String {
    bf::strings::t("run.brief.compile_cache.title", &[])
}

fn intro() -> String {
    bf::strings::t("run.brief.compile_cache.intro", &[])
}

/// The cache folder of the project's one flat intent.
fn folder_of(fx: &Fx, home: &Path) -> PathBuf {
    let id = fx.project().config.project_id;
    cc::top_in(home).join(id).join(cc::intent_hash("default", "first"))
}

/// The line of the builder's block.
fn line_of(brief: &str) -> String {
    brief
        .split("```\n")
        .nth(1)
        .unwrap_or_else(|| panic!("no fenced line in {brief}"))
        .trim()
        .to_string()
}

fn guard_answer(fx: &Fx, cwd: &Path, command: &str) -> String {
    let payload =
        json!({"tool_name": "Bash", "tool_input": {"command": command}, "cwd": cwd.to_string_lossy()})
            .to_string();
    let o = fx.bf_stdin(cwd, &["guard"], &payload);
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "abstain".to_string(),
        s => {
            let v: Value = serde_json::from_str(s).unwrap();
            v["hookSpecificOutput"]["permissionDecision"]
                .as_str()
                .unwrap()
                .to_string()
        }
    }
}

#[test]
fn a_units_builder_gets_the_block_and_the_line_and_the_guard_allows_it() {
    let (_h, home) = own_home();
    let program = fake_program(&home);
    let fx = Fx::tiny_project();
    switch_on(&fx, &program);
    fx.start_test_run();
    let wc = start_unit(&fx);
    let b = brief_of(&fx, "U-1", "builder");
    assert!(b.contains(&format!("## {}", title())), "{b}");
    assert!(b.contains(&intro()), "{b}");
    let line = line_of(&b);
    let folder = folder_of(&fx, &home);
    let expected = format!(
        "RUSTC_WRAPPER={program} RUSTC_WORKSPACE_WRAPPER= SCCACHE_DIR={u} SCCACHE_SERVER_UDS={s} SCCACHE_CONF=/dev/null SCCACHE_CACHED_CONF=/dev/null SCCACHE_CACHE_SIZE=10G SCCACHE_IDLE_TIMEOUT=600 SCCACHE_IGNORE_SERVER_IO_ERROR=1",
        u = folder.join("units").display(),
        s = folder.join("s/U-1.sock").display()
    );
    assert_eq!(line, expected);
    // The brief writes no file in s/.
    assert_eq!(fs::read_dir(folder.join("s")).unwrap().count(), 0);
    // The reviewer of the same unit has no block.
    let r = brief_of(&fx, "U-1", "reviewer");
    assert!(!r.contains(&title()) && !r.contains("SCCACHE_"), "{r}");
    // The guard allows the line as written, followed by a cargo command.
    let answer = guard_answer(&fx, &wc, &format!("{line} cargo build"));
    assert_ne!(answer, "deny", "the guard refused the builder's line");
}

#[test]
fn no_brief_has_the_block_with_the_setting_empty_two_intents_or_a_link_at_s() {
    // The setting empty.
    {
        let (_h, _home) = own_home();
        let fx = Fx::tiny_project();
        fx.start_test_run();
        start_unit(&fx);
        let b = brief_of(&fx, "U-1", "builder");
        assert!(!b.contains(&title()) && !b.contains("SCCACHE_"), "{b}");
    }
    // Two intents.
    {
        let (_h, home) = own_home();
        let program = fake_program(&home);
        let fx = Fx::tiny_project();
        switch_on(&fx, &program);
        fx.start_test_run();
        fs::create_dir_all(fx.root.join("factory/spaces/s1/intents/i1")).unwrap();
        start_unit(&fx);
        let b = brief_of(&fx, "U-1", "builder");
        assert!(!b.contains(&title()) && !b.contains("SCCACHE_"), "{b}");
    }
    // A link at s/.
    {
        let (_h, home) = own_home();
        let program = fake_program(&home);
        let fx = Fx::tiny_project();
        switch_on(&fx, &program);
        fx.start_test_run();
        let folder = folder_of(&fx, &home);
        fs::create_dir_all(&folder).unwrap();
        let elsewhere = home.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        symlink(&elsewhere, folder.join("s")).unwrap();
        start_unit(&fx);
        let b = brief_of(&fx, "U-1", "builder");
        assert!(!b.contains(&title()) && !b.contains("SCCACHE_"), "{b}");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }
    // A program that is not usable.
    {
        let (_h, _home) = own_home();
        let fx = Fx::tiny_project();
        switch_on(&fx, "/nonexistent/sccache");
        fx.start_test_run();
        start_unit(&fx);
        let b = brief_of(&fx, "U-1", "builder");
        assert!(!b.contains(&title()) && !b.contains("SCCACHE_"), "{b}");
    }
}

#[test]
fn a_checkpoint_fix_builder_brief_has_no_block() {
    let (_h, home) = own_home();
    let program = fake_program(&home);
    let fx = Fx::new();
    switch_on(&fx, &program);
    for (k, t) in [
        ("requirement", "id=\"R-1\"\nkind=\"requirement\"\ntitle=\"x\"\nacceptance=[\"y\"]\n"),
        ("unit", "id=\"U-1\"\nkind=\"unit\"\ntitle=\"u\"\ndelivers=[\"R-1\"]\nfiles=[\"src/a.txt\"]\ncheckpoint=\"K-1\"\n"),
        ("check", "id=\"X-1\"\nkind=\"check\"\ntitle=\"c\"\nhow=\"command\"\ncommand=\"test -f src/a.txt\"\nproves=[\"R-1\"]\nscope=\"unit\"\nunit=\"U-1\"\n"),
        ("check", "id=\"X-2\"\nkind=\"check\"\ntitle=\"c2\"\nhow=\"command\"\ncommand=\"grep -q fixed src/a.txt\"\nproves=[\"R-1\"]\nscope=\"checkpoint\"\n"),
        ("checkpoint", "id=\"K-1\"\nkind=\"checkpoint\"\nstop_why=\"Test fixture.\"\ntitle=\"k\"\nafter=[\"U-1\"]\nproves=[\"R-1\"]\nchecks=[\"X-2\"]\n"),
    ] {
        let r = fx.put(k, t);
        assert_eq!(r.code, 0, "{k}: {}{}", r.stdout, r.stderr);
    }
    fx.commit_all("records");
    fx.must(&["gate", "open", "plan"]);
    fx.human("I approve the plan.");
    fx.must(&["gate", "approve", "plan", "--quote", "I approve the plan."]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    let wc = start_unit(&fx);
    // The control: the unit's own builder has the block.
    let own = brief_of(&fx, "U-1", "builder");
    assert!(own.contains(&title()), "{own}");
    fs::create_dir_all(wc.join("src")).unwrap();
    fs::write(wc.join("src/a.txt"), "from the unit\n").unwrap();
    fx.must_in(
        &wc,
        &["evidence", "run", "X-1", "--unit", "U-1", "--", "test", "-f", "src/a.txt"],
    );
    fx.must(&["report", "U-1", "--result", "built"]);
    fx.must(&["report", "U-1", "--result", "built", "--role", "reviewer"]);
    fx.must(&["unit", "land", "U-1"]);
    let k = fx.work("K-1");
    let o = fx.bf_in(&k, &["evidence", "run", "X-2", "--", "grep", "-q", "fixed", "src/a.txt"]);
    assert!(!o.all().is_empty());
    // `bf next` opens the checkpoint fix the failing check calls for.
    fx.must(&["next", "--json"]);
    let fix = brief_of(&fx, "K-1", "builder");
    assert!(!fix.contains(&title()) && !fix.contains("SCCACHE_"), "{fix}");
}

fn doctor_notes(fx: &Fx) -> Vec<String> {
    let o = fx.bf(&["doctor", "--json"]);
    let v: Value = serde_json::from_str(&o.stdout).unwrap_or_else(|_| panic!("{}", o.all()));
    v["checks"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["check"] == "compile cache")
        .map(|c| c["note"].as_str().unwrap().to_string())
        .collect()
}

fn d(key: &str, v: &[(&str, &str)]) -> String {
    bf::strings::t(&format!("cli.compile_cache.doctor.{key}"), v)
}

#[test]
fn doctor_says_the_cache_is_off() {
    let (_h, _home) = own_home();
    let fx = Fx::new();
    assert_eq!(doctor_notes(&fx), vec![d("off", &[])]);
}

#[test]
fn doctor_names_the_program_the_folder_its_size_and_the_live_servers_and_sockets() {
    let (_h, home) = own_home();
    let program = fake_program(&home);
    let fx = Fx::new();
    switch_on(&fx, &program);
    let folder = folder_of(&fx, &home);
    let first = doctor_notes(&fx);
    let folder_s = folder.to_string_lossy().to_string();
    assert!(first[0].contains(&program) && first[0].contains(&folder_s), "{first:?}");
    assert!(first.contains(&d("servers", &[("list", &d("none", &[]))])), "{first:?}");
    fs::create_dir_all(folder.join("t/run-live")).unwrap();
    fs::create_dir_all(folder.join("s")).unwrap();
    fs::write(folder.join("s/U-9.sock"), "").unwrap();
    fs::write(folder.join("units/entry"), "12345").unwrap();
    let n = doctor_notes(&fx);
    assert!(n[0].contains("size 5 bytes"), "{n:?}");
    assert!(n.contains(&d("servers", &[("list", "run-live")])), "{n:?}");
    assert!(n.contains(&d("sockets", &[("list", "U-9.sock")])), "{n:?}");
    assert!(n.contains(&d("who", &[])) && n.contains(&d("clear", &[])), "{n:?}");
}

#[test]
fn doctor_says_why_a_set_cache_cannot_be_used() {
    let (_h, _home) = own_home();
    let fx = Fx::new();
    switch_on(&fx, "/nonexistent/sccache");
    let why = bf::strings::t(
        "cli.compile_cache.off.program",
        &[("program", "/nonexistent/sccache")],
    );
    assert_eq!(
        doctor_notes(&fx),
        vec![d("unusable", &[("program", "/nonexistent/sccache"), ("why", &why)])]
    );
}

#[test]
fn doctor_names_a_wrapper_entry_of_the_env_list_that_is_not_passed() {
    let (_h, _home) = own_home();
    let fx = Fx::new();
    fx.set_policy("env = []", "env = [\"SCCACHE_X\", \"JAVA_HOME\", \"RUSTC_WRAPPER\"]");
    let n = doctor_notes(&fx);
    assert!(n.contains(&d("env_entry", &[("name", "SCCACHE_X")])), "{n:?}");
    assert!(n.contains(&d("env_entry", &[("name", "RUSTC_WRAPPER")])), "{n:?}");
    assert!(!n.iter().any(|x| x.contains("JAVA_HOME")), "{n:?}");
}

#[test]
fn doctor_names_a_wrapper_in_a_cargo_config_above_the_workspace_and_in_the_accounts_home() {
    let (_h, home) = own_home();
    let fx = Fx::new();
    let above = fx.root.parent().unwrap().join(".cargo");
    fs::create_dir_all(&above).unwrap();
    fs::write(above.join("config.toml"), "[build]\nrustc-wrapper = \"/x/sccache\"\n").unwrap();
    fs::create_dir_all(home.join(".cargo")).unwrap();
    fs::write(home.join(".cargo/config"), "[build]\nrustc = \"/y/rustc\"\n").unwrap();
    let n = doctor_notes(&fx);
    let file_above = above.join("config.toml").to_string_lossy().to_string();
    let file_home = home.join(".cargo/config").to_string_lossy().to_string();
    assert!(
        n.contains(&d(
            "cargo_wrapper",
            &[("key", "build.rustc-wrapper"), ("value", "/x/sccache"), ("file", &file_above)]
        )),
        "{n:?}"
    );
    assert!(
        n.contains(&d(
            "cargo_wrapper",
            &[("key", "build.rustc"), ("value", "/y/rustc"), ("file", &file_home)]
        )),
        "{n:?}"
    );
}

#[test]
fn doctor_names_a_cargo_config_once_when_the_workspace_lies_below_the_home() {
    let (_h, _home) = own_home();
    let fx = Fx::new();
    let home = fx.root.parent().unwrap().to_path_buf();
    std::env::set_var("BF_TEST_ACCOUNT_HOME", &home);
    let dir = home.join(".cargo");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("config.toml"), "[build]\nrustc-wrapper = \"/x/sccache\"\n").unwrap();
    let n = doctor_notes(&fx);
    let file = dir.join("config.toml").to_string_lossy().to_string();
    let line = d(
        "cargo_wrapper",
        &[("key", "build.rustc-wrapper"), ("value", "/x/sccache"), ("file", &file)],
    );
    assert_eq!(n.iter().filter(|x| **x == line).count(), 1, "{n:?}");
}
