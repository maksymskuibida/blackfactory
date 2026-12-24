//! What the guard reads in program code that a line hands to an interpreter: the paths that stand written out in
//! the call that writes or deletes, and the lines that code hands to a shell. A path in a variable, in a file
//! object or in joined parts is not read, and code that holds one runs (P10).

use super::{
    absent, awk_written, check_bash, code_calls_human_turn, code_has_call, guard_call_denial,
    human_turn_denial, in_state_or_base, interpreter_paths, light, state_denial, target_abs,
    without_comment_lines, Decision, Reach,
};
use crate::shellparse::Parsed;
use crate::strings;
use serde_json::Value;

/// Judges the code that `prog` is handed: the paths it writes or deletes, for the caller to judge as targets, or
/// the refusal. `dir` is the folder it runs in, when the line shows it, and `here` the best guess. Code on
/// standard input and code after an inline flag are judged alike.
pub(super) fn judge(
    table: &Value,
    p: &Parsed,
    prog: &str,
    args: &[String],
    (dir, here): (&Option<String>, &str),
) -> Result<Vec<(String, String, Reach)>, Decision> {
    let mut code = args.join("\n");
    if let Some(h) = &p.input {
        code.push('\n');
        code.push_str(h);
    }
    // In Python a backtick calls nothing: it stands in the text that the code writes.
    if prog.starts_with("python") {
        code = code.replace('`', " ");
    }
    if code_calls_human_turn(&code) {
        return Err(human_turn_denial());
    }
    let bare = without_comment_lines(&code);
    if code_has_call(&bare) && absent::engine_call_in_code(&bare, "guard") {
        return Err(guard_call_denial());
    }
    if let Some(d) = absent::resume_code_denial(&code) {
        return Err(d);
    }
    // The state folder is closed to reads too: no path in the code may lead there.
    let paths = interpreter_paths(p, args);
    let in_state = |t: &String| target_abs(t, dir).is_some_and(|a| in_state_or_base(table, &a));
    if paths.iter().any(in_state) {
        return Err(state_denial());
    }
    if let Some(d) = light::code_state_denial(table, &code, &paths, dir) {
        return Err(d);
    }
    let found = calls(&bare, Lang::of(prog));
    for line in &found.lines {
        let d = check_bash(table, here, line);
        if !d.allow {
            return Err(d);
        }
    }
    let mut written = found.written;
    if matches!(prog, "awk" | "gawk" | "mawk") {
        written.extend(awk_written(&code).into_iter().map(|t| (t, Reach::Write)));
    }
    Ok(written
        .into_iter()
        .map(|(t, reach)| {
            let v = [("prog", prog), ("t", t.as_str())];
            let part = strings::t("sweep_core.guard.check_bash.14", &v);
            (t, part, reach)
        })
        .collect())
}

/// How a language writes its texts, its comments and its calls.
#[derive(Clone, Copy, PartialEq)]
enum Lang {
    Python,
    Js,
    /// Perl, Ruby and PHP: a call may stand without parentheses, and backticks run a line.
    Bare,
    Other,
}

impl Lang {
    fn of(prog: &str) -> Lang {
        match prog {
            "node" | "nodejs" | "deno" | "bun" => Lang::Js,
            "perl" | "ruby" | "php" => Lang::Bare,
            p if p.starts_with("python") => Lang::Python,
            _ => Lang::Other,
        }
    }
}

/// What a call does with the paths written out in it.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    /// Writes its first path.
    First,
    /// Deletes or changes the paths it is given.
    Each,
    /// Makes a folder.
    Makes,
    /// Writes its second path and reads the first.
    Copies,
    /// Changes both paths: a move, a link.
    Both,
    /// Writes its path when a mode says so.
    Opens,
    /// Writes somewhere, by its name, and the guard does not know which path: each full path in it counts.
    Somewhere,
    /// Hands a line to a shell, or starts a program.
    Runs,
}

