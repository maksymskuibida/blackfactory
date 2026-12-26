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
            .env("GITHUB_REF_NAME", format!("v{}", env!("CARGO_PKG_VERSION")))
            .env("GITHUB_REPOSITORY", "owner/engine")
            .env("TAG", "v-tag")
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
        "[ \"$2\" = upload ] || exit 0\nfor f in \"$@\"; do\n  [ ! -f \"$f\" ] || cp \"$f\" '{}'\ndone",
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
