//! `bf cloud setup` prints a script and does nothing else. It needs no project.

use std::process::Command;

fn bf(dir: &std::path::Path, args: &[&str]) -> (i32, String, String) {
    let o = Command::new(env!("CARGO_BIN_EXE_bf"))
        .args(args)
        .current_dir(dir)
        .env("HOME", dir)
        .env("BF_STATE_HOME", dir.join("state"))
        .output()
        .unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
        String::from_utf8_lossy(&o.stderr).to_string(),
    )
}

fn entries(dir: &std::path::Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn the_script_is_printed_bare_outside_any_project_and_nothing_is_written() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (code, out, err) = bf(tmp.path(), &["cloud", "setup"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("#!/bin/sh\n"), "{out}");
    assert!(out.ends_with("bf --version\n"), "{out}");
    assert_eq!(entries(tmp.path()), 0, "the command wrote a file");
    // The script is a script the shell can read.
    let file = tmp.path().join("setup.sh");
    std::fs::write(&file, &out).unwrap();
    let sh = Command::new("sh").arg("-n").arg(&file).output().unwrap();
    assert!(sh.status.success(), "{}", String::from_utf8_lossy(&sh.stderr));
}

#[test]
fn from_source_prints_the_script_that_builds() {
    let tmp = tempfile::TempDir::new().unwrap();
    let (code, out, err) = bf(tmp.path(), &["cloud", "setup", "--from-source"]);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("#!/bin/sh\n"), "{out}");
    assert!(out.contains("cargo build --release --locked -p bf"), "{out}");
    assert_eq!(entries(tmp.path()), 0, "the command wrote a file");
}

#[test]
fn the_group_has_one_command() {
    let tmp = tempfile::TempDir::new().unwrap();
    for args in [&["cloud"][..], &["cloud", "up"], &["cloud", "setup", "now"]] {
        let (code, out, err) = bf(tmp.path(), args);
        assert_eq!(code, 2, "{args:?} {out} {err}");
        assert!(format!("{out}{err}").contains("bf cloud setup"));
    }
}

/// The release workflow gives the two files of a release the names the script asks for.
#[test]
fn the_release_workflow_publishes_what_the_script_fetches() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/release.yml"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let target = bf::cloud::PROGRAM.strip_prefix("bf-").unwrap();
    let origin = format!("{}.commit", bf::cloud::PROGRAM);
    assert_eq!(bf::cloud::ORIGIN, origin);
    for part in [target, "apple-darwin", bf::cloud::SUMS, &origin, "tags:"] {
        assert!(text.contains(part), "the workflow lacks `{part}`");
    }
}

/// The shell text of the step of the release workflow whose name begins with `name`.
#[cfg(unix)]
fn step(name: &str) -> String {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/release.yml"
    );
    let text = std::fs::read_to_string(path).unwrap();
    let (_, step) = text.split_once(&format!("- name: {name}")).unwrap();
    let (_, run) = step.split_once("run: |\n").unwrap();
    let lines = run.lines().take_while(|l| l.starts_with("          "));
    lines.map(|l| format!("{}\n", &l[10..])).collect()
}

