//! The two checks of the artifact table that read beyond the table (C-43; R-85, acceptances 3 and 4).
//!
//! The first scans every file of `crates/bf/src/` for a read of `--token` and fails when a command
//! form that reads it has no row of the table (C-31). The second compares the parts of each row with
//! the parts named under `## Result` of the skill of the kind that writes the artifact (C-39).
//!
//! The scan takes the source tree as it finds it and derives the places that read `--token` from it:
//! the function that holds each read, and the arm of a subcommand of a string pattern inside it. Each
//! place is listed with the command forms it serves, so a change that keeps the places leaves the
//! scan passing, and a new function or a new subcommand that reads the token has no entry and fails
//! with its place named.

use bf::artifacts::{Row, ROWS};
use bf::roles::kinds;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn src() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in fs::read_dir(dir).unwrap().map(|e| e.unwrap()) {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The scan of the source for the command forms that read `--token`.

/// What a place that reads `--token` is: the command forms it serves, each of which has a row of the
/// table, or the reason it serves none because it only routes or recognises a token.
#[derive(Clone, Copy)]
enum Reads {
    Forms(&'static [&'static str]),
    Routes(&'static str),
}

use Reads::{Forms, Routes};

/// The places of `crates/bf/src/` that read `--token`, at the base of this checkpoint. A place is the
/// function that holds a read, keyed `file::function`, and when the function dispatches on a
/// subcommand of a string pattern, the arm of it that holds the read, keyed `file::function::arm`.
/// The scan derives the places from the source, so a read in a function or an arm that is not listed
/// here fails whatever file it lies in.
const SITES: &[(&str, Reads)] = &[
    (
        "cli.rs::judge_findings",
        Forms(&["bf unit accept --judge", "bf checkpoint finding --judge"]),
    ),
    (
        "cli.rs::judge_release",
        Forms(&["bf unit release --judge", "bf checkpoint release --judge"]),
    ),
    (
        "cli.rs::worker_intent",
        Routes("it recognises the token of a worker to place the call, and takes nothing in"),
    ),
    (
        "cli.rs::token_place",
        Routes("it recognises the token of a worker to place the call, and takes nothing in"),
    ),
    (
        "cli/amend.rs::cmd_amend::Some(\"judge\")",
        Forms(&["bf amend judge"]),
    ),
    (
        "cli/checkpoint.rs::cmd_checkpoint::Some(\"scope\")",
        Forms(&["bf checkpoint scope"]),
    ),
    (
        "cli/evidence.rs::cmd_evidence::\"run\"",
        Forms(&["bf evidence run --judge"]),
    ),
    (
        "cli/evidence.rs::cmd_evidence::\"attach\"",
        Forms(&["bf evidence attach"]),
    ),
    (
        "cli/group.rs::cmd_group::\"roles\" if sub == \"claim\"",
        Forms(&["bf roles claim"]),
    ),
    (
        "cli/knowledge.rs::cmd_knowledge::\"put\"",
        Forms(&["bf knowledge put"]),
    ),
    (
        "cli/record.rs::check_record",
        Forms(&["bf record put", "bf record apply"]),
    ),
    ("cli/record/batch.rs::check", Forms(&["bf record put"])),
    ("cli/record/batch.rs::copy_rules", Forms(&["bf record put"])),
    ("cli/report.rs::cmd_report", Forms(&["bf report"])),
    (
        "cli/review.rs::cmd_review::Some(\"split\")",
        Forms(&["bf review split"]),
    ),
    ("cli/rules.rs::cmd_propose", Forms(&["bf rules propose"])),
    ("cli/space/edit.rs::session_of", Forms(&["bf space edit"])),
    ("cli/space/show.rs::cmd_show", Forms(&["bf space show"])),
    (
        "cli/unit.rs::cmd_unit::\"restore\"",
        Forms(&["bf unit restore"]),
    ),
    (
        "guard/kind.rs::claim_token",
        Routes("the guard reads the token of a claim to bind the agent, and takes nothing in"),
    ),
];

/// A read of `--token` found in the source: where it is and the block that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Site {
    key: String,
    /// The text of the block of the function, or of the arm, that holds the read.
    block: String,
}

