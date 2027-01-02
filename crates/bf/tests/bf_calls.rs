//! Every call of the engine that the harness and the guides write down is one that the engine takes: its words are a
//! command, and each option is one of that command. The list is what the engine itself refuses by (`base::forms`).

use bf::base::args::Args;
use bf::base::forms::{form_of, wrong, EVERYWHERE, FORMS};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// The text files below a folder, by their path in the repository.
fn files(of: &str, out: &mut Vec<(String, String)>) {
    let path = root().join(of);
    if path.is_file() {
        if let Ok(text) = fs::read_to_string(&path) {
            out.push((of.to_string(), text));
        }
        return;
    }
    for entry in fs::read_dir(&path).unwrap().flatten() {
        let name = entry.file_name().into_string().unwrap();
        // What a release shipped, and made-up data of the panel's tests.
        if !name.starts_with("released") && !["tests", "fixtures", "node_modules"].contains(&name.as_str()) {
            files(&format!("{of}/{name}"), out);
        }
    }
}

/// The words of a call as it is written in a text, with its placeholders. `[--a|--b X]` is both options, and of
/// `clean|open` the first is taken.
fn words(call: &str) -> Vec<String> {
    let call = call.replace("\\|", "|").replace("\\\"", "\"");
    let (mut words, mut word, mut quote) = (Vec::new(), String::new(), None);
    let mut in_angles = false;
    for c in call.chars() {
        match (quote, c) {
            (Some(q), _) if c == q => quote = None,
            (Some(_), _) => word.push(if c == '|' { '/' } else { c }),
            (None, '"' | '\'') => {
                quote = Some(c);
                word.push('"');
            }
            (None, '[' | ']') => {}
            (None, '<' | '>') => {
                in_angles = c == '<';
                word.push('"');
            }
            (None, ' ') if !in_angles => words.push(std::mem::take(&mut word)),
            _ => word.push(c),
        }
    }
    words.push(word);
    let mut out = Vec::new();
    for w in words.into_iter().filter(|w| !w.is_empty() && !w.chars().all(|c| c == '.')) {
        match w.contains("|--") {
            true => out.extend(w.split('|').map(str::to_string)),
            false => out.push(w.split('|').next().unwrap_or("").trim_end_matches('"').to_string()),
        }
    }
    out
}

/// The calls that a line writes as a command line: behind `bf`, and in the installer behind the variables that hold it.
fn in_line(line: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    for name in ["bf ", "\"$bin\" ", "\"$1\" "] {
        for (at, _) in line.match_indices(name) {
            let before = line[..at].chars().next_back();
            if name == "bf " && before.is_some_and(|c| c.is_alphanumeric() || "-_./\\\"$".contains(c)) && !line[..at].ends_with(": \"") {
                continue;
            }
            let rest = &line[at + name.len()..];
            // The call ends where the code ends, or the command of the shell.
            let ends = ["{", "$a", " *", " --*", "' ", "'.", " first", "`", " | ", " && ", "; ", " 2>", " </", " > ", " #", " -> ", "  ", "\\n", ") ", "',", "\",", ", "];
            let end = ends.iter().filter_map(|e| rest.find(e)).min().unwrap_or(rest.len());
            out.push(words(rest[..end].trim_end_matches([')', '.', ',', ':', ';'])));
        }
    }
    out
}

/// The calls that code writes as a list of texts: `ask("intent", "list")` in the installer, and the reads of the panel.
fn in_lists(file: &str, line: &str) -> Option<Vec<String>> {
    let list = match file {
        _ if file.ends_with("install.sh") => line.split_once("ask(\"")?.1.split_once(')')?.0,
        _ if file.ends_with("reads.ts") => line.split_once(": [")?.1.split_once(']')?.0,
        _ => return None,
    };
    let words = list.split(',').map(|w| w.trim().trim_matches(['"', '\'']).to_string());
    Some(words.collect())
}