/// The steps of the workflow run here, with stand-ins for the built program, `gh` and `curl`: a clean build passes
/// and the printed script takes what they publish, and a build with changes ends the workflow.
#[cfg(unix)]
#[test]
fn the_script_takes_the_release_that_the_workflow_makes() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::TempDir::new().unwrap();
    let at = |name: &str| tmp.path().join(name);
    let write = |path: &std::path::Path, body: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    let real = std::env::var("PATH").unwrap();
    let path = format!("{}:{}:{real}", at("front").display(), at("bin").display());
    let shell = |text: &str, dir: &std::path::Path, target: &str| {
        Command::new("bash")
            .args(["-e", "-c", text])
            .current_dir(dir)
            .env("PATH", &path)
            .env("TARGET", target)
            .env("GITHUB_REF_TYPE", "tag")
            .env("GITHUB_REPOSITORY", "owner/engine")
            .env("TAG", format!("v{}", env!("CARGO_PKG_VERSION")))
            .env("BF_INSTALL_DIR", at("bin"))
            .output()
            .unwrap()
    };
    let good = |o: &std::process::Output| {
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    };
    for d in ["source", "release", "bin", "front"] {
        fs::create_dir_all(at(d)).unwrap();
    }
    let git = "git init -q . && git -c user.name=t -c user.email=t@example.invalid \
               -c commit.gpgsign=false commit -q --allow-empty -m one && git rev-parse HEAD";
    let out = shell(git, &at("source"), "");
    good(&out);
    let commit = String::from_utf8_lossy(&out.stdout).trim().to_string();

    let check = step("The tag names this version");
    let version = env!("CARGO_PKG_VERSION");
    let line = format!("bf {version}, commit {}", &commit[..12]);
    let build = |target: &str, line: &str| {
        write(
            &at("source").join(format!("target/{target}/release/bf")),
            &format!(
                "if [ \"${{2:-}}\" = --json ]; then echo '{{\"version\": \"{version}\", \"test_seam\": false}}'\n\
                 else echo '{line}'; fi"
            ),
        );
        shell(&check, &at("source"), target)
    };
    let linux = "x86_64-unknown-linux-gnu";
    for bad in [
        format!("{line}, changed files"),
        format!("bf {version}, commit another"),
        format!("bf {version}"),
    ] {
        assert!(!build(linux, &bad).status.success(), "{bad}");
        assert!(!at("source").join(bf::cloud::PROGRAM).exists());
    }
    for target in [linux, "aarch64-apple-darwin"] {
        good(&build(target, &line));
        for name in [format!("bf-{target}"), format!("bf-{target}.commit")] {
            fs::create_dir_all(at("out")).unwrap();
            fs::copy(at("source").join(&name), at("out").join(&name)).unwrap();
        }
    }

    // `gh release upload` puts the files it is given into the release. The artifacts of the workflow lose the
    // right to run, so the published program has none.
    let upload = format!(
        "case \"$*\" in\n*/matching-refs/*) echo \"refs/tags/$TAG\" ;;\n*/commits/tags/*) echo {commit} ;;\nesac\n\
         [ \"$2\" = upload ] || exit 0\nfor f in \"$@\"; do\n  [ ! -f \"$f\" ] || cp \"$f\" '{}'\ndone",
        at("release").display()
    );
    write(&at("front/gh"), &upload);
    let program = at("out").join(bf::cloud::PROGRAM);
    fs::set_permissions(program, fs::Permissions::from_mode(0o644)).unwrap();
    good(&shell(&step("Attach the programs"), tmp.path(), linux));

    let curl = format!("cp \"{}/${{6##*/}}\" \"$5\"", at("release").display());
    write(&at("front/curl"), &curl);
    write(
        &at("front/uname"),
        "[ \"$1\" = -s ] && echo Linux || echo x86_64",
    );
    let (code, script, err) = bf(tmp.path(), &["cloud", "setup"]);
    assert_eq!(code, 0, "{err}");
    let out = shell(&script, tmp.path(), linux);
    good(&out);
    assert_eq!(String::from_utf8_lossy(&out.stdout), format!("{line}\n"));
    assert!(out.stderr.is_empty(), "the commit was not checked");
}

/// A stand-in for `gh`. `$STATE/releases` holds a line `draft id notes tag` for each release, `$STATE/tag` the
/// commit of the tag where there is one, and `$STATE/log` gets each call. A call whose words hold `$FAIL` fails.
#[cfg(unix)]
const GH: &str = r#"
echo "$*" >> "$STATE/log"
if grep -q "^release upload" "$STATE/log"; then FAIL="${FAIL_AFTER_UPLOAD:-${FAIL:-}}"; fi
if grep -q "^release edit" "$STATE/log"; then
  FAIL="${FAIL_AFTER_PUBLISH:-${FAIL:-}}"
  asked=$(sed -n '/^release edit/,$p' "$STATE/log" | grep -c matching-refs || true)
  case "$*" in *matching-refs*) [ "$asked" -gt "${LATE:-0}" ] || exit 0 ;; esac
