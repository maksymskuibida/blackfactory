//! The script that puts this engine on a cloud machine. The engine only prints it: it opens no connection and
//! writes nothing.
//!
//! The script fetches the Linux x86-64 program of this engine's version from the release of that version and
//! checks it against the release's checksum file. The engine cannot know whether the release exists, so a
//! script whose download fails names the other way: a second script that builds the source at the commit this
//! program was built from.

use crate::refusal::{from_key, R};
use crate::strings::t;

/// The Linux program of a release, as the release workflow names it.
pub const PROGRAM: &str = "bf-x86_64-unknown-linux-gnu";
/// The one checksum file of a release.
pub const SUMS: &str = "SHA256SUMS";

/// What the script needs to know of a build.
pub struct Build<'a> {
    pub version: &'a str,
    /// The public repository, with no `.git` and no trailing slash.
    pub repository: &'a str,
    /// The commit the build was made from, or empty.
    pub commit: &'a str,
}

/// The build of the running program, as the build script recorded it.
pub fn this_build() -> Build<'static> {
    Build {
        version: env!("CARGO_PKG_VERSION"),
        repository: env!("CARGO_PKG_REPOSITORY"),
        commit: env!("BF_BUILD_COMMIT"),
    }
}

/// The script: the one that fetches the release, or with `from_source` the one that builds the source.
pub fn script(b: &Build, from_source: bool) -> R<String> {
    if !from_source {
        return Ok(release_script(b));
    }
    if b.commit.is_empty() {
        return Err(from_key("cloud.no_commit", &[]));
    }
    Ok(source_script(b))
}