/// The text with each comment, and the inside of each string and char literal if `strings`, replaced
/// by spaces. Newlines stay and the length stays, so an offset of the result is one of the source.
fn mask(src: &str, strings: bool) -> String {
    let b = src.as_bytes();
    let mut out = b.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut out[from..to] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let ident = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'/' && b.get(i + 1) == Some(&b'/') {
            let end = b[i..].iter().position(|&x| x == b'\n').map_or(b.len(), |n| i + n);
            blank(&mut out, i, end);
            i = end;
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let mut depth = 0;
            let mut j = i;
            while j < b.len() {
                if b[j..].starts_with(b"/*") {
                    depth += 1;
                    j += 2;
                } else if b[j..].starts_with(b"*/") {
                    depth -= 1;
                    j += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    j += 1;
                }
            }
            blank(&mut out, i, j);
            i = j;
        } else if c == b'r' && (i == 0 || !ident(b[i - 1])) && {
            let mut j = i + 1;
            while b.get(j) == Some(&b'#') {
                j += 1;
            }
            b.get(j) == Some(&b'"')
        } {
            let mut j = i + 1;
            while b[j] == b'#' {
                j += 1;
            }
            let hashes = j - i - 1;
            let mut close = vec![b'"'];
            close.extend(std::iter::repeat_n(b'#', hashes));
            let start = j + 1;
            let end = b[start..]
                .windows(close.len())
                .position(|w| w == close.as_slice())
                .map_or(b.len(), |n| start + n);
            if strings {
                blank(&mut out, start, end);
            }
            i = (end + close.len()).min(b.len());
        } else if c == b'"' {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && b[j] != b'"' {
                j += if b[j] == b'\\' { 2 } else { 1 };
            }
            let end = j.min(b.len());
            if strings {
                blank(&mut out, start, end);
            }
            i = end + 1;
        } else if c == b'\'' {
            // A char literal is `'x'` or `'\..'`; anything else is a lifetime.
            let end = if b.get(i + 1) == Some(&b'\\') {
                b[i + 2..].iter().position(|&x| x == b'\'').map(|n| i + 2 + n)
            } else {
                let width = src[i + 1..].chars().next().map_or(0, char::len_utf8);
                (b.get(i + 1 + width) == Some(&b'\'')).then_some(i + 1 + width)
            };
            match end {
                Some(e) => {
                    if strings {
                        blank(&mut out, i + 1, e);
                    }
                    i = e + 1;
                }
                None => i += 1,
            }
        } else {
            i += 1;
        }
    }
    String::from_utf8(out).expect("masking keeps the text valid")
}

/// Every `{ ... }` block of masked text, as `(open, close)` offsets of its braces.
fn blocks(masked: &str) -> Vec<(usize, usize)> {
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for (i, c) in masked.bytes().enumerate() {
        match c {
            b'{' => stack.push(i),
            b'}' => {
                if let Some(o) = stack.pop() {
                    out.push((o, i));
                }
            }
            _ => {}
        }
    }
    out.sort();
    out
}

/// The text before a block's opening brace back to the end of the statement or block before it.
fn header<'a>(code: &'a str, masked: &str, open: usize) -> &'a str {
    let from = masked[..open]
        .rfind([';', '{', '}'])
        .map_or(0, |n| n + 1);
    &code[from..open]
}