/// What a call of this name does, and whether the name alone says so. Other names are methods of lists, texts and
/// pages too (`items.remove('a')`), and count only on a file module, a path object or by themselves.
/// `name` is in lower case, without `_` and without node's `Sync`.
fn does(name: &str) -> Option<(Does, bool)> {
    Some(match name {
        "open" | "fopen" | "sysopen" | "zipfile" => (Does::Opens, true),
        "new" => (Does::Opens, false),
        "writetext" | "writebytes" | "writefile" | "writetextfile" | "appendfile"
        | "createwritestream" | "fileputcontents" | "extractall" => (Does::First, true),
        "write" | "binwrite" | "truncate" => (Does::First, false),
        "rmtree" => (Does::Each, true),
        "unlink" | "delete" | "rm" | "rmf" | "rmr" | "rmrf" | "rmdir" | "touch" | "chmod"
        | "chown" => (Does::Each, false),
        n if n.starts_with("remove") => (Does::Each, false),
        "makedirs" | "mkdirp" => (Does::Makes, true),
        "mkdir" => (Does::Makes, false),
        "copyfile" | "copy2" | "copytree" | "unpackarchive" => (Does::Copies, true),
        // R's `writeLines` takes its text first and the path after it.
        "copy" | "cp" | "cpr" | "writelines" => (Does::Copies, false),
        "rename" | "replace" | "move" | "mv" | "link" | "symlink" | "ln" | "lns" | "lnsf"
        | "symlinkto" | "hardlinkto" => (Does::Both, false),
        "system"
        | "popen"
        | "spawn"
        | "run"
        | "call"
        | "checkcall"
        | "checkoutput"
        | "getoutput"
        | "getstatusoutput"
        | "shellexec"
        | "passthru"
        | "procopen"
        | "createsubprocessshell"
        | "createsubprocessexec" => (Does::Runs, true),
        // Lua's `os.execute` runs a line, `cursor.execute` a query and `/x/.exec` a pattern.
        n if n == "exec" || n.starts_with("execute") => (Does::Runs, false),
        n if n.starts_with("exec") => (Does::Runs, true),
        // These write no file by themselves.
        "append" | "dumps" | "writer" | "writerow" | "writerows" => return None,
        // `sqlite3.connect`, R's `write.csv` and `write.table`.
        "connect" | "csv" | "table" => (Does::Somewhere, false),
        n if WRITING_NAMES.iter().any(|w| n.starts_with(w)) => (Does::Somewhere, true),
        _ => return None,
    })
}

/// How the names of other calls that write a file begin (`joblib.dump`, `fse.writeJson`, `os.renames`).
const WRITING_NAMES: &[&str] = &[
    "write", "append", "copy", "rename", "extract", "unpack", "truncate", "symlink", "hardlink",
    "dump",
];

/// The modules and classes whose methods work on files or start programs.
const MODULES: &[&str] = &[
    "os",
    "shutil",
    "fs",
    "fse",
    "fsp",
    "promises",
    "File",
    "FileUtils",
    "IO",
    "Dir",
    "Deno",
    "Bun",
    "Kernel",
    "child_process",
];

/// The names the code itself gives a module or the class of a path (`import os as o`, `f = require('fs')`): the
/// code with no spaces and quotes in it.
struct Names(String);

impl Names {
    fn of(code: &str) -> Names {
        let plain = |x: &char| !(x.is_whitespace() || "'\"`".contains(*x));
        Names(
            code.chars()
                .filter(plain)
                .collect::<String>()
                .replace("node:", ""),
        )
    }

    fn module(&self, owner: &str) -> bool {
        let says = |text: String| self.0.contains(&text);
        !owner.is_empty()
            && (MODULES.contains(&owner)
                || ["importos", ",os", "importshutil", ",shutil"]
                    .iter()
                    .any(|m| says(format!("{m}as{owner}")))
                || ["fs", "child_process"].iter().any(|m| {
                    says(format!("{owner}=require({m}"))
                        || says(format!("*as{owner}from{m}"))
                        || says(format!("import{owner}from{m}"))
                }))
    }

    fn path_class(&self, class: &str) -> bool {
        matches!(class, "Path" | "PosixPath" | "Pathname")
            || (!class.is_empty() && self.0.contains(&format!("Pathas{class}")))
    }
}

/// So many characters of a call's arguments, and of what stands before a call, are read.
const LONGEST_CALL: usize = 16_384;
const LONGEST_RECEIVER: usize = 4_096;

#[derive(Default)]
struct Found {
    written: Vec<(String, Reach)>,
    lines: Vec<String>,
}

fn is_word(x: char) -> bool {
    x.is_alphanumeric() || x == '_'
}

