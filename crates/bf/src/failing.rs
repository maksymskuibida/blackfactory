//! The failing tests of a failed run, read from its whole output, and the command that runs only them.
//! The output of `cargo nextest`, `cargo test`, XCTest and Swift Testing is read; any other runner gives
//! no names, and the callers say so plainly.

use crate::plan::targets::VALUE_FLAGS;

/// The failing tests in the whole output of a run, each with the first lines of its own output.
pub fn failing_tests(output: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = output.lines().collect();
    // Each name with the word to look for in the lines that explain it.
    let mut names: Vec<(String, String)> = Vec::new();
    for l in &lines {
        let t = l.trim();
        let found = if t.starts_with("FAIL [")
            || t.starts_with("TIMEOUT [")
            || t.starts_with("SIGABRT [")
        {
            t.split_once("] ")
                .and_then(|(_, rest)| rest.split_whitespace().last())
                .map(|n| (n.to_string(), n.to_string()))
        } else if t.starts_with("test ") && t.ends_with("... FAILED") {
            t.strip_prefix("test ")
                .and_then(|r| r.strip_suffix("... FAILED"))
                .map(|n| (n.trim().to_string(), n.trim().to_string()))
        } else if let Some(r) = t.strip_prefix("Test Case '") {
            r.split_once("' failed").and_then(|(id, _)| xctest_name(id))
        } else if let Some(r) = t
            .strip_prefix("\u{2718} Test ")
            .filter(|r| !r.starts_with("run with "))
        {
            r.split_once(" failed after").map(|(n, _)| {
                let n = n.trim().trim_matches('"').to_string();
                (n.clone(), n)
            })
        } else {
            None
        };
        if let Some((n, key)) = found {
            if !n.is_empty() && !names.iter().any(|(x, _)| x == &n) {
                names.push((n, key));
            }
        }
    }
    names
        .into_iter()
        .map(|(n, key)| {
            let at = lines.iter().position(|l| {
                let t = l.trim();
                t.starts_with("---")
                    && t.contains(&n)
                    && (t.contains("STDERR") || t.contains("STDOUT") || t.contains("stdout"))
            });
            let head = match at {
                Some(i) => lines[i + 1..]
                    .iter()
                    .take_while(|l| !l.trim().starts_with("---") && !l.trim().is_empty())
                    .take(6)
                    .copied()
                    .collect::<Vec<_>>()
                    .join("\n"),
                // XCTest and Swift Testing print the reason on a line of its own, before the verdict.
                None => lines
                    .iter()
                    .filter(|l| {
                        l.contains("error:") && l.contains(key.rsplit('/').next().unwrap_or(&key))
                    })
                    .take(6)
                    .copied()
                    .collect::<Vec<_>>()
                    .join("\n"),
            };
            (n, head)
        })
        .collect()
}

/// The name of an XCTest case as the `--filter` of `swift test` takes it (`Module.Class/method`), and the
/// word that its error lines carry. The macOS form is `-[Module.Class method]`, the Linux one `Class.method`.
fn xctest_name(id: &str) -> Option<(String, String)> {
    let id = id.trim();
    if let Some(inner) = id.strip_prefix("-[").and_then(|x| x.strip_suffix(']')) {
        let (class, method) = inner.split_once(' ')?;
        return Some((format!("{class}/{method}"), method.to_string()));
    }
    let (class, method) = id.rsplit_once('.')?;
    Some((format!("{class}/{method}"), method.to_string()))
}

/// A word of a shell command: bare when it holds only safe characters, else in single quotes.
fn word(w: &str) -> String {
    if !w.is_empty()
        && w.chars()
            .all(|c| c.is_ascii_alphanumeric() || "_:./=-+".contains(c))
    {
        w.to_string()
    } else {
        format!("'{}'", w.replace('\'', "'\\''"))
    }
}

/// A swift filter is a regular expression over `Module.Class/method`: the characters it reads are escaped.
fn regex_word(w: &str) -> String {
    let mut o = String::new();
    for c in w.chars() {
        if "()[]{}.*+?^$|\\".contains(c) {
            o.push('\\');
        }
        o.push(c);
    }
    word(&o)
}

/// Flags the test program takes a value for, after `--`.
const PROGRAM_VALUE_FLAGS: &[&str] = &[
    "--test-threads",
    "--format",
    "--color",
    "--logfile",
    "--shuffle-seed",
    "--report-time",
    "--ensure-time",
];

/// The command that runs only `names` in the way `command` (its words, as the check ran them) runs the whole
/// check. It reads `cargo test`, `cargo nextest run` and `swift test`; None for any other command, for a name
/// the runner cannot be told by, or for no name at all.
pub fn rerun_command(command: &[String], names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let words: Vec<&str> = command.iter().map(String::as_str).collect();
    let mut out: Vec<String> = Vec::new();
    let mut i;
    let cargo = words.first() == Some(&"cargo");
    if cargo {
        out.push(word(words[0]));
        i = 1;
        if words.get(i).is_some_and(|w| w.starts_with('+')) {
            out.push(word(words[i]));
            i += 1;
        }
        match (words.get(i), words.get(i + 1)) {
            (Some(&"test"), _) => {
                out.push("test".into());
                i += 1;
            }
            (Some(&"nextest"), Some(&"run")) => {
                out.push("nextest".into());
                out.push("run".into());
                i += 2;
            }
            _ => return None,
        }
    } else if words.first() == Some(&"swift") && words.get(1) == Some(&"test") {
        out.push("swift".into());
        out.push("test".into());
        i = 2;
        // A swift filter names a test by `Module.Class/method`: only the XCTest form and the function form
        // of Swift Testing name a test that way.
        if names.iter().any(|n| !n.contains('/') && !n.ends_with(')')) {
            return None;
        }
    } else {
        return None;
    }
    let drop: &[&str] = if cargo {
        &["-E", "--filterset", "--filter-expr"]
    } else {
        &["--filter", "--skip"]
    };
    let mut program: Vec<String> = Vec::new();
    while i < words.len() {
        let w = words[i];
        i += 1;
        if w == "--" {
            // What the test program was given stays, but for the filters it was given.
            while i < words.len() {
                let a = words[i];
                i += 1;
                let flag = a.split_once('=').map_or(a, |(f, _)| f);
                if a == "--skip" || flag == "--skip" || a == "--exact" {
                    if a == "--skip" {
                        i += 1;
                    }
                } else if a.starts_with('-') {
                    program.push(word(a));
                    if PROGRAM_VALUE_FLAGS.contains(&a) {
                        if let Some(v) = words.get(i) {
                            program.push(word(v));
                            i += 1;
                        }
                    }
                }
            }
            break;
        }
        if w.starts_with('-') {
            let flag = w.split_once('=').map_or(w, |(f, _)| f);
            let takes = (drop.contains(&flag) || (cargo && VALUE_FLAGS.contains(&flag)))
                && !w.contains('=');
            let value = if takes {
                let v = words.get(i).copied();
                i += 1;
                v
            } else {
                None
            };
            if !drop.contains(&flag) {
                out.push(word(w));
                if let Some(v) = value {
                    out.push(word(v));
                }
            }
        } else if !cargo {
            out.push(word(w));
        }
        // A bare word of `cargo test` is a name filter: it goes.
    }
    if cargo {
        out.push("--".into());
        out.extend(program);
        out.push("--exact".into());
        out.extend(names.iter().map(|n| word(n)));
    } else {
        for n in names {
            out.push("--filter".into());
            out.push(regex_word(n));
        }
    }
    Some(out.join(" "))
}