/// The name of the function a block header opens, if it opens one.
fn fn_name(header: &str) -> Option<String> {
    let at = header
        .match_indices("fn ")
        .filter(|(i, _)| {
            *i == 0
                || !header.as_bytes()[i - 1].is_ascii_alphanumeric()
                    && header.as_bytes()[i - 1] != b'_'
        })
        .map(|(i, _)| i)
        .last()?;
    let name: String = header[at + 3..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

/// The string pattern of a subcommand a block header opens (`"put" =>`, `Some("judge") =>`, or
/// `if args.pos.get(1) == Some("scope")`), if it opens one; any other block is no dispatch.
fn arm_pattern(header: &str) -> Option<String> {
    if let Some(line) = header.lines().rev().find(|l| l.contains("=>")) {
        let pattern = line[..line.find("=>")?].trim();
        if pattern.starts_with('"') || pattern.starts_with("Some(\"") {
            return Some(pattern.to_string());
        }
    }
    let line = header.lines().next_back().filter(|l| l.trim_start().starts_with("if "))?;
    let at = line.find("== Some(\"")? + 3;
    let end = line[at..].find(')')? + at + 1;
    Some(line[at..end].to_string())
}

/// The places of a file that read `--token`: for each read the function that holds it and the arm of
/// a string pattern inside the function that holds it, with the text of that block.
fn token_sites(file: &str, text: &str) -> Vec<Site> {
    let code = mask(text, false);
    let masked = mask(text, true);
    let all = blocks(&masked);
    let mut out: Vec<Site> = Vec::new();
    for (at, _) in code.match_indices("flag(\"token\")") {
        let around: Vec<(usize, usize)> = all
            .iter()
            .copied()
            .filter(|(o, c)| *o < at && at < *c)
            .collect();
        let func = around
            .iter()
            .rev()
            .find_map(|&(o, c)| fn_name(header(&code, &masked, o)).map(|n| (n, o, c)));
        let Some((name, fo, fc)) = func else {
            out.push(Site {
                key: format!("{file}::(outside a function)"),
                block: String::new(),
            });
            continue;
        };
        let arm = around
            .iter()
            .filter(|(o, _)| *o > fo)
            .find_map(|&(o, c)| arm_pattern(header(&code, &masked, o)).map(|p| (p, o, c)));
        let (key, open, close) = match arm {
            Some((p, o, c)) => (format!("{file}::{name}::{p}"), o, c),
            None => (format!("{file}::{name}"), fo, fc),
        };
        if !out.iter().any(|s| s.key == key) {
            out.push(Site {
                key,
                block: code[open..=close].to_string(),
            });
        }
    }
    out
}

/// Every place under `src` that reads `--token` with `flag("token")`.
fn sites_reading_token(src: &Path) -> Vec<Site> {
    let mut files = Vec::new();
    rs_files(src, &mut files);
    files.sort();
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(src).unwrap().to_string_lossy().into_owned();
        out.extend(token_sites(&rel, &fs::read_to_string(&f).unwrap()));
    }
    out
}

/// The names of the constants of `artifacts.rs` that name a row (`pub const REPORT: &str = "report";`),
/// as `(constant, row name)`.
fn row_constants(src: &Path) -> Vec<(String, String)> {
    let text = fs::read_to_string(src.join("artifacts.rs")).unwrap();
    text.lines()
        .filter_map(|l| {
            let rest = l.strip_prefix("pub const ")?;
            let (name, value) = rest.split_once(": &str = \"")?;
            Some((name.to_string(), value.strip_suffix("\";")?.to_string()))
        })
        .filter(|(n, _)| n.chars().all(|c| c.is_ascii_uppercase() || c == '_'))
        .collect()
}

fn row_with_form(form: &str) -> Option<&'static Row> {
    ROWS.iter().find(|r| r.forms.contains(&form))
}