fi
if [ -n "${FAIL:-}" ]; then case "$*" in *"$FAIL"*) exit 1 ;; esac; fi
case "$*" in
  *matching-refs*) [ ! -f "$STATE/tag" ] || echo "refs/tags/$TAG" ;;
  *commits/tags/*) cat "$STATE/tag" ;;
  "api -X DELETE"*) : ;;
  api*"select(.tag_name"*) awk -v t="$TAG" '$1 == "false" && $4 == t {print $2}' "$STATE/releases" ;;
  api*) cat "$STATE/releases" ;;
  "release create"*) echo "true 9 0 $TAG" >> "$STATE/releases" ;;
  "release upload"*) [ -z "${MOVE:-}" ] || echo "$MOVE" > "$STATE/tag" ;;
  "release view"*) cat "$STATE/assets" ;;
  "release download"*) mkdir released && echo "$RELEASED" > released/a.commit ;;
  "release edit"*)
    [ -f "$STATE/tag" ] || echo "${PUBLISHED_AT:-$GITHUB_SHA}" > "$STATE/tag" ;;
esac
"#;

/// The plan step and the publish step of the release workflow, on a push to `main` and on a tag, against a
/// stand-in for `gh`.
#[cfg(unix)]
#[test]
fn the_release_is_planned_and_published_only_as_it_should_be() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let plan = step("Decide which release to make");
    let publish = step("Attach the programs");
    let five = "bf-x86_64-unknown-linux-gnu\nbf-x86_64-unknown-linux-gnu.commit\nbf-aarch64-apple-darwin\n\
                bf-aarch64-apple-darwin.commit\nSHA256SUMS\n";
    // Runs `text` with these releases, this commit of the tag and these further variables.
    let run = |text: &str, releases: &str, tag: Option<&str>, vars: &[(&str, &str)]| {
        let tmp = tempfile::TempDir::new().unwrap();
        let at = |name: &str| tmp.path().join(name);
        for d in ["bin", "out", "state"] {
            fs::create_dir_all(at(d)).unwrap();
        }
        fs::write(at("bin/gh"), format!("#!/bin/sh\n{GH}")).unwrap();
        fs::write(at("bin/sleep"), "#!/bin/sh\n").unwrap();
        for name in ["bin/gh", "bin/sleep"] {
            fs::set_permissions(at(name), fs::Permissions::from_mode(0o755)).unwrap();
        }
        fs::write(
            at("Cargo.toml"),
            "[workspace.package]\nversion = \"0.2.0\"\nrepository = \"https://github.com/o/engine\"\n",
        )
        .unwrap();
        for target in ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin"] {
            fs::write(at(&format!("out/bf-{target}")), "program").unwrap();
            fs::write(at(&format!("out/bf-{target}.commit")), "built\n").unwrap();
        }
        fs::write(at("state/releases"), releases).unwrap();
        fs::write(at("state/assets"), five).unwrap();
        fs::write(at("state/log"), "").unwrap();
        if let Some(commit) = tag {
            fs::write(at("state/tag"), format!("{commit}\n")).unwrap();
        }
        let path = format!(
            "{}:{}",
            at("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let o = Command::new("bash")
            .args(["-e", "-c", text])
            .current_dir(tmp.path())
            .env("PATH", path)
            .env("STATE", at("state"))
            .env("GITHUB_OUTPUT", at("output"))
            .env("GITHUB_REPOSITORY", "o/engine")
            .env("GITHUB_REF", "refs/heads/main")
            .env("GITHUB_REF_TYPE", "branch")
            .env("GITHUB_REF_NAME", "main")
            .env("GITHUB_SHA", "built")
            .env("TAG", "v0.2.0")
            .envs(vars.iter().copied())
            .output()
            .unwrap();
        let read = |name: &str| fs::read_to_string(at(name)).unwrap_or_default();
        let said = read("output") + &String::from_utf8_lossy(&o.stderr);
        (o.status.success(), said, read("state/log"))
    };

    let done = "false 1 0 v0.2.0\n";
    let draft = "true 1 0 v0.2.0\n";
    for (releases, tag, vars, make) in [
        ("", None, ("A", ""), "true"),
        (draft, None, ("A", ""), "true"),
        (done, Some("other"), ("A", ""), "false"),
        ("", Some("other"), ("A", ""), "false"),
        ("", None, ("GITHUB_REPOSITORY", "o/copy"), "false"),
        ("", None, ("GITHUB_REF", "refs/heads/side"), "false"),
        ("", Some("built"), ("GITHUB_REF_TYPE", "tag"), "true"),
    ] {
        let (ok, out, _) = run(&plan, releases, tag, &[vars]);
        assert!(ok && out.contains(&format!("make={make}\n")), "{vars:?} {out}");
    }
    for failing in ["matching-refs", "releases?"] {
        let (ok, out, _) = run(&plan, "", None, &[("FAIL", failing)]);
        assert!(!ok && !out.contains("make="), "{failing}");
    }

    let published = |log: &str| log.contains("release edit");
    let (ok, _, log) = run(&publish, "", None, &[]);
    assert!(ok && published(&log) && log.contains("--latest=true"), "{log}");
    let (ok, _, log) = run(&publish, "false 2 0 v0.10.0\n", None, &[]);
    assert!(ok && log.contains("--latest=false"), "{log}");
    let (ok, _, log) = run(&publish, draft, None, &[]);
    assert!(ok && published(&log) && log.contains("DELETE"), "{log}");
    for (releases, tag) in [(done, Some("other")), ("", Some("other"))] {
        let (ok, _, log) = run(&publish, releases, tag, &[("RELEASED", "other")]);
        assert!(ok && !log.contains("release create"), "{log}");
    }
    // A release already there is compared with its tag on a push to `main` too.
    let (ok, said, log) = run(&publish, done, Some("other"), &[("RELEASED", "built")]);
    assert!(!ok && !log.contains("release create"), "{said}");
    // A tag that shows late is waited for. One that cannot be read never has the release deleted.
    let (ok, said, _) = run(&publish, "", None, &[("LATE", "3")]);
    assert!(ok, "{said}");
    for unread in [("LATE", "99"), ("FAIL_AFTER_PUBLISH", "matching-refs"), ("FAIL_AFTER_PUBLISH", "commits/tags")] {
        let (ok, said, log) = run(&publish, "", None, &[unread]);
        assert!(!ok && published(&log), "{unread:?}: {log}");
        assert!(said.contains("could not be read") && !said.contains("delete"), "{said}");
    }
    // Only the two artifacts of the builds are taken, by name, and another file among the programs is refused.
    let workflow = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/release.yml"
    ))
    .unwrap();
    let (_, publishing) = workflow.split_once("\n  publish:\n").unwrap();
    let takes: Vec<&str> = publishing
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name: bf-"))
        .collect();
    assert_eq!(takes, ["x86_64-unknown-linux-gnu", "aarch64-apple-darwin"]);
    assert!(!publishing.contains("pattern:") && !publishing.contains("merge-multiple"));
    let (ok, said, log) = run(&format!("echo x > out/bf-planted\n{publish}"), "", None, &[]);
    assert!(!ok && log.is_empty() && said.contains("bf-planted"), "{said}{log}");
    let without = "[workspace.package]\nrepository = \"https://github.com/o/engine\"\n";
    let (ok, said, _) = run(&format!("printf '{without}' > Cargo.toml\n{plan}"), "", None, &[]);
    assert!(!ok && !said.contains("make="), "{said}");
    let (ok, _, log) = run(&publish, "true 1 5 v0.2.0\n", None, &[]);
    assert!(!ok && !log.contains("DELETE"), "{log}");
    // A tag made by hand during the upload: the draft is not published.
    let (ok, _, log) = run(&publish, "", None, &[("MOVE", "other")]);
    assert!(ok && !published(&log), "{log}");
    // A lookup that fails stops the step, also the one during the upload.
    for failing in ["matching-refs", "releases?", "commits/tags", "release upload"] {
        let (ok, _, log) = run(&publish, "", Some("built"), &[("FAIL", failing), ("GITHUB_REF_TYPE", "tag")]);
        assert!(!ok && !published(&log), "{failing}: {log}");
    }
    let (ok, _, log) = run(&publish, "", None, &[("FAIL", "matching-refs")]);
    assert!(!ok && !log.contains("release create"), "{log}");
    let (ok, _, log) = run(&publish, "", None, &[("FAIL_AFTER_UPLOAD", "matching-refs")]);
    assert!(!ok && log.contains("release upload") && !published(&log), "{log}");
    // The tag names another commit after publishing.
    let (ok, _, log) = run(&publish, "", None, &[("PUBLISHED_AT", "other")]);
    assert!(!ok && published(&log), "{log}");

    // The lines of the version go on when the draft is published, so a draft that a failed run left has none.
    let (ok, _, log) = run(&format!("echo new > notes.md\n{publish}"), "", None, &[]);
    let with: Vec<&str> = log.lines().filter(|l| l.contains("--notes-file")).collect();
    assert!(ok && with.len() == 1 && with[0].starts_with("release edit"), "{log}");
    let (ok, _, log) = run(&publish, "", None, &[]);
    assert!(ok && !log.contains("--notes-file"), "{log}");

    let tagged = ("GITHUB_REF_TYPE", "tag");
    let (ok, _, log) = run(&publish, "", Some("built"), &[tagged]);
    assert!(ok && published(&log), "{log}");
    let (ok, _, log) = run(&publish, "", Some("other"), &[tagged]);
    assert!(!ok && !log.contains("release create"), "{log}");
    let (ok, _, log) = run(&publish, "", Some("built"), &[tagged, ("MOVE", "other")]);
    assert!(!ok && !published(&log), "{log}");
    let (ok, _, log) = run(&publish, done, Some("built"), &[tagged, ("RELEASED", "built")]);
    assert!(ok && !log.contains("release upload"), "{log}");
    let (ok, _, log) = run(&publish, done, Some("built"), &[tagged, ("RELEASED", "other")]);
    assert!(!ok && !log.contains("release upload"), "{log}");
}

/// The text of a release is the section of its version in RELEASE_NOTES.md, copied and never run. Without one the
/// release is published as before.
#[cfg(unix)]
#[test]
fn a_release_carries_the_lines_of_its_own_version_only() {
    use std::fs;
    let pick = step("Pick the lines of this version");
    let picked = |file: Option<&str>| {
        let tmp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(tmp.path().join("source")).unwrap();
        if let Some(text) = file {
            fs::write(tmp.path().join("source/RELEASE_NOTES.md"), text).unwrap();
        }
        let o = Command::new("bash")
            .args(["-e", "-c", &pick])
            .current_dir(tmp.path())
            .env("TAG", "v0.2.0")
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let left = fs::read_dir(tmp.path()).unwrap().count();
        let notes = fs::read_to_string(tmp.path().join("notes.md")).ok();
        assert_eq!(left, 1 + usize::from(notes.is_some()), "the text was run");
        let said = String::from_utf8_lossy(&o.stdout);
        assert_eq!(said.contains("no lines for 0.2.0"), notes.is_none(), "{said}");
        notes
    };
    let data = "- \"two\" 'one' `touch a` $(touch b) ${{ github.token }} %s \\n\n";
    let file = format!("intro\n\n## 0.2.0 \r\n{data}## 0.1.0\n- old\n");
    assert_eq!(picked(Some(&file)).as_deref(), Some(data));
    for nothing in [
        None,
        Some(""),
        Some("## 0.1.0\n- old\n"),
        Some("## 0.2.0\n\n  \n## 0.1.0\n- old\n"),
        Some("## 0.2.0-rc1\n- other\n## 10.2.0\n- other\n"),
    ] {
        assert_eq!(picked(nothing), None, "{nothing:?}");
    }
    for next in [
        "### 0.1.0",
        "# 0.1.0",
        "##0.1.0",
        "##\t0.1.0",
        " ## 0.1.0",
        "0.1.0\n-----",
        "Older\n=====",
        "v0.1.0:",
        "**0.1.0**",
        "[0.1.0] - 2000-01-01",
        "Version 0.1.0",
    ] {
        let file = format!("## 0.2.0\n- new\n\n{next}\n- old\n");
        assert_eq!(picked(Some(&file)).as_deref(), Some("- new\n\n"), "{next:?}");
    }
    // A text too long for GitHub is cut, also one that is a single line.
    for long in ["- é line\n".repeat(20000), "é".repeat(100000)] {
        let notes = picked(Some(&format!("## 0.2.0\nx{long}"))).unwrap();
        assert!(notes.len() <= 100000 && notes.len() > 99990, "{}", notes.len());
    }
}
