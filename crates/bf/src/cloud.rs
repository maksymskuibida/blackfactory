//! The script that puts this engine on a cloud machine. The engine only prints it: it opens no connection and
//! writes nothing.
//!
//! The script fetches the Linux x86-64 program of this engine's version from the release of that version and
//! checks it against the release's checksum file, then asks it for its version and its commit. Only a program that
//! passes takes the place of the one that was installed before. The engine cannot know whether the release exists, so a
//! script whose download fails names the other way: a second script that builds the source at the commit this
//! program was built from. That commit has to be on the public repository, which the engine cannot ask, so the
//! scripts say so and name the way on when it is not.

use crate::refusal::{from_key, R};
use crate::strings::t;

/// The Linux program of a release, as the release workflow names it.
pub const PROGRAM: &str = "bf-x86_64-unknown-linux-gnu";
/// The one checksum file of a release.
pub const SUMS: &str = "SHA256SUMS";

/// The file of a release that holds the commit `PROGRAM` was built from. Releases made before it was added lack it.
pub const ORIGIN: &str = "bf-x86_64-unknown-linux-gnu.commit";
/// How much of a commit `bf --version` prints.
const SHORT: usize = 12;

/// What the script needs to know of a build.
pub struct Build<'a> {
    pub version: &'a str,
    /// The public repository, with no `.git` and no trailing slash.
    pub repository: &'a str,
    /// The commit the build was made from, or empty.
    pub commit: &'a str,
    /// The newest commit of the build's history that the clone knew to be on the public repository when the
    /// build was made, or empty.
    pub public: &'a str,
}

/// The build of the running program, as the build script recorded it.
pub fn this_build() -> Build<'static> {
    Build {
        version: env!("CARGO_PKG_VERSION"),
        repository: env!("CARGO_PKG_REPOSITORY"),
        commit: env!("BF_BUILD_COMMIT"),
        public: env!("BF_BUILD_PUBLIC"),
    }
}