/// The paths and the shell lines that stand as texts in the calls of the code. In Python a call inside a text is
/// text. In the other languages a quote in a pattern could hide the code after it, so their texts are read too.
fn calls(code: &str, lang: Lang) -> Found {
    let c: Vec<char> = code.chars().collect();
    let names = Names::of(code);
    let mut found = Found::default();
    let mut i = 0;
    while i < c.len() {
        if let Some((line, end)) = shell_quote(&c, i, lang) {
            found.lines.push(line);
            i = end;
            continue;
        }
        if lang == Lang::Python {
            if let Some(end) = past_text(&c, i, lang) {
                i = end;
                continue;
            }
        }
        if !is_word(c[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < c.len() && is_word(c[i]) {
            i += 1;
        }
        let name: String = c[start..i].iter().filter(|x| **x != '_').collect();
        let name = name.trim_end_matches("Sync").to_lowercase();
        let Some((what, surely)) = does(&name) else {
            continue;
        };
        let gap = c[i..].iter().take_while(|x| **x == ' ').count();
        let from = i + gap;
        let before = &c[start.saturating_sub(LONGEST_RECEIVER)..start];
        let (owner, path) = receiver(before, &names, lang);
        let of_module = owner.as_ref().is_some_and(|o| names.module(o));
        let args = match c.get(from) {
            Some('(') => arguments(&c, from + 1, false, lang),
            Some(_) if gap_call(&c, from, &name, lang) || (of_module && gap_word(&c, i, lang)) => {
                arguments(&c, from, true, lang)
            }
            _ => continue,
        };
        let counts = match &owner {
            // R's `file.remove`: elsewhere `file` is an open file.
            Some(o) => {
                names.module(o)
                    || path.is_some()
                    || (o == "file" && matches!(name.as_str(), "remove" | "copy" | "rename"))
                    || (o == "write" && matches!(name.as_str(), "csv" | "table"))
                    || (o == "sqlite3" && name == "connect")
            }
            // `write`, `delete` and `replace` by themselves work on no file.
            None => !matches!(name.as_str(), "write" | "delete" | "replace" | "new"),
        };
        if surely || counts {
            take(what, path, &args, lang, &mut found);
        }
    }
    found
        .written
        .retain(|(t, _)| !t.is_empty() && !t.starts_with("/dev/"));
    found
}

/// Whether a call without parentheses begins its arguments at `from`: `unlink 'a'`, `unlink glob 'a*'`.
fn gap_call(c: &[char], from: usize, name: &str, lang: Lang) -> bool {
    let text = || text_at(c, from, lang).is_some();
    match lang {
        Lang::Bare => {
            let glob = c[from..].starts_with(&['g', 'l', 'o', 'b']);
            name == "open" || glob || matches!(c[from], '0'..='9' | '[' | '$' | '@') || text()
        }
        Lang::Other => text(),
        Lang::Python | Lang::Js => false,
    }
}

/// Whether a plain word follows the name that ends at `end`, as in Ruby's `File.rename t, 'a'`.
fn gap_word(c: &[char], end: usize, lang: Lang) -> bool {
    lang == Lang::Bare && c.get(end) == Some(&' ') && c.get(end + 1).is_some_and(|x| is_word(*x))
}

/// A line for a shell in quotes of its own: a backtick, Ruby's `%x(..)`, Perl's `qx(..)`.
fn shell_quote(c: &[char], i: usize, lang: Lang) -> Option<(String, usize)> {
    if lang != Lang::Bare || (i > 0 && is_word(c[i - 1])) {
        return None;
    }
    if c[i] == '`' {
        return closed(c, i, '`');
    }
    let two = (c[i], *c.get(i + 1)?);
    matches!(two, ('%', 'x') | ('q', 'x')).then(|| delimited(c, i + 2))?
}

/// The text from the quote at `at` to the one that closes it, and the place after it. A `\` before a quote or
/// another `\` only guards it.
fn closed(c: &[char], at: usize, close: char) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut k = at + 1;
    while k < c.len() {
        match c[k] {
            x if x == close => return Some((out, k + 1)),
            '\\' if c.get(k + 1).is_some_and(|x| "\\'\"`".contains(*x)) => {
                out.push(c[k + 1]);
                k += 1;
            }
            x => out.push(x),
        }
        k += 1;
    }
    None
}

/// A text between a pair of signs, as in `q(..)` and `%w[..]`.
fn delimited(c: &[char], at: usize) -> Option<(String, usize)> {
    let close = match c.get(at)? {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        x @ ('/' | '|' | '!') => *x,
        _ => return None,
    };
    closed(c, at, close)
}

/// The texts of the literal that begins at `i`, and the place after it.
fn text_at(c: &[char], i: usize, lang: Lang) -> Option<(Vec<String>, usize)> {
    let one = |(text, end): (String, usize)| (vec![text], end);
    let q = *c.get(i)?;
    if lang == Lang::Python && (q == '"' || q == '\'') && c[i..].starts_with(&[q, q, q]) {
        let end = (i + 3..c.len()).find(|k| c[*k..].starts_with(&[q, q, q]))?;
        return Some((vec![c[i + 3..end].iter().collect()], end + 3));
    }
    if q == '"' || q == '\'' {
        let (text, end) = closed(c, i, q)?;
        // A text of these languages ends on its line: a lone quote is no text.
        let runs_on = matches!(lang, Lang::Python | Lang::Js) && text.contains('\n');
        return (!runs_on).then(|| one((text, end)));
    }
    if q == '`' && lang == Lang::Js {
        let (text, end) = closed(c, i, q)?;
        // A text with a value put into it is not written out.
        let whole = !text.contains("${");
        return Some((if whole { vec![text] } else { Vec::new() }, end));
    }
    if lang == Lang::Bare && q == '<' {
        // Perl's `<a*>` lists files.
        return closed(c, i, '>')
            .filter(|(t, _)| !t.contains([' ', '\n', '$']))
            .map(one);
    }
    if lang != Lang::Bare || (i > 0 && (is_word(c[i - 1]) || "$@&".contains(c[i - 1]))) {
        return None;
    }
    let head: String = c[i..].iter().take(2).collect();
    let words = matches!(head.as_str(), "qw" | "%w");
    if words || matches!(head.as_str(), "qq" | "%q" | "%Q") {
        let (text, end) = delimited(c, i + 2)?;
        let all = text.split_whitespace().map(str::to_string).collect();
        return Some((if words { all } else { vec![text] }, end));
    }
    (q == 'q').then(|| delimited(c, i + 1).map(one))?
}

/// The place after the comment or the JavaScript pattern that begins at `i`.
fn past_aside(c: &[char], i: usize, lang: Lang) -> Option<usize> {
    let line_end = || (i..c.len()).find(|k| c[*k] == '\n').unwrap_or(c.len());
    match (c[i], lang) {
        ('#', Lang::Python) => Some(line_end()),
        // In Perl and Ruby a `#` is a sign of other things too.
        ('#', Lang::Bare | Lang::Other) => (i == 0 || c[i - 1].is_whitespace()).then(line_end),
        ('/', Lang::Js) if c.get(i + 1) == Some(&'/') => Some(line_end()),
        ('/', Lang::Js) if c.get(i + 1) == Some(&'*') => {
            let end = (i + 2..c.len()).find(|k| c[*k..].starts_with(&['*', '/']));
            Some(end.map_or(c.len(), |k| k + 2))
        }
        ('/', Lang::Js) => past_pattern(c, i),
        _ => None,
    }
}

/// The place after a JavaScript pattern (`/'/g`). A `/` that divides stands after a value.
fn past_pattern(c: &[char], i: usize) -> Option<usize> {
    let at = c[..i].iter().rposition(|x| !x.is_whitespace());
    if let Some(at) = at.filter(|at| !"(,=:[!&|?{};>".contains(c[*at])) {
        let from = c[..=at]
            .iter()
            .rposition(|x| !is_word(*x))
            .map_or(0, |k| k + 1);
        let word: String = c[from..=at].iter().collect();
        if !matches!(word.as_str(), "return" | "typeof" | "case" | "in" | "of") {
            return None;
        }
    }
    // A `/` in a class (`[/']`) or after a `\` does not end it.
    let mut in_class = false;
    let mut k = i + 1;
    while k < c.len() && c[k] != '\n' {
        match c[k] {
            '\\' => k += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => return Some(k + 1),
            _ => {}
        }
        k += 1;
    }
    None
}

/// The place after the text, the comment or the pattern that begins at `i`.
fn past_text(c: &[char], i: usize, lang: Lang) -> Option<usize> {
    past_aside(c, i, lang).or_else(|| text_at(c, i, lang).map(|x| x.1))
}

/// One argument of a call: its texts, and the code between them.
#[derive(Default)]
struct Arg {
    texts: Vec<String>,
    code: String,
}

impl Arg {
    fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.code.trim().is_empty()
    }

    /// The name in `name='a'`.
    fn name(&self) -> Option<&str> {
        let (name, rest) = self.code.split_once('=')?;
        let name = name.trim();
        (!name.is_empty() && name.chars().all(is_word) && !rest.starts_with(['=', '>']))
            .then_some(name)
    }
}