/// Every fault of the scan: a place that reads `--token` and is not listed, a form with no row, a row
/// constant a place uses that belongs to a form it is not listed for, and a row no place serves.
fn scan_faults(src: &Path, sites: &[(&str, Reads)]) -> Vec<String> {
    let mut out = Vec::new();
    let constants = row_constants(src);
    let served: BTreeSet<&str> = sites
        .iter()
        .filter_map(|(_, r)| {
            if let Forms(f) = r {
                Some(f.iter().copied())
            } else {
                None
            }
        })
        .flatten()
        .collect();
    for site in sites_reading_token(src) {
        let Some((_, reads)) = sites.iter().find(|(k, _)| *k == site.key) else {
            out.push(format!(
                "no-row: {} reads --token and serves no form of the artifact table; name its form and give it a row",
                site.key
            ));
            continue;
        };
        let forms = match reads {
            Forms(forms) => forms,
            Routes(why) => {
                if why.trim().is_empty() {
                    out.push(format!(
                        "no-row: {} reads --token with no form and no reason",
                        site.key
                    ));
                }
                continue;
            }
        };
        for f in *forms {
            if row_with_form(f).is_none() {
                out.push(format!(
                    "no-row: {} serves `{f}`, which no row of the table names",
                    site.key
                ));
            }
        }
        // A row the place hands an artifact to must be a row of a form the place serves.
        for (constant, name) in &constants {
            if !site.block.contains(&format!("artifacts::{constant}")) {
                continue;
            }
            let Some(row) = ROWS.iter().find(|r| r.name == name) else {
                out.push(format!(
                    "no-row: {} uses {constant}, which names no row",
                    site.key
                ));
                continue;
            };
            if let Some(f) = row.forms.iter().find(|f| !forms.contains(f)) {
                out.push(format!(
                    "no-row: {} hands in the row {name}, whose form `{f}` the place is not listed for",
                    site.key
                ));
            }
        }
    }
    for row in ROWS {
        for f in row.forms {
            if !served.contains(f) {
                out.push(format!(
                    "stale-row: the row {} names `{f}`, which no place serves",
                    row.name
                ));
            }
        }
    }
    out
}

#[test]
fn every_command_form_of_the_source_that_reads_the_token_has_a_row_of_the_table() {
    let found = scan_faults(&src(), SITES);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn the_scan_finds_the_places_that_read_the_token_and_lists_each_of_them() {
    let found: Vec<String> = sites_reading_token(&src())
        .into_iter()
        .map(|s| s.key)
        .collect();
    let listed: BTreeSet<&str> = SITES.iter().map(|(k, _)| *k).collect();
    // cli.rs holds the judges' forms; cli/ and its subfolders hold the others, with the arm of the
    // subcommand where a function dispatches on one.
    for expected in [
        "cli.rs::judge_findings",
        "cli/record/batch.rs::check",
        "cli/report.rs::cmd_report",
        "cli/evidence.rs::cmd_evidence::\"attach\"",
        "cli/evidence.rs::cmd_evidence::\"run\"",
    ] {
        assert!(found.iter().any(|f| f == expected), "{expected}: {found:?}");
    }
    for f in &found {
        assert!(
            listed.contains(f.as_str()),
            "{f} reads --token and is not listed"
        );
    }
    // Every listed place is one the scan finds: no entry stands for a read that is gone.
    for k in &listed {
        assert!(found.iter().any(|f| f == k), "{k} reads no --token");
    }
}

/// A copy of the source tree that holds the files the scan reads: `artifacts.rs` and the given files.
fn tree_with(files: &[(&str, &str)]) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    fs::copy(src().join("artifacts.rs"), tmp.path().join("artifacts.rs")).unwrap();
    for (rel, text) in files {
        let p = tmp.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    tmp
}

fn no_row(tree: &Path, sites: &[(&str, Reads)]) -> Vec<String> {
    scan_faults(tree, sites)
        .into_iter()
        .filter(|f| f.starts_with("no-row:"))
        .collect()
}

#[test]
fn a_new_file_that_reads_the_token_with_no_row_fails_and_a_listed_place_passes() {
    let read = "fn f(args: &Args) { let t = args.flag(\"token\"); }\n";
    let tree = tree_with(&[("cli/new_form.rs", read)]);
    let found = no_row(tree.path(), SITES);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("cli/new_form.rs::f"), "{found:?}");

    // The same read in the function the table lists, whatever else the file holds, passes.
    let text = format!("fn other() {{}}\nfn cmd_report(args: &Args) {{ args.flag(\"token\"); }}\n{read}");
    let tree = tree_with(&[("cli/report.rs", &text)]);
    let found = no_row(tree.path(), SITES);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("cli/report.rs::f"), "{found:?}");
}