/// What `bf --version` prints for a build from `commit`, empty where it was built without git. `changed` says
/// that the working tree had changes.
pub fn version_line(version: &str, commit: &str, changed: bool) -> String {
    if commit.is_empty() {
        return t("cli.version.line_no_git", &[("version", version)]);
    }
    let short = commit.get(..SHORT).unwrap_or(commit);
    let values = [("version", version), ("commit", short)];
    if changed {
        t("cli.version.line_changed", &values)
    } else {
        t("cli.version.line_commit", &values)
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
    // What to say when the program, or a file fetched after it, cannot be downloaded.
    let missing = |key: &str| {
        let file = mark("file");
        let values = [
            ("version", b.version),
            ("commit", b.commit),
            ("file", file.as_str()),
        ];
        let sentence = if b.commit.is_empty() {
            t(key, &values)
        } else {
            t(&format!("{key}_commit"), &values) + " " + &way_on(b)
        };
        said(&sentence, &[("file", "file")])
    };
    let mut head = t("cloud.release.head", &[("version", b.version)]);
    if !b.commit.is_empty() {
        head += &comment(t("cloud.release.head_commit", &[("commit", b.commit)]));
        head += &comment(way_on(b));
    }
    // The line of a build with changes, for any commit.
    let line = t(
        "cli.version.line_changed",
        &[("version", b.version), ("commit", &mark("any"))],
    );
    let changed: Vec<String> = line.split(&mark("any")).map(quoted).collect();
    let refused = |key: &str| {
        said(
            &t(
                key,
                &[
                    ("version", b.version),
                    ("commit", &mark("commit")),
                    ("said", &mark("said")),
                ],
            ),
            &[("commit", "commit"), ("said", "said")],
        )
    };
    fill(
        concat!(
            include_str!("cloud/release.sh"),
            include_str!("cloud/place.sh")
        ),
        &[
            ("HEAD", head),
            ("KEY", key_line()),
            ("RELEASE", quoted(&release)),
            ("PROGRAM", quoted(PROGRAM)),
            ("ORIGIN", quoted(ORIGIN)),
            ("SUMS", quoted(SUMS)),
            ("FAIL_PLATFORM", said(&t("cloud.fail.platform", &[]), &[])),
            (
                "FAIL_PATH",
                said(&t("cloud.fail.path", &[("dest", &mark("dest"))]), &dest),
            ),
            ("FAIL_NO_CURL", said(&t("cloud.fail.no_curl", &[]), &[])),
            ("FAIL_NO_RELEASE", missing("cloud.fail.no_release")),
            ("FAIL_NO_FILE", missing("cloud.fail.no_file")),
            ("FAIL_NO_RUN", no_run()),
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
            (
                "VERSION_LINE",
                quoted(&t("cli.version.line", &[("version", b.version)])),
            ),
            ("CHANGED_LINE", changed.join("*")),
            ("SHORT", SHORT.to_string()),
            (
                "COMMIT_LINE",
                said(
                    &t(
                        "cli.version.line_commit",
                        &[("version", b.version), ("commit", &mark("short"))],
                    ),
                    &[("short", "short")],
                ),
            ),
            ("FAIL_VERSION", refused("cloud.fail.version")),
            ("FAIL_LINES", refused("cloud.fail.lines")),
            ("FAIL_CHANGED", refused("cloud.fail.changed")),
            ("FAIL_COMMIT", refused("cloud.fail.commit")),
            ("NO_COMMIT", said(&t("cloud.no_commit_file", &[]), &[])),
            ("FAIL_SHADOW", said(&t("cloud.fail.shadow", &[]), &[])),
        ],
    )
}

fn source_script(b: &Build) -> String {
    let dest = [("dest", "dest")];
    fill(
        concat!(
            include_str!("cloud/source.sh"),
            include_str!("cloud/place.sh")
        ),
        &[
            (
                "HEAD",
                t(
                    "cloud.source.head",
                    &[("version", b.version), ("commit", b.commit)],
                ) + &comment(way_on(b)),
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
                said(
                    &format!(
                        "{} {}",
                        t("cloud.fail.fetch_source", &[("commit", b.commit)]),
                        way_on(b)
                    ),
                    &[],
                ),
            ),
            ("FAIL_NO_RUN", no_run()),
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
            (
                "VERSION_LINE",
                quoted(&version_line(b.version, b.commit, false)),
            ),
            (
                "FAIL_VERSION",
                said(
                    &t(
                        "cloud.fail.version_commit",
                        &[
                            ("version", b.version),
                            ("commit", b.commit),
                            ("said", &mark("said")),
                        ],
                    ),
                    &[("said", "said")],
                ),
            ),
            ("FAIL_SHADOW", said(&t("cloud.fail.shadow", &[]), &[])),
        ],
    )
}

/// The refusal of a temporary folder that runs no program.
fn no_run() -> String {
    said(
        &t("cloud.fail.no_run", &[("work", &mark("work"))]),
        &[("work", "work")],
    )
}

/// What to do when the commit of the build is not on the public repository.
fn way_on(b: &Build) -> String {
    if b.public.is_empty() || b.public == b.commit {
        t("cloud.way_on", &[])
    } else {
        t("cloud.way_on.commit", &[("public", b.public)])
    }
}

/// One more comment line under the first of a script.
fn comment(sentence: String) -> String {
    format!("\n# {sentence}")
}

/// The comment that names the variable of the key. The script reads no key.
fn key_line() -> String {
    t("key.cloud.comment", &[("variable", crate::key::VARIABLE)])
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
            public: "",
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
    fn both_scripts_say_that_the_commit_must_be_public_and_name_the_way_on() {
        for (public, way) in [
            ("", t("cloud.way_on", &[])),
            ("0123abcd", t("cloud.way_on", &[])),
            (
                "the-public-commit",
                t("cloud.way_on.commit", &[("public", "the-public-commit")]),
            ),
        ] {
            let b = Build {
                public,
                ..build("0123abcd")
            };
            for (from_source, failure) in [
                (
                    false,
                    t(
                        "cloud.fail.no_release_commit",
                        &[("version", "1.2.3"), ("commit", "0123abcd")],
                    ),
                ),
                (
                    true,
                    t("cloud.fail.fetch_source", &[("commit", "0123abcd")]),
                ),
            ] {
                let text = script(&b, from_source).unwrap();
                assert!(text.contains(&format!("\n# {way}\n")), "{text}");
                let said = said(&format!("{failure} {way}"), &[]);
                assert!(text.contains(&said), "{said}\n{text}");
                let head: Vec<&str> = text.lines().take_while(|l| *l != "set -eu").collect();
                assert!(head.iter().all(|l| l.starts_with('#')), "{text}");
                let head = head.join("\n");
                assert!(head.contains("0123abcd") && head.contains("public repository"));
                assert!(failure.contains("public repository"), "{failure}");
            }
        }
    }

    #[test]
    fn both_heads_say_who_can_read_the_key_and_where_the_steps_are() {
        let doc = include_str!("../../../docs/using.md");
        for from_source in [false, true] {
            let text = script(&build("0123abcd"), from_source).unwrap();
            let head: Vec<&str> = text.lines().take_while(|l| *l != "set -eu").collect();
            let head = head.join("\n");
            for part in [
                crate::key::VARIABLE,
                "environment variable",
                "every session",
                "docs/using.md",
            ] {
                assert!(head.contains(part), "{part}: {head}");
            }
            assert!(!text.to_lowercase().contains("secret"), "{text}");
            let section = head.split('"').nth(1).unwrap();
            assert!(doc.contains(&format!("\n### {section}\n")), "{section}");
        }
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
                     printf '#!/bin/sh\\necho bf 1.2.3, commit 0123abcd\\n' > \"$CARGO_TARGET_DIR/release/bf\"\n\
                     chmod 755 \"$CARGO_TARGET_DIR/release/bf\"",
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

        /// What stands in the folder of the program before a script runs.
        const OLD: &str = "echo bf 0.9.0";

        fn old() -> Vec<u8> {
            format!("#!/bin/sh\n{OLD}\n").into_bytes()
        }

        /// Run the script that builds from source over an old program, with a stand-in `cargo` whose program says
        /// `line`. Returns what is installed afterwards too.
        fn run_source(line: &str) -> (Output, Vec<u8>) {
            let tmp = tempfile::tempdir().unwrap();
            let (front, dest) = (tmp.path().join("front"), tmp.path().join("bin"));
            fs::create_dir_all(&front).unwrap();
            fs::create_dir_all(&dest).unwrap();
            program(&dest.join("bf"), OLD);
            program(&front.join("git"), "[ \"$1\" != init ] || mkdir -p \"$3\"");
            program(
                &front.join("cargo"),
                &format!(
                    "mkdir -p \"$CARGO_TARGET_DIR/release\"\n\
                     printf '#!/bin/sh\\necho \"{line}\"\\n' > \"$CARGO_TARGET_DIR/release/bf\"\n\
                     chmod 755 \"$CARGO_TARGET_DIR/release/bf\""
                ),
            );
            let file = tmp.path().join("setup.sh");
            fs::write(&file, script(&build("0123abcd"), true).unwrap()).unwrap();
            let path = format!("{}:{}:/usr/bin:/bin", front.display(), dest.display());
            let out = Command::new("sh")
                .arg(&file)
                .env("PATH", path)
                .env("BF_INSTALL_DIR", &dest)
                .output()
                .unwrap();
            assert_eq!(fs::read_dir(&dest).unwrap().count(), 1, "a file is left");
            (out, fs::read(dest.join("bf")).unwrap())
        }

        #[test]
        fn a_build_from_source_must_say_the_commit_of_the_script() {
            let (out, installed) = run_source("bf 1.2.3, commit 0123abcd");
            assert!(out.status.success());
            assert_ne!(installed, old());
            for line in [
                "bf 1.2.3",
                "bf 1.2.3, commit another",
                "bf 1.2.3, commit 0123abcd, changed files",
                "bf 1.2.3, built without git, so the commit is not known",
                "bf 1.2.3, commit 0123abcd\nThis is a test build",
            ] {
                let (out, installed) = run_source(line);
                assert!(!out.status.success(), "{line}");
                assert_eq!(installed, old(), "{line}");
                let said = t(
                    "cloud.fail.version_commit",
                    &[
                        ("version", "1.2.3"),
                        ("commit", "0123abcd"),
                        ("said", line.lines().next().unwrap()),
                    ],
                );
                let err = String::from_utf8_lossy(&out.stderr);
                assert!(err.contains(&said), "{err}");
            }
        }

        #[test]
        fn a_release_of_this_version_may_name_its_commit() {
            let line = "echo 'bf 1.2.3, commit another'";
            let (out, _) = run(line, line, "x86_64");
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{err}");
        }

        #[test]
        fn a_version_that_only_begins_alike_ends_the_script() {
            let (out, _) = run("echo bf 1.2.30", "echo bf 1.2.30", "x86_64");
            assert!(!out.status.success());
        }

        #[test]
        fn a_program_of_another_commit_earlier_on_the_path_ends_the_script() {
            let line = "echo 'bf 1.2.3, commit another'";
            let other = "echo 'bf 1.2.3, commit third'";
            let (out, _) = run_beside(line, line, "x86_64", other);
            assert!(!out.status.success());
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains(&t("cloud.fail.shadow", &[])), "{err}");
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
            run_case(&Case {
                served,
                summed,
                machine,
                earlier,
                broken,
                ..Case::default()
            })
        }

        /// A release and a machine to run the script on. An empty text stands for what is not there.
        #[derive(Default)]
        struct Case<'a> {
            served: &'a str,
            summed: &'a str,
            machine: &'a str,
            /// Another `bf` earlier on the PATH.
            earlier: &'a str,
            /// A tool that fails.
            broken: &'a str,
            /// The file with the commit, as the checksum file knows it.
            commit: &'a str,
            /// The file with the commit as it is served, where that differs. `-` serves none.
            commit_served: &'a str,
            /// The program that was installed before.
            before: &'a str,
            /// A tool and what a stand-in for it does.
            stand_in: (&'a str, &'a str),
            /// Links to make before the script runs, each a name and where it leads, below the temporary folder.
            links: &'a [(&'a str, &'a str)],
        }

        /// A release whose program says `line`, over an old program.
        fn over_old<'a>(line: &'a str, commit: &'a str) -> Case<'a> {
            Case {
                served: line,
                summed: line,
                machine: "x86_64",
                commit,
                before: OLD,
                ..Case::default()
            }
        }

        fn sum_of(bytes: &[u8]) -> String {
            Sha256::digest(bytes)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        }

        fn run_case(c: &Case) -> (Output, Vec<u8>) {
            let tmp = tempfile::TempDir::new().unwrap();
            let (front, release, dest) = (
                tmp.path().join("front"),
                tmp.path().join("release"),
                tmp.path().join("dest"),
            );
            for d in [&front, &release, &dest] {
                fs::create_dir_all(d).unwrap();
            }
            if !c.served.is_empty() {
                program(&release.join(PROGRAM), c.served);
            }
            let sum = sum_of(format!("#!/bin/sh\n{}\n", c.summed).as_bytes());
            let mut sums = format!("{sum}  {PROGRAM}\n");
            if !c.commit.is_empty() {
                sums += &format!("{}  {ORIGIN}\n", sum_of(c.commit.as_bytes()));
                match c.commit_served {
                    "" => fs::write(release.join(ORIGIN), c.commit).unwrap(),
                    "-" => {}
                    other => fs::write(release.join(ORIGIN), other).unwrap(),
                }
            }
            fs::write(release.join(SUMS), sums).unwrap();
            if !c.earlier.is_empty() {
                program(&front.join("bf"), c.earlier);
            }
            if !c.before.is_empty() {
                program(&dest.join("bf"), c.before);
            }
            // `curl -fsSL --retry 3 -o OUT URL`: copy the file the URL ends with to OUT.
            program(
                &front.join("curl"),
                &format!("cp \"{}/${{6##*/}}\" \"$5\"", release.display()),
            );
            program(
                &front.join("uname"),
                &format!("[ \"$1\" = -s ] && echo Linux || echo {}", c.machine),
            );
            if !c.broken.is_empty() {
                program(&front.join(c.broken), "exit 1");
            }
            if !c.stand_in.0.is_empty() {
                program(&front.join(c.stand_in.0), c.stand_in.1);
            }
            for (name, to) in c.links {
                let name = tmp.path().join(name);
                fs::create_dir_all(name.parent().unwrap()).unwrap();
                std::os::unix::fs::symlink(to, name).unwrap();
            }
            let file = tmp.path().join("setup.sh");
            fs::write(&file, super::script(&build("0123abcd"), false).unwrap()).unwrap();
            // `links` is the folder of the links a case makes, earlier on the PATH than the installed program.
            let path = format!(
                "{}:{}:{}:/usr/bin:/bin:/usr/sbin:/sbin",
                front.display(),
                tmp.path().join("links").display(),
                dest.display()
            );
            let out = Command::new("sh")
                .arg(&file)
                .env("PATH", path)
                .env("BF_INSTALL_DIR", &dest)
                .output()
                .unwrap();
            let installed = fs::read(dest.join("bf")).unwrap_or_default();
            let left = fs::read_dir(&dest).unwrap().count();
            assert_eq!(left, usize::from(!installed.is_empty()), "a file is left");
            (out, installed)
        }

        /// The script refuses the release in the words of `key`, and the old program is as it was.
        fn refused_over_old(c: &Case, key: &str) {
            let (out, installed) = run_case(c);
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{key}: {err}");
            let words = t(
                key,
                &[
                    ("version", "1.2.3"),
                    ("commit", "|"),
                    ("dest", "|"),
                    ("want", "|"),
                    ("said", "|"),
                    ("file", "|"),
                    ("work", "|"),
                ],
            );
            assert!(
                err.contains(words.split('|').next().unwrap()),
                "{key}: {err}"
            );
            assert_eq!(installed, old(), "{key}");
            assert!(out.stdout.is_empty(), "{key}");
        }

        const FULL: &str = "0123456789abcdef0123456789abcdef01234567\n";
        const CLEAN: &str = "echo 'bf 1.2.3, commit 0123456789ab'";

        #[test]
        fn a_program_that_passes_takes_the_place_of_the_old_one() {
            let (out, installed) = run_case(&over_old(CLEAN, FULL));
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{err}");
            assert_eq!(installed, format!("#!/bin/sh\n{CLEAN}\n").into_bytes());
            assert!(err.is_empty(), "the commit was checked: {err}");
        }

        #[test]
        fn a_refused_run_leaves_the_old_program_as_it_was() {
            let c = |line| over_old(line, "");
            refused_over_old(&c("echo bf 1.0.0"), "cloud.fail.version");
            refused_over_old(&c("echo bf 1.2.3; exit 1"), "cloud.fail.version");
            let mut other = c(CLEAN);
            other.summed = "echo another";
            refused_over_old(&other, "cloud.fail.hash");
            let mut earlier = c(CLEAN);
            earlier.earlier = "echo bf 1.0.0";
            refused_over_old(&earlier, "cloud.fail.shadow");
            for tool in ["install", "mv"] {
                let mut broken = c(CLEAN);
                broken.broken = tool;
                refused_over_old(&broken, "cloud.fail.install");
            }
        }

        #[test]
        fn a_program_of_another_commit_than_the_release_says_is_refused() {
            for line in [
                "echo 'bf 1.2.3, commit another'",
                "echo 'bf 1.2.3, commit 012345'",
                "echo 'bf 1.2.3'",
                "echo 'bf 1.2.3, built without git, so the commit is not known'",
            ] {
                refused_over_old(&over_old(line, FULL), "cloud.fail.commit");
            }
        }

        #[test]
        fn a_file_with_the_commit_that_is_missing_or_changed_is_refused() {
            let mut c = over_old(CLEAN, FULL);
            c.commit_served = "-";
            refused_over_old(&c, "cloud.fail.no_file_commit");
            let (out, _) = run_case(&c);
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains(&format!("The file {ORIGIN} of")), "{err}");
            c.commit_served = "another";
            refused_over_old(&c, "cloud.fail.hash");
        }

        #[test]
        fn a_release_without_the_commit_is_accepted_with_one_line_that_says_so() {
            let (out, installed) = run_case(&over_old(CLEAN, ""));
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success(), "{err}");
            assert_eq!(err, t("cloud.no_commit_file", &[]) + "\n");
            assert_ne!(installed, old());
        }

        #[test]
        fn a_program_with_changed_files_or_more_than_one_line_is_refused() {
            let changed = "echo 'bf 1.2.3, commit 0123456789ab, changed files'";
            let lines = format!("{CLEAN}; echo This is a test build");
            let beside = format!("{CLEAN}; echo a warning >&2");
            for commit in ["", FULL] {
                refused_over_old(&over_old(changed, commit), "cloud.fail.changed");
                refused_over_old(&over_old(&lines, commit), "cloud.fail.lines");
                refused_over_old(&over_old(&beside, commit), "cloud.fail.lines");
            }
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
        fn a_link_that_leads_to_the_installed_program_is_no_other_bf() {
            for links in [
                &[("links/bf", "../dest/bf")][..],
                &[("links/bf", "../more/step"), ("more/step", "../dest/bf")][..],
            ] {
                let mut c = over_old(CLEAN, FULL);
                c.links = links;
                let (out, installed) = run_case(&c);
                let err = String::from_utf8_lossy(&out.stderr);
                assert!(out.status.success(), "{links:?}: {err}");
                assert_ne!(installed, old(), "{links:?}");
            }
        }

        /// The installed name is a link too: a link to where it leads would run the old program after the install.
        #[test]
        fn a_link_past_the_installed_name_is_refused_and_nothing_changes() {
            let mut c = over_old(CLEAN, FULL);
            c.before = "";
            c.links = &[
                ("dest/bf", "../front/uname"),
                ("links/bf", "../front/uname"),
            ];
            let (out, installed) = run_case(&c);
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success(), "{err}");
            assert!(err.contains(&t("cloud.fail.shadow", &[])), "{err}");
            assert!(installed.starts_with(b"#!/bin/sh\n[ "), "it was replaced");
        }

        #[test]
        fn a_temporary_folder_that_runs_nothing_is_named_with_what_to_do() {
            // A `chmod` that gives no right to run stands for a folder mounted noexec.
            let mut c = over_old(CLEAN, FULL);
            c.stand_in = ("chmod", "exit 0");
            refused_over_old(&c, "cloud.fail.no_run");
            let (out, _) = run_case(&c);
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(err.contains("TMPDIR") && !err.contains("Permission denied"));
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