/// The arguments that begin at `at`: up to the parenthesis that closes them, or, with no parentheses, up to the end
/// of the statement or the block that follows it.
fn arguments(c: &[char], at: usize, to_the_end: bool, lang: Lang) -> Vec<Arg> {
    let c = &c[..c.len().min(at + LONGEST_CALL)];
    let mut out = vec![Arg::default()];
    let mut depth = 0i32;
    let mut i = at;
    while i < c.len() {
        let last = out.len() - 1;
        if let Some((texts, end)) = text_at(c, i, lang) {
            out[last].texts.extend(texts);
            i = end;
            continue;
        }
        if let Some(end) = past_aside(c, i, lang) {
            i = end;
            continue;
        }
        let block = || c[i..].starts_with(&['d', 'o', ' ']) && c[i - 1] == ' ';
        match c[i] {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            ';' if to_the_end && depth == 0 => break,
            // After a comma the statement goes on.
            '\n' if to_the_end && depth == 0 && !out[last].is_empty() => break,
            'd' if to_the_end && depth == 0 && block() => break,
            _ => {}
        }
        if depth < 0 {
            break;
        }
        if c[i] == ',' && depth == 0 {
            out.push(Arg::default());
        } else {
            out[last].code.push(c[i]);
        }
        i += 1;
    }
    out
}