#[test]
fn a_second_form_that_reads_the_token_inside_a_listed_file_fails() {
    // A new function of a listed file.
    let text = "fn cmd_report(args: &Args) { args.flag(\"token\"); }\n\
                fn cmd_report_again(args: &Args) { let t = args.flag(\"token\"); }\n";
    let tree = tree_with(&[("cli/report.rs", text)]);
    let found = no_row(tree.path(), SITES);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("cli/report.rs::cmd_report_again"), "{found:?}");

    // A new subcommand arm of a function that dispatches on one, in a file that hands in nothing.
    let text = "fn cmd_evidence(args: &Args) {\n\
                    match sub {\n\
                        \"attach\" => {\n    args.flag(\"token\");\n}\n\
                        \"run\" => {\n    args.flag(\"token\");\n}\n\
                        \"steal\" => {\n    let t = args.flag(\"token\");\n}\n\
                        _ => {}\n\
                    }\n\
                }\n";
    let tree = tree_with(&[("cli/evidence.rs", text)]);
    let found = no_row(tree.path(), SITES);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("cli/evidence.rs::cmd_evidence::\"steal\""),
        "{found:?}"
    );

    // An `if` on a subcommand counts as one, and a read in a comment or a string is no read.
    let text = "fn cmd_checkpoint(args: &Args) {\n\
                    // args.flag(\"token\")\n\
                    let s = \"args.flag(\\\"token\\\")\";\n\
                    if args.pos.get(1) == Some(\"scope\") {\n args.flag(\"token\");\n}\n\
                    if args.pos.get(1) == Some(\"new\") {\n args.flag(\"token\");\n}\n\
                }\n";
    let tree = tree_with(&[("cli/checkpoint.rs", text)]);
    let found = no_row(tree.path(), SITES);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("Some(\"new\")"), "{found:?}");
}

#[test]
fn the_derived_places_name_the_function_and_the_arm_that_hold_a_read() {
    let text = "/// doc\npub(crate) fn a(\n    p: &P,\n) -> R<()> {\n    match s {\n        \"x\" | \"y\" => {\n            if true { args.flag(\"token\"); }\n        }\n        other => { args.flag(\"token\"); }\n    }\n}\n\
                fn b() { let c = |x| { args.flag(\"token\") }; }\n";
    let sites = token_sites("f.rs", text);
    let keys: Vec<&str> = sites.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["f.rs::a::\"x\" | \"y\"", "f.rs::a", "f.rs::b"]);
    assert!(sites[0].block.contains("args.flag"), "{:?}", sites[0]);
}

#[test]
fn a_form_that_no_row_names_fails() {
    let read = "fn cmd_report(args: &Args) { args.flag(\"token\"); }\n";
    let tree = tree_with(&[("cli/report.rs", read)]);
    let sites: Vec<(&str, Reads)> = vec![(
        "cli/report.rs::cmd_report",
        Forms(&["bf report", "bf report new"]),
    )];
    let found = scan_faults(tree.path(), &sites);
    assert!(
        found
            .iter()
            .any(|f| f.contains("`bf report new`") && f.starts_with("no-row:")),
        "{found:?}"
    );
}

#[test]
fn a_place_that_hands_in_a_row_of_another_form_fails() {
    let text =
        "fn cmd_report(args: &Args) { args.flag(\"token\"); artifacts::VERDICT_AMEND; }\n";
    let tree = tree_with(&[("cli/report.rs", text)]);
    let sites: Vec<(&str, Reads)> =
        vec![("cli/report.rs::cmd_report", Forms(&["bf report"]))];
    let found = scan_faults(tree.path(), &sites);
    assert!(
        found.iter().any(
            |f| f.contains("hands in the row verdict:amend") && f.contains("`bf amend judge`")
        ),
        "{found:?}"
    );
}

#[test]
fn a_place_that_routes_with_no_reason_fails() {
    let read = "fn cmd_report(args: &Args) { args.flag(\"token\"); }\n";
    let tree = tree_with(&[("cli/report.rs", read)]);
    let sites: Vec<(&str, Reads)> = vec![("cli/report.rs::cmd_report", Routes(" "))];
    let found = no_row(tree.path(), &sites);
    assert_eq!(found.len(), 1, "{found:?}");
}

