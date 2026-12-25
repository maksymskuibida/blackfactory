//! The failing tests of a failed run, read from its whole output, and the command that runs only them.
//! The output of `cargo nextest`, `cargo test`, XCTest and Swift Testing is read; any other runner gives
//! no names, and the callers say so plainly.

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