/// The texts of the argument at a place, or of the one that carries one of the names.
fn texts_of(args: &[Arg], place: usize, names: &[&str]) -> Vec<String> {
    let named = args
        .iter()
        .find(|a| a.name().is_some_and(|n| names.contains(&n)));
    let placed = args.get(place).filter(|a| a.name().is_none());
    named
        .or(placed)
        .map(|a| a.texts.clone())
        .unwrap_or_default()
}

/// Files the paths of one call under what the call does with them. `path` is the one its receiver holds.
fn take(what: Does, path: Option<String>, args: &[Arg], lang: Lang, found: &mut Found) {
    const FIRST: &[&str] = &["file", "path", "filename", "name", "src", "source"];
    const SECOND: &[&str] = &["dst", "dest", "destination", "target", "extract_dir"];
    // What a path object is given stands one place further.
    let shift = usize::from(path.is_some());
    let on_path = path.is_some();
    let first = path.map_or_else(|| texts_of(args, 0, FIRST), |p| vec![p]);
    let second = texts_of(args, 1 - shift, SECOND);
    let (paths, reach) = match what {
        Does::First => (first, Reach::Write),
        Does::Makes => (first, Reach::Make),
        Does::Each if matches!(lang, Lang::Bare | Lang::Other) && !on_path => {
            let all = args.iter().flat_map(|a| a.texts.clone()).collect();
            (all, Reach::Write)
        }
        Does::Each => (first, Reach::Write),
        Does::Somewhere => {
            // The path of a call inside this one is that call's, and a text in a table is data.
            let own = args.iter().filter(|a| !a.code.contains(['(', '{']));
            let all = own.flat_map(|a| a.texts.clone());
            let full = |t: &String| t.starts_with('/') || t.starts_with('~');
            (all.filter(full).collect(), Reach::Write)
        }
        Does::Copies => (second, Reach::Write),
        Does::Both => ([first, second].concat(), Reach::Write),
        Does::Opens => {
            let mode = texts_of(args, 1 - shift, &["mode"]);
            let by_flag = args.iter().any(|a| opens_by_flag(&a.code));
            if by_flag || mode.iter().any(|m| is_write_mode(m)) {
                (args_path(first, args), Reach::Write)
            } else {
                (perl_open(args, on_path, found), Reach::Write)
            }
        }
        Does::Runs => {
            found.lines.extend(line_of(args));
            return;
        }
    };
    found.written.extend(paths.into_iter().map(|p| (p, reach)));
}

/// Perl's `sysopen(F, 'a', O_WRONLY)` names its path after the handle.
fn args_path(first: Vec<String>, args: &[Arg]) -> Vec<String> {
    if first.is_empty() && args.first().is_some_and(|a| a.name().is_none()) {
        return texts_of(args, 1, &[])
            .into_iter()
            .filter(|t| !is_write_mode(t))
            .collect();
    }
    first
}