fn is_command(words: &[String]) -> bool {
    let first = words.first().map_or("", String::as_str);
    let hooks = ["guard", "hook", "human-turn"];
    hooks.contains(&first)
        || first == "--version"
        || FORMS.iter().any(|f| f.words.first() == Some(&first))
}

#[test]
fn every_call_that_is_written_down_is_one_the_engine_takes() {
    let mut all = Vec::new();
    for of in ["harness/claude", "docs", "README.md", "crates/bf/strings/en"] {
        files(of, &mut all);
    }
    let mut table: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut bad = Vec::new();
    for (file, text) in &all {
        for line in text.lines() {
            let found = in_line(line).into_iter().chain(in_lists(file, line));
            for call in found.filter(|c| is_command(c)) {
                let args = Args::parse(&call);
                let line = call.join(" ");
                if let Some(no) = wrong(&args) {
                    bad.push(format!("{file}: bf {line}: {no:?}"));
                }
                let pos: Vec<&str> = args.pos.iter().map(String::as_str).collect();
                let form = form_of(&pos).map_or("(hook)".to_string(), |f| f.call());
                let mut options: Vec<&String> = args.flags.keys().chain(&args.bools).collect();
                options.sort();
                let options: Vec<String> = options.iter().map(|o| format!("--{o}")).collect();
                let by = file.trim_start_matches("harness/claude/").to_string();
                let row = table.entry(format!("bf {form} {}", options.join(" "))).or_default();
                if file.starts_with("harness") && !row.contains(&by) {
                    row.push(by);
                }
            }
        }
    }
    // `--no-capture` prints the calls of the harness with the files that write them.
    for (call, by) in table.iter().filter(|(_, by)| !by.is_empty()) {
        println!("| `{}` | {} |", call.trim_end(), by.join(", "));
    }
    assert!(table.len() > 120, "the search found {} calls", table.len());
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The help and the table name the same options, but for those that the help leaves out on purpose.
#[test]
fn the_help_of_each_command_names_its_options() {
    // What the engine gives itself, what a machine without the key gives, and what another answer of the engine names.
    let untold = ["decision add --who", "hooks setter add --why", "hooks setter drop --why", "repo sync --for", "verify run --repo", "cleanup --no-size", "space show --put-back"];
    let mut bad = Vec::new();
    let mut seen = 0;
    for form in FORMS.iter().filter(|f| !f.words.is_empty() && f.words != ["record", "list"]) {
        let (word, call) = (form.words[0], form.call());
        let help = bf::strings::t(&format!("help.of.{}", word.replace('-', "_")), &[]);
        let start = format!("bf {}", call);
        let mut told = String::new();
        let mut is_mine = false;
        for line in help.lines() {
            if !line.starts_with(' ') {
                let pos: Vec<String> = words(&line[3..]);
                let pos = Args::parse(&pos).pos;
                let pos: Vec<&str> = pos.iter().map(String::as_str).collect();
                is_mine = form_of(&pos).is_some_and(|f| f.words == form.words)
                    || line.starts_with(&start) && line.contains('|');
                // `clean|open` is both forms.
                is_mine |= line.contains("security clean|open") && call.starts_with("check security open");
            }
            if is_mine {
                told.push_str(line);
                told.push('\n');
            }
        }
        for option in form.options {
            let name = format!("--{}", option.trim_end_matches(['=', '?']));
            seen += 1;
            let is_told = told.split(|c: char| !c.is_alphanumeric() && c != '-').any(|w| w == name);
            let thin = ["gate approve", "judge mode"].contains(&call.as_str());
            let of = format!("{call} {name}");
            if !is_told && !thin && !untold.contains(&of.as_str()) {
                bad.push(of);
            }
        }
    }
    assert!(seen > 100 && !EVERYWHERE.is_empty());
    assert!(bad.is_empty(), "the help does not name: {bad:#?}");
}