fn release_script(b: &Build) -> String {
    let release = format!("{}/releases/download/v{}", b.repository, b.version);
    let dest = [("dest", "dest")];
    let missing = if b.commit.is_empty() {
        t("cloud.fail.no_release", &[("version", b.version)])
    } else {
        t(
            "cloud.fail.no_release_commit",
            &[("version", b.version), ("commit", b.commit)],
        )
    };
    fill(
        include_str!("cloud/release.sh"),
        &[
            ("HEAD", t("cloud.release.head", &[("version", b.version)])),
            ("KEY", key_line()),
            ("RELEASE", quoted(&release)),
            ("PROGRAM", quoted(PROGRAM)),
            ("SUMS", quoted(SUMS)),
            ("FAIL_PLATFORM", said(&t("cloud.fail.platform", &[]), &[])),
            (
                "FAIL_PATH",
                said(&t("cloud.fail.path", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_NO_CURL", said(&t("cloud.fail.no_curl", &[]), &[])),
            ("FAIL_NO_RELEASE", said(&missing, &[])),
            ("FAIL_NO_SUM", said(&t("cloud.fail.no_sum", &[]), &[])),
            (
                "FAIL_HASH",
                said(
                    &t(
                        "cloud.fail.hash",
                        &[("want", &mark("want")), ("got", &mark("got"))],
                    ),
                    &[("want", "want"), ("got", "got")],
                ),
            ),
            (
                "FAIL_DEST",
                said(&t("cloud.fail.dest", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_NO_WORK", said(&t("cloud.fail.no_work", &[]), &[])),
            (
                "FAIL_INSTALL",
                said(&t("cloud.fail.install", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_SUM_TOOL", said(&t("cloud.fail.sum_tool", &[]), &[])),
            ("VERSION_LINE", quoted(&version_line(b))),
            ("FAIL_VERSION", fail_version(b)),
            ("FAIL_SHADOW", said(&t("cloud.fail.shadow", &[]), &[])),
        ],
    )
}

fn source_script(b: &Build) -> String {
    let dest = [("dest", "dest")];
    fill(
        include_str!("cloud/source.sh"),
        &[
            (
                "HEAD",
                t(
                    "cloud.source.head",
                    &[("version", b.version), ("commit", b.commit)],
                ),
            ),
            ("KEY", key_line()),
            // The build scripts of the crates run in the build and never see the key.
            ("KEY_VARIABLE", crate::key::VARIABLE.to_string()),
            ("REPOSITORY", quoted(&format!("{}.git", b.repository))),
            ("COMMIT", quoted(b.commit)),
            (
                "FAIL_PATH",
                said(&t("cloud.fail.path", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_NO_CARGO", said(&t("cloud.fail.no_cargo", &[]), &[])),
            (
                "FAIL_FETCH_SOURCE",
                said(&t("cloud.fail.fetch_source", &[]), &[]),
            ),
            ("FAIL_BUILD", said(&t("cloud.fail.build", &[]), &[])),
            (
                "FAIL_DEST",
                said(&t("cloud.fail.dest", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_NO_WORK", said(&t("cloud.fail.no_work", &[]), &[])),
            (
                "FAIL_INSTALL",
                said(&t("cloud.fail.install", &[("dest", &mark("dest"))]), &dest),
            ),
            ("VERSION_LINE", quoted(&version_line(b))),
            ("FAIL_VERSION", fail_version(b)),
            ("FAIL_SHADOW", said(&t("cloud.fail.shadow", &[]), &[])),
        ],
    )
}

/// The comment that names the variable of the key. The script reads no key.
fn key_line() -> String {
    t("key.cloud.comment", &[("variable", crate::key::VARIABLE)])
}

/// What `bf --version` of this build prints.
fn version_line(b: &Build) -> String {
    t("cli.version.line", &[("version", b.version)])
}

fn fail_version(b: &Build) -> String {
    said(&t("cloud.fail.version", &[("version", b.version)]), &[])
}

/// The template with each `@NAME@` filled. The values are not read again for names.
fn fill(template: &str, values: &[(&str, String)]) -> String {
    let mut out = String::new();
    for (i, part) in template.split('@').enumerate() {
        match (i % 2, values.iter().find(|(n, _)| *n == part)) {
            (0, _) => out.push_str(part),
            (_, Some((_, v))) => out.push_str(v),
            // An `@` that is no name of ours stands as it is.
            _ => {
                out.push('@');
                out.push_str(part);
                out.push('@');
            }
        }
    }
    out
}

/// A word for the shell that means exactly `s`.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// A stand-in for a value the script knows only when it runs. It holds no character the shell reads.
fn mark(name: &str) -> String {
    format!("__{name}__")
}

/// A sentence as a double-quoted word of the shell, with each mark replaced by the variable it names.
fn said(sentence: &str, variables: &[(&str, &str)]) -> String {
    let mut word = String::new();
    for c in sentence.chars() {
        if matches!(c, '\\' | '"' | '$' | '`') {
            word.push('\\');
        }
        word.push(c);
    }
    for (name, variable) in variables {
        word = word.replace(&mark(name), &format!("${{{variable}}}"));
    }
    format!("\"{word}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPOSITORY: &str = "example.invalid/owner/engine";

    fn build(commit: &str) -> Build<'_> {
        Build {
            version: "1.2.3",
            repository: REPOSITORY,
            commit,
        }
    }

    #[test]
    fn the_script_fetches_the_release_of_this_version_and_names_the_other_way() {
        let text = script(&build("0123abcd"), false).unwrap();
        let url = format!("{REPOSITORY}/releases/download/v1.2.3");
        assert!(text.contains(&url), "{text}");
        assert!(text.contains(PROGRAM) && text.contains(SUMS));
        assert!(text.contains("0123abcd"), "{text}");
        assert!(text.contains("bf cloud setup --from-source"), "{text}");
        assert!(!text.contains('@'), "a place is not filled: {text}");
        // A build that does not know its commit still has a release script.
        let text = script(&build(""), false).unwrap();
        assert!(text.contains(&url) && !text.contains("--from-source"));
    }

    #[test]
    fn the_source_script_builds_at_the_commit_of_the_build() {
        let text = script(&build("0123abcd"), true).unwrap();
        assert!(text.contains("commit='0123abcd'"), "{text}");
        assert!(text.contains("cargo build --release --locked -p bf"));
        assert!(!text.contains("releases/download"));
        assert!(!text.contains('@'), "a place is not filled: {text}");
        assert!(script(&build(""), true).is_err());
    }

    #[test]
    fn a_word_for_the_shell_keeps_quotes_and_signs() {
        assert_eq!(quoted("a'b"), r"'a'\''b'");
        assert_eq!(said("a \"b\" $c `d`", &[]), r#""a \"b\" \$c \`d\`""#);
        assert_eq!(said("in __x__", &[("x", "y")]), "\"in ${y}\"");
    }

    /// The release script run by `sh`, with a stand-in `curl` that serves a folder and a stand-in `uname`.
    #[cfg(unix)]
    mod run {
        use super::*;
        use sha2::{Digest, Sha256};
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::path::Path;
        use std::process::{Command, Output};

        fn program(path: &Path, body: &str) {
            fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }

        /// The script that builds from source, with a stand-in `git` that fetches nothing and a stand-in `cargo`
        /// that writes its environment down.
        #[test]
        fn the_build_from_source_never_sees_the_key() {
            let text = script(&build("0123abcd"), true).unwrap();
            let line = text.lines().find(|l| l.contains("cargo build")).unwrap();
            assert!(line.contains("env -u BF_PROJECT_KEY cargo build"), "{line}");
            assert!(!text.contains("unset "), "{text}");

            let tmp = tempfile::tempdir().unwrap();
            let (front, dest) = (tmp.path().join("front"), tmp.path().join("bin"));
            fs::create_dir_all(&front).unwrap();
            fs::create_dir_all(&dest).unwrap();
            let seen = tmp.path().join("seen");
            program(&front.join("git"), "[ \"$1\" != init ] || mkdir -p \"$3\"");
            program(
                &front.join("cargo"),
                &format!(
                    "env > '{}'\nmkdir -p \"$CARGO_TARGET_DIR/release\"\n\
                     printf '#!/bin/sh\\necho bf 1.2.3\\n' > \"$CARGO_TARGET_DIR/release/bf\"",
                    seen.display()
                ),
            );
            let file = tmp.path().join("setup.sh");
            fs::write(&file, text).unwrap();
            let path = format!("{}:{}:/usr/bin:/bin", front.display(), dest.display());
            let out = Command::new("sh")
                .arg(&file)
                .env("PATH", path)
                .env("BF_INSTALL_DIR", &dest)
                .env("BF_PROJECT_KEY", "a-stand-in-key")
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            let env = fs::read_to_string(&seen).unwrap();
            assert!(env.contains("CARGO_TARGET_DIR="), "{env}");
            assert!(!env.contains("BF_PROJECT_KEY") && !env.contains("a-stand-in-key"));
        }

        /// Run the script against a release that holds `served` and the checksum of `summed`.
        fn run(served: &str, summed: &str, machine: &str) -> (Output, Vec<u8>) {
            run_beside(served, summed, machine, "")
        }

        /// The same, with another `bf` earlier on the PATH when `earlier` is not empty.
        fn run_beside(
            served: &str,
            summed: &str,
            machine: &str,
            earlier: &str,
        ) -> (Output, Vec<u8>) {
            run_with(served, summed, machine, earlier, "")
        }

        /// The same, with a tool that fails when `broken` names one.
        fn run_with(
            served: &str,
            summed: &str,
            machine: &str,
            earlier: &str,
            broken: &str,
        ) -> (Output, Vec<u8>) {
            let tmp = tempfile::TempDir::new().unwrap();
            let (front, release, dest) = (
                tmp.path().join("front"),
                tmp.path().join("release"),
                tmp.path().join("dest"),
            );
            for d in [&front, &release, &dest] {
                fs::create_dir_all(d).unwrap();
            }
            // An empty body stands for a release that does not hold the program.
            if !served.is_empty() {
                program(&release.join(PROGRAM), served);
            }
            let sum: String = Sha256::digest(format!("#!/bin/sh\n{summed}\n"))
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            fs::write(release.join(SUMS), format!("{sum}  {PROGRAM}\n")).unwrap();
            if !earlier.is_empty() {
                program(&front.join("bf"), earlier);
            }
            // `curl -fsSL --retry 3 -o OUT URL`: copy the file the URL ends with to OUT.
            program(
                &front.join("curl"),
                &format!("cp \"{}/${{6##*/}}\" \"$5\"", release.display()),
            );
            program(
                &front.join("uname"),
                &format!("[ \"$1\" = -s ] && echo Linux || echo {machine}"),
            );
            if !broken.is_empty() {
                program(&front.join(broken), "exit 1");
            }
            let file = tmp.path().join("setup.sh");
            fs::write(&file, super::script(&build("0123abcd"), false).unwrap()).unwrap();
            let path = format!(
                "{}:{}:/usr/bin:/bin:/usr/sbin:/sbin",
                front.display(),
                dest.display()
            );
            let out = Command::new("sh")
                .arg(&file)
                .env("PATH", path)
                .env("BF_INSTALL_DIR", &dest)
                .output()
                .unwrap();
            let installed = fs::read(dest.join("bf")).unwrap_or_default();
            (out, installed)
        }

        #[test]
        fn a_program_that_matches_the_checksum_is_installed_and_run() {
            let (out, installed) = run("echo bf 1.2.3", "echo bf 1.2.3", "x86_64");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{err}");
            assert_eq!(String::from_utf8_lossy(&out.stdout), "bf 1.2.3\n");
            assert!(!installed.is_empty());
        }

        #[test]
        fn a_checksum_that_does_not_match_ends_the_script_and_installs_nothing() {
            let (out, installed) = run("echo changed", "echo bf 1.2.3", "x86_64");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success());
            let said = t("cloud.fail.hash", &[("want", "|"), ("got", "|")]);
            assert!(err.contains(said.split('|').next().unwrap()), "{err}");
            assert!(installed.is_empty());
            assert!(out.stdout.is_empty());
        }

        #[test]
        fn a_release_with_no_program_names_the_build_from_source() {
            let (out, installed) = run("", "echo bf", "x86_64");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{err}");
            assert!(err.contains("0123abcd"), "{err}");
            assert!(installed.is_empty());
        }

        #[test]
        fn a_program_of_another_version_ends_the_script() {
            let (out, _) = run("echo bf 1.0.0", "echo bf 1.0.0", "x86_64");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{err}");
            assert!(err.contains("1.2.3"), "{err}");
        }

        #[test]
        fn another_bf_earlier_on_the_path_ends_the_script() {
            let new = "echo bf 1.2.3";
            let (out, _) = run_beside(new, new, "x86_64", "echo bf 1.0.0");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{err}");
            assert!(err.contains(&t("cloud.fail.shadow", &[])), "{err}");
        }

        #[test]
        fn a_tool_that_fails_is_named_in_the_scripts_own_words() {
            let new = "echo bf 1.2.3";
            for (tool, key) in [
                ("mktemp", "cloud.fail.no_work"),
                ("sha256sum", "cloud.fail.sum_tool"),
                ("install", "cloud.fail.install"),
            ] {
                let (out, installed) = run_with(new, new, "x86_64", "", tool);
                let err = String::from_utf8_lossy(&out.stderr);
                assert!(!out.status.success(), "{tool}: {err}");
                let said = t(key, &[("dest", "|")]);
                assert!(
                    err.contains(said.split('|').next().unwrap()),
                    "{tool}: {err}"
                );
                assert!(installed.is_empty(), "{tool}");
            }
        }

        #[test]
        fn another_machine_is_turned_away_before_anything_is_fetched() {
            let (out, installed) = run("echo bf", "echo bf", "aarch64");
            assert!(!out.status.success());
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains(&t("cloud.fail.platform", &[])), "{err}");
            assert!(installed.is_empty());
        }
    }
}