/// The path of a perl `open` whose mode writes: `open(F, '>', 'a')`, `open(F, '>a')`. A mode with `|` runs a line.
fn perl_open(args: &[Arg], on_path: bool, found: &mut Found) -> Vec<String> {
    let texts: Vec<&String> = args.iter().flat_map(|a| &a.texts).collect();
    let Some(mode) = texts.first().filter(|_| !on_path).map(|t| t.trim()) else {
        return Vec::new();
    };
    if let Some(line) = mode.strip_prefix('|').or_else(|| mode.strip_suffix('|')) {
        found.lines.push(line.to_string());
        return Vec::new();
    }
    if !(mode.starts_with('>') || mode.starts_with("+<")) {
        return Vec::new();
    }
    let path = mode.trim_start_matches(['>', '+', '<']).trim();
    if path.is_empty() || path.starts_with(':') {
        return texts.get(1).map(|t| t.to_string()).into_iter().collect();
    }
    vec![path.to_string()]
}

/// The line that a call hands to a shell: its one text, or a list of words (`run(['rm', 'a'])`).
fn line_of(args: &[Arg]) -> Option<String> {
    let named = |a: &&Arg| a.name().is_some_and(|n| n == "args");
    let first = args.iter().find(named).or(args.first())?;
    let first = &first.texts;
    if let [line] = first.as_slice() {
        if line.contains(char::is_whitespace) {
            return Some(line.clone());
        }
    }
    let quoted = |w: &String| format!("'{}'", w.replace('\'', "'\\''"));
    let given = args.iter().filter(|a| a.name().is_none_or(|n| n == "args"));
    let words: Vec<String> = given.flat_map(|a| &a.texts).map(quoted).collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn is_write_mode(m: &str) -> bool {
    m.len() <= 3
        && m.chars().all(|x| "rwabxt+U".contains(x))
        && m.chars().any(|x| "wax+".contains(x))
}

fn opens_by_flag(code: &str) -> bool {
    ["O_WRONLY", "O_RDWR", "O_TRUNC", "O_CREAT", "O_APPEND"]
        .iter()
        .any(|f| code.contains(f))
}

/// What stands before the dot (or `::`) in front of a call: the name of its owner, and the path when the owner is a
/// path object (`Path('a')`, `Pathname.new('a')`). `None` for a call by itself, an empty name for another owner.
fn receiver(before: &[char], names: &Names, lang: Lang) -> (Option<String>, Option<String>) {
    let text: String = before.iter().collect();
    let Some(mut owner) = text.strip_suffix('.').or_else(|| text.strip_suffix("::")) else {
        return (None, None);
    };
    let other = (Some(String::new()), None);
    loop {
        if !owner.ends_with(')') {
            return (Some(last_word(owner).to_string()), None);
        }
        let mut depth = 0;
        let open = owner.char_indices().rev().find(|(_, x)| {
            depth += i32::from(*x == ')') - i32::from(*x == '(');
            depth == 0
        });
        let Some((open, _)) = open else {
            return other;
        };
        let class = last_word(&owner[..open]);
        // `Path('a').resolve()` is the same path.
        if matches!(class, "resolve" | "absolute" | "expanduser") {
            if let Some(o) = owner[..open - class.len()].strip_suffix('.') {
                owner = o;
                continue;
            }
        }
        let inner: Vec<char> = owner[open..].chars().collect();
        let first = arguments(&inner, 1, false, lang)
            .first()
            .and_then(|a| a.texts.first().cloned());
        let of_pathname = class == "new" && owner[..open].ends_with("Pathname.new");
        if of_pathname || names.path_class(class) {
            return (Some(String::new()), first);
        }
        // `require('fs').rmSync('a')`: the module is named in the call.
        if matches!(class, "require" | "__import__" | "import_module") {
            let module = first.unwrap_or_default();
            let module = module.trim_start_matches("node:").split('/').next();
            return (module.map(str::to_string), None);
        }
        return other;
    }
}

/// The word that a text ends with.
fn last_word(s: &str) -> &str {
    let from = s
        .char_indices()
        .rev()
        .take_while(|(_, x)| is_word(*x))
        .last();
    from.map_or("", |(k, _)| &s[k..])
}