#[test]
fn a_row_whose_form_no_place_serves_is_stale() {
    let tree = tree_with(&[]);
    let found = scan_faults(tree.path(), &[]);
    assert!(
        found
            .iter()
            .any(|f| f.starts_with("stale-row:") && f.contains("bf report")),
        "{found:?}"
    );
}

#[test]
fn the_table_names_every_judge_form_the_claim_and_the_two_space_forms() {
    for form in [
        "bf unit accept --judge",
        "bf checkpoint finding --judge",
        "bf unit release --judge",
        "bf checkpoint release --judge",
        "bf amend judge",
        "bf roles claim",
        "bf space show",
        "bf space edit",
    ] {
        assert!(row_with_form(form).is_some(), "{form}");
    }
    // The claim and the verdicts hand in nothing to keep, so their rows name no part.
    for form in ["bf roles claim", "bf unit accept --judge", "bf amend judge"] {
        assert!(row_with_form(form).unwrap().parts.is_empty(), "{form}");
    }
}

// ---------------------------------------------------------------------------------------------
// The parts of each row against the `## Result` of the skill of the kind that writes it.

/// The text under `## Result` of a skill, or an empty text.
fn result_of(root: &Path, skill: &str) -> String {
    let text = fs::read_to_string(
        root.join("harness/claude/skills")
            .join(skill)
            .join("SKILL.md"),
    )
    .unwrap_or_default();
    let mut inside = false;
    let mut out = String::new();
    for line in text.lines() {
        if line.trim_end() == "## Result" {
            inside = true;
        } else if inside && (line.starts_with("## ") || line.starts_with("# ")) {
            break;
        } else if inside {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// The words with which a skill names a part in prose, where it does not name it as `part` or
/// `--part`: `(row, part, words)`. The parts of an idea, a requirement, a target, a unit, a checkpoint and
/// a check are worded as a sentence in the skills of their kinds.
const IN_WORDS: &[(&str, &str, &[&str])] = &[
    ("record:idea", "problem", &["problem"]),
    ("record:idea", "user", &["user"]),
    ("record:idea", "measures", &["success measures"]),
    ("record:idea", "left_out", &["what v1 leaves out"]),
    ("record:idea", "risks", &["risks"]),
    ("record:requirement", "acceptance", &["acceptance lines"]),
    (
        "record:requirement",
        "decision_link",
        &["decisions behind it"],
    ),
    ("record:target", "measure", &["how it is measured"]),
    ("record:unit", "tests", &["named tests"]),
    ("record:checkpoint", "proves", &["what each proves"]),
    ("record:check", "how", &["the exact command"]),
    ("record:check", "proves", &["the IDs each proves"]),
];

/// Whether the text under `## Result` names the part of the row: as `part`, as the flag `--part`, or
/// in the words the table above gives.
fn names_part(result: &str, row: &Row, part: &str) -> bool {
    let words = IN_WORDS
        .iter()
        .filter(|(r, p, _)| *r == row.name && *p == part)
        .flat_map(|(_, _, w)| w.iter());
    result.contains(&format!("`{part}`"))
        || result.contains(&format!("--{part}"))
        || words.into_iter().any(|w| result.contains(w))
}

/// The skills of a kind that hold its method and its result: its batch without the shared skill.
fn own_skills(kind: &str) -> Vec<&'static str> {
    kinds::get(kind)
        .unwrap_or_else(|| panic!("the kind {kind} is not in the kind table"))
        .batch
        .iter()
        .map(|s| s.name)
        .filter(|s| *s != "bf-commands")
        .collect()
}

/// Parts of a row that the writing kind's skills do not name under their `## Result`.
fn unnamed_parts(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for row in ROWS.iter().filter(|r| !r.parts.is_empty()) {
        for writer in row.writers {
            let results: Vec<String> = own_skills(writer)
                .iter()
                .map(|s| result_of(root, s))
                .collect();
            for part in row.parts {
                if !results.iter().any(|r| names_part(r, row, part.name)) {
                    out.push(format!(
                        "unnamed: the row {} has the part `{}`, which no `## Result` of the skills of {writer} names",
                        row.name, part.name
                    ));
                }
            }
        }
    }
    out
}

/// The parts a skill lists as `` - `name`: ... `` under its `## Result` that no row of an artifact
/// its kind writes has.
fn extra_parts(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    for kind in kinds::KINDS {
        let table: BTreeSet<&str> = ROWS
            .iter()
            .filter(|r| r.writers.contains(&kind.name))
            .flat_map(|r| r.parts.iter().map(|p| p.name))
            .collect();
        for skill in own_skills(kind.name) {
            for line in result_of(root, skill).lines() {
                let Some(rest) = line.trim().strip_prefix("- `") else {
                    continue;
                };
                let Some((name, after)) = rest.split_once("`:") else {
                    continue;
                };
                if after.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                    continue;
                }
                if !table.contains(name) {
                    out.push(format!(
                        "extra: the skill {skill} names the part `{name}` of {}, which no row it writes has",
                        kind.name
                    ));
                }
            }
        }
    }
    out
}

#[test]
fn the_skill_of_each_writing_kind_names_the_parts_of_its_rows_under_its_result() {
    let found = unnamed_parts(&repo());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_skill_names_no_part_that_the_table_lacks_for_the_kind_that_writes_it() {
    let found = extra_parts(&repo());
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn every_writer_of_a_row_is_a_kind_of_the_table_and_every_row_has_a_writer_but_the_space_forms() {
    for row in ROWS {
        for w in row.writers {
            assert!(kinds::get(w).is_some(), "{}: {w}", row.name);
        }
        if row.writers.is_empty() {
            assert!(row.name.starts_with("space:"), "{}", row.name);
        }
    }
}

/// A copy of the skills with one `## Result` changed.
fn skills_with(skill: &str, f: impl FnOnce(String) -> String) -> tempfile::TempDir {
    let tmp = tempfile::tempdir().unwrap();
    let from = repo().join("harness/claude/skills");
    let to = tmp.path().join("harness/claude/skills");
    for e in fs::read_dir(&from).unwrap().map(|e| e.unwrap()) {
        let md = e.path().join("SKILL.md");
        if md.is_file() {
            let dir = to.join(e.file_name());
            fs::create_dir_all(&dir).unwrap();
            fs::copy(&md, dir.join("SKILL.md")).unwrap();
        }
    }
    let p = to.join(skill).join("SKILL.md");
    let text = fs::read_to_string(&p).unwrap();
    fs::write(p, f(text)).unwrap();
    tmp
}

#[test]
fn a_part_of_a_row_that_its_skill_drops_from_the_result_is_found() {
    for (skill, part, line) in [
        (
            "threat-model",
            "mitigation",
            "- `mitigation`: where the design carries it.",
        ),
        ("rule-proposal", "touches", "- `touches`:"),
        ("code-knowledge", "traps", "- `traps`:"),
    ] {
        let t = skills_with(skill, |s| {
            s.lines()
                .filter(|l| !l.trim_start().starts_with(line))
                .collect::<Vec<_>>()
                .join("\n")
        });
        let found = unnamed_parts(t.path());
        assert!(
            found
                .iter()
                .any(|f| f.contains(&format!("has the part `{part}`"))),
            "{skill}: {found:?}"
        );
    }
    // A part moved out of `## Result` is not named under it.
    let t = skills_with("threat-model", |s| {
        s.replace("## Result", "## Elsewhere").to_string() + "\n## Result\nNothing.\n"
    });
    assert!(!unnamed_parts(t.path()).is_empty());
}

#[test]
fn a_part_that_a_skill_names_and_the_table_lacks_is_found() {
    let t = skills_with("threat-model", |s| {
        s.replace(
            "- `attack`: how it is done;",
            "- `attack`: how it is done;\n- `fallout`: what follows;",
        )
    });
    let found = extra_parts(t.path());
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("`fallout`") && found[0].contains("security-expert"),
        "{found:?}"
    );
}
