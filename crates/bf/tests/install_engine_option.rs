//! `install.sh --engine <bf>`: the harness of an engine that is already built is installed without a build, and a
//! harness of another version than that engine is named.

use crate::common;
use common::Fx;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

/// An engine that is no test build and answers everything else as the engine under test does.
fn engine(fx: &Fx) -> PathBuf {
    let path = fx.state_base.join("built-bf");
    fs::create_dir_all(&fx.state_base).unwrap();
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = --version ]; then echo '{{\"version\":\"1\",\"test_seam\":false}}'; else exec '{}' \"$@\"; fi\n",
        env!("CARGO_BIN_EXE_bf")
    );
    fs::write(&path, script).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

/// Runs the installer of `harness` on the project. Any build would fail, and `built` says that one was tried.
fn install(fx: &Fx, harness: &Path, engine: &str) -> (Output, bool) {
    if !fx.root.join(".git").exists() {
        assert!(Command::new("git")
            .args(["init", "-q", "-b", "main"])
            .current_dir(&fx.root)
            .status()
            .unwrap()
            .success());
    }
    let built = fx.state_base.join("built");
    let o = common::hermetic(Command::new("bash"))
        .arg(harness.join("install.sh"))
        .args(["--engine", engine])
        .arg(&fx.root)
        .current_dir(&fx.state_base)
        .env("BF_STATE_HOME", &fx.state_base)
        .env(
            "BF_INSTALL_BUILD_COMMAND",
            format!("touch '{}'; false", built.display()),
        )
        .env("BF_INSTALL_BIN", "/nonexistent")
        .output()
        .unwrap();
    (o, built.exists())
}

fn said(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

#[test]
fn a_built_engine_is_taken_without_a_build_and_a_fitting_harness_brings_no_warning() {
    let fx = Fx::new_real();
    engine(&fx);
    // A path relative to the caller's folder works too.
    let (o, built) = install(&fx, &repo("harness/claude"), "./built-bf");
    assert!(o.status.success(), "{}", said(&o));
    assert!(!built);
    assert!(fx.root.join(".claude/settings.json").is_file());
    assert!(!said(&o).contains("same version"), "{}", said(&o));
    assert!(!said(&o).contains("too old to say"), "{}", said(&o));
}

#[test]
fn a_harness_of_another_version_than_the_engine_is_named() {
    let fx = Fx::new_real();
    let engine = engine(&fx);
    let other = fx.state_base.join("other");
    assert!(Command::new("cp")
        .arg("-R")
        .arg(repo("harness/claude"))
        .arg(&other)
        .status()
        .unwrap()
        .success());
    fs::write(other.join("rules/factory.md"), "another version\n").unwrap();
    let (o, _) = install(&fx, &other, engine.to_str().unwrap());
    assert!(o.status.success(), "{}", said(&o));
    assert!(
        said(&o).contains("are not of the same version"),
        "{}",
        said(&o)
    );
}

/// The first install comes before `bf init`, and the engine says all the same which files it ships.
#[test]
fn a_folder_that_is_no_factory_yet_is_installed_and_compared_too() {
    let fx = Fx::new_real();
    let engine = engine(&fx);
    fs::remove_dir_all(fx.root.join("factory")).unwrap();
    let (o, _) = install(&fx, &repo("harness/claude"), engine.to_str().unwrap());
    assert!(o.status.success(), "{}", said(&o));
    assert!(!said(&o).contains("too old to say"), "{}", said(&o));
    assert!(!said(&o).contains("same version"), "{}", said(&o));
}

#[test]
fn an_engine_that_cannot_say_which_files_it_ships_is_named() {
    let fx = Fx::new_real();
    let engine = engine(&fx);
    let script = "#!/bin/sh\n[ \"$1\" = --version ] || exit 2\necho '{\"version\":\"1\",\"test_seam\":false}'\n";
    fs::write(&engine, script).unwrap();
    let (o, _) = install(&fx, &repo("harness/claude"), engine.to_str().unwrap());
    assert!(o.status.success(), "{}", said(&o));
    assert!(said(&o).contains("too old to say"), "{}", said(&o));
}

#[test]
fn a_path_that_is_no_program_and_a_test_build_are_refused_and_nothing_is_written() {
    let fx = Fx::new_real();
    fs::create_dir_all(&fx.state_base).unwrap();
    for (engine, why) in [
        ("", "names no program"),
        ("/nonexistent/bf", "names no program"),
        (env!("CARGO_BIN_EXE_bf"), "is a test build"),
    ] {
        let (o, built) = install(&fx, &repo("harness/claude"), engine);
        assert_eq!(o.status.code(), Some(2), "{engine}: {}", said(&o));
        assert!(said(&o).contains(why), "{engine}: {}", said(&o));
        assert!(!built && !fx.root.join(".claude").exists());
    }
}
