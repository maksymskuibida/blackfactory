//! A line read sign by sign into simple commands, with the commands inside substitutions.

mod heredoc;

use self::heredoc::Heredocs;
use super::feeds::{producer_texts, via_text};
use super::limits::*;
use super::quotes::*;
use super::words::program_index;
use super::wrappers::{is_assignment, split_short_forms, KEYWORDS};

pub(super) struct Cmd {
    pub(super) id: usize,
    pub(super) words: Vec<String>,
    pub(super) via: Option<String>,
    /// The body of a heredoc fed to this command, and whether the shell expands it.
    pub(super) heredoc: Option<(String, bool)>,
    /// The targets of the output redirects (`>`, `>>`, `>|`, `&>`) of this command.
    pub(super) redirs: Vec<String>,
    /// The targets of the input redirects (`<`; `<>` counts as an output one) of this command.
    pub(super) reads: Vec<String>,
    /// The command whose output is piped into this one (`a | this`).
    pub(super) pipe_from: Option<usize>,
    /// The text each process substitution (`<( )`) of this command writes, when it is text.
    pub(super) procs: Vec<String>,
    /// See `Call::group`.
    pub(super) group: bool,
    /// The index of a word that is itself a pattern because a group touches it (`b(f)`, `x(N)`).
    pub(super) group_word: Option<usize>,
    /// The command line evaluates text as code at run time here: arithmetic (`$(( ))`, `(( ))`,
    /// `$[ ]`), a zsh parameter flag (`${(e)V}`) or a bash parameter operator (`${V@P}`).
    pub(super) evaluates: bool,
    /// See `Parsed::frame`.
    pub(super) frame: Vec<usize>,
}

impl Cmd {
    /// A command made of `words` alone.
    pub(super) fn of(words: Vec<String>) -> Cmd {
        Cmd {
            id: 0,
            words,
            via: None,
            heredoc: None,
            redirs: vec![],
            reads: vec![],
            pipe_from: None,
            procs: vec![],
            group: false,
            group_word: None,
            evaluates: false,
            frame: Vec::new(),
        }
    }
}

/// Read `text` into simple commands, pushing them (and the commands inside `$( )` and backticks) onto
/// `out`.
pub(super) fn parse(
    text: &str,
    via: Option<&str>,
    depth: usize,
    counter: &mut usize,
    out: &mut Vec<Cmd>,
) {
    SUBSTITUTIONS.with(|s| {
        let (limit, read, over) = s.get();
        // Each line is counted by itself: a parse from the top starts again.
        let read = if via.is_none() { 0 } else { read + 1 };
        s.set((limit, read, over || limit.is_some_and(|l| read > l)));
    });
    crate::loadstats::bump(crate::loadstats::Kind::GuardParseSteps, 1);
    // Code read from inside a command (`$( )`, backticks, a pattern's code) runs in a subshell.
    let nested = via.is_some();
    if nested {
        let id = fresh_frame();
        FRAMES.with(|f| f.borrow_mut().0.push(id));
    }
    if depth <= 8 {
        Scan::of(text, via, depth, counter, out).read();
    }
    if nested {
        FRAMES.with(|f| f.borrow_mut().0.pop());
    }
}

/// One reading of a text, sign by sign. Each method for a construct begins at its first sign and leaves `i` behind
/// its last one.
struct Scan<'a> {
    b: Vec<char>,
    i: usize,
    /// How the text is reached, and how deep it stands in others.
    via: Option<&'a str>,
    depth: usize,
    /// The next number for a command.
    counter: &'a mut usize,
    out: &'a mut Vec<Cmd>,

    /// The word being read, whether there is one (it may be empty), and whether it holds a quote or a backslash.
    cur: String,
    in_word: bool,
    cur_quoted: bool,
    /// Set after a redirect operator: `Some(true)` for an output redirect, `Some(false)` for an input one.
    redir: Option<bool>,
    /// `<<<`: the next word is the text fed to the command.
    here_string: bool,
    /// After `>&` or `<&` and a space: a target of digits or `-` names a descriptor, not a file.
    dup: bool,

    /// The command being read, field by field as in `Cmd`.
    cmd_id: usize,
    words: Vec<String>,
    redirs: Vec<String>,
    reads: Vec<String>,
    procs: Vec<String>,
    group: bool,
    group_word: Option<usize>,
    evaluates: bool,
    /// Whether it has an input redirect.
    reads_redirect: bool,
    /// The command that pipes into it.
    pipe_in: Option<usize>,

    /// The groups opened and not yet closed: `true` for a subshell, `false` for the list of a `case` pattern or a
    /// `for x (..)`.
    sub_depth: Vec<bool>,
    /// The numbers of the subshells (`( )`) open around the command being read.
    sub_frames: Vec<usize>,

    heredocs: Heredocs,
}

impl<'a> Scan<'a> {
    fn of(
        text: &str,
        via: Option<&'a str>,
        depth: usize,
        counter: &'a mut usize,
        out: &'a mut Vec<Cmd>,
    ) -> Scan<'a> {
        let cmd_id = *counter;
        *counter += 1;
        Scan {
            b: text.chars().collect(),
            i: 0,
            via,
            depth,
            counter,
            out,
            cur: String::new(),
            in_word: false,
            cur_quoted: false,
            redir: None,
            here_string: false,
            dup: false,
            cmd_id,
            words: Vec::new(),
            redirs: Vec::new(),
            reads: Vec::new(),
            procs: Vec::new(),
            group: false,
            group_word: None,
            evaluates: false,
            reads_redirect: false,
            pipe_in: None,
            sub_depth: Vec::new(),
            sub_frames: Vec::new(),
            heredocs: Heredocs::default(),
        }
    }

    fn read(mut self) {
        while self.i < self.b.len() && !past_the_limit() {
            self.step();
        }
        self.end_cmd();
        self.attach_heredocs();
    }

    /// The sign `k` places on.
    fn at(&self, k: usize) -> Option<char> {
        self.b.get(self.i + k).copied()
    }

    /// Reads what begins here. The order of the arms counts.
    fn step(&mut self) {
        let c = self.b[self.i];
        let next = self.at(1);
        match c {
            '\\' => self.backslash(),
            '\'' => self.single_quote(),
            '"' => self.double_quote(),
            '$' => self.dollar(),
            '`' => {
                self.in_word = true;
                self.backticks();
            }
            '#' if self.begins_a_comment() => {
                while self.at(0).is_some_and(|c| c != '\n') {
                    self.i += 1;
                }
            }
            '\n' => {
                self.end_cmd();
                self.read_heredocs();
                self.i += 1;
            }
            ' ' | '\t' | '\r' => {
                self.end_word();
                self.i += 1;
            }
            '(' if self.begins_arithmetic() => self.arithmetic(),
            '(' if self.in_word && self.cur == "=" => self.printed_file(),
            '(' if self.in_word || program_index(&self.words).is_some() => self.parenthesis(),
            ';' | '|' | '(' | ')' => self.separator(c),
            '&' => self.ampersand(),
            '>' | '<' if next == Some('(') => self.process_substitution(c),
            '>' | '<' => self.redirect(c),
            _ => {
                self.in_word = true;
                self.cur.push(c);
                self.i += 1;
            }
        }
    }

    /// Reads the text of a substitution or a group, whose commands run one level deeper.
    fn deeper(&mut self, text: &str, via: Option<&str>) {
        parse(text, via, self.depth + 1, self.counter, self.out);
    }

    fn end_word(&mut self) {
        if self.in_word {
            let w = std::mem::take(&mut self.cur);
            match self.redir.take() {
                Some(true) => {
                    // `>& 2`, `>&-` and `>&$fd` name a descriptor.
                    let descriptor =
                        w == "-" || w.starts_with('$') || w.chars().all(|d| d.is_ascii_digit());
                    if !(self.dup && descriptor) {
                        self.redirs.push(w)
                    }
                }
                Some(false) if self.here_string => {
                    self.heredocs.feed(self.cmd_id, format!("{w}\n"), true)
                }
                Some(false) => self.reads.push(w),
                None => self.words.push(w),
            }
            self.in_word = false;
            self.here_string = false;
            self.dup = false;
        }
        self.cur_quoted = false;
    }

    fn end_cmd(&mut self) {
        self.end_word();
        self.redir = None;
        self.dup = false;
        if !self.words.is_empty()
            || !self.redirs.is_empty()
            || self.evaluates
            || self.reads_redirect
        {
            self.push_cmd();
        }
        self.group = false;
        self.group_word = None;
        self.evaluates = false;
        self.reads_redirect = false;
        self.cmd_id = *self.counter;
        *self.counter += 1;
    }

    fn push_cmd(&mut self) {
        let via = self.via.map(|v| v.to_string());
        let frame = frame_now(&self.sub_frames);
        // zsh's short forms run a command in the same simple command: `if [[ x ]] cmd`,
        // `while (( x )) { cmd }`, `coproc NAME { cmd; }`.
        let mut parts = split_short_forms(std::mem::take(&mut self.words));
        let words = parts.pop().unwrap_or_default();
        let first_len = parts.iter().map(|p| p.len()).sum::<usize>();
        for p in parts {
            self.out.push(Cmd {
                id: *self.counter,
                via: via.clone(),
                group: self.group,
                frame: frame.clone(),
                ..Cmd::of(p)
            });
            *self.counter += 1;
        }
        self.out.push(Cmd {
            id: self.cmd_id,
            words,
            via,
            heredoc: None,
            redirs: std::mem::take(&mut self.redirs),
            reads: std::mem::take(&mut self.reads),
            pipe_from: self.pipe_in.take(),
            procs: std::mem::take(&mut self.procs),
            group: self.group,
            // The pattern word's index in the last part.
            group_word: self.group_word.and_then(|k| k.checked_sub(first_len)),
            evaluates: self.evaluates,
            frame,
        });
    }

    fn backslash(&mut self) {
        if let Some(c) = self.at(1) {
            if c != '\n' {
                self.cur.push(c);
                self.in_word = true;
                self.cur_quoted = true;
            }
            self.i += 1;
        }
        self.i += 1;
    }

    fn single_quote(&mut self) {
        self.in_word = true;
        self.cur_quoted = true;
        self.i += 1;
        while let Some(c) = self.at(0).filter(|c| *c != '\'') {
            self.cur.push(c);
            self.i += 1;
        }
        self.i += 1;
    }

    fn double_quote(&mut self) {
        self.in_word = true;
        self.cur_quoted = true;
        self.i += 1;
        while let Some(c) = self.at(0).filter(|c| *c != '"') {
            let next = self.at(1);
            if let ('\\', Some(quoted)) = (c, next) {
                if matches!(quoted, '$' | '`' | '"' | '\\') {
                    self.cur.push(quoted);
                } else if quoted != '\n' {
                    self.cur.push('\\');
                    self.cur.push(quoted);
                }
                self.i += 2;
                continue;
            }
            self.evaluates |= evaluates_at(&self.b, self.i);
            match c {
                '$' if self.begins_a_brace_command() => self.brace_command(),
                '$' if next == Some('(') => self.substitution(),
                '`' => self.backticks(),
                _ => {
                    self.cur.push(c);
                    self.i += 1;
                }
            }
        }
        self.i += 1;
    }

    /// `$( )`: its commands run, and what they print stands in the word.
    fn substitution(&mut self) {
        let (inner, next) = balanced(&self.b, self.i + 2);
        self.cur.push_str("$(..)");
        self.deeper(&inner, Some("$("));
        self.i = next;
    }

    fn backticks(&mut self) {
        let (inner, j) = backtick(&self.b, self.i);
        self.cur.push_str("`..`");
        self.deeper(&inner, Some("`"));
        self.i = j + 1;
    }

    fn begins_a_brace_command(&self) -> bool {
        self.at(1) == Some('{') && matches!(self.at(2), Some(' ' | '\t' | '\n' | '|'))
    }

    /// bash 5.3's `${ cmd; }` and `${| cmd; }` run commands in this shell, like `$( )`.
    fn brace_command(&mut self) {
        let (inner, next) = braced(&self.b, self.i + 2);
        self.cur.push_str("$(..)");
        self.deeper(inner.strip_prefix('|').unwrap_or(&inner), Some("$("));
        self.i = next;
    }

    /// A `$` outside double quotes.
    fn dollar(&mut self) {
        self.in_word = true;
        match self.at(1) {
            Some('(') => {
                self.evaluates |= evaluates_at(&self.b, self.i);
                self.substitution();
            }
            Some('\'') => self.ansi_quote(),
            Some('{') if self.begins_a_brace_command() => self.brace_command(),
            Some('[') => self.bracket_arithmetic(),
            Some('{') => self.parameter(),
            _ => {
                self.evaluates |= evaluates_at(&self.b, self.i);
                self.cur.push('$');
                self.i += 1;
            }
        }
    }

    /// `$'...'`: a quote whose backslash escapes the shell decodes (`$'\''`, `$'\x72'` is `r`, `$'\157'` is `o`).
    /// Its text is the word's; an escape the parse cannot decode leaves a `$` in front, so the word counts as one
    /// the parse does not read.
    fn ansi_quote(&mut self) {
        self.cur_quoted = true;
        let (text, unknown, next) = ansi_c(&self.b, self.i + 2);
        if unknown {
            self.cur.push('$');
        }
        self.cur.push_str(&text);
        self.i = next + 1;
    }

    /// `$[ ... ]`: arithmetic. Its text is read on its own, so a `<<` in it takes no heredoc body, and a
    /// substitution in it still runs.
    fn bracket_arithmetic(&mut self) {
        self.evaluates = true;
        let from = self.i + 2;
        let mut j = from;
        let mut open = 1usize;
        while let Some(c) = self.b.get(j) {
            match c {
                '[' => open += 1,
                ']' => open -= 1,
                _ => {}
            }
            if open == 0 {
                break;
            }
            j += 1;
        }
        let inner: String = self.b[from..j].iter().collect();
        self.deeper(&inner, Some("$("));
        self.cur.push_str("$[..]");
        self.i = j + 1;
    }

    /// `${...}` up to its own `}`: quotes and nested braces inside it are skipped, and the substitutions inside it
    /// run (`${V:-$(cmd)}`).
    fn parameter(&mut self) {
        self.evaluates |= evaluates_at(&self.b, self.i);
        self.cur.push('$');
        self.i += 1;
        let mut open = 0usize;
        while let Some(c) = self.at(0) {
            match (c, self.at(1)) {
                ('\\', Some(quoted)) => {
                    self.cur.push(c);
                    self.cur.push(quoted);
                    self.i += 2;
                }
                ('\'' | '"', _) => self.quote_in_a_parameter(c),
                ('$', Some('(')) => self.substitution(),
                ('`', _) => self.backticks(),
                _ => {
                    self.cur.push(c);
                    self.i += 1;
                    match c {
                        '{' => open += 1,
                        '}' => open -= 1,
                        _ => {}
                    }
                    if c == '}' && open == 0 {
                        return;
                    }
                }
            }
        }
        self.i += 1;
    }

    /// A quote inside `${ }`, kept as it is written.
    fn quote_in_a_parameter(&mut self, quote: char) {
        self.cur.push(quote);
        self.i += 1;
        while let Some(c) = self.at(0).filter(|c| *c != quote) {
            self.cur.push(c);
            self.i += 1;
            if quote == '"' && c == '\\' {
                if let Some(quoted) = self.at(0) {
                    self.cur.push(quoted);
                    self.i += 1;
                }
            }
        }
        if self.at(0).is_some() {
            self.cur.push(quote);
        }
        self.i += 1;
    }

    /// A comment starts only where a word starts after a blank or an operator; a `#` right after a `(` or `)` is
    /// inside a zsh pattern group (`(#)x(N)`, `/(#qe:..:)`) and is a word character.
    fn begins_a_comment(&self) -> bool {
        let before = self.i.checked_sub(1).map(|k| self.b[k]);
        !self.in_word
            && before.is_none_or(|c| matches!(c, ' ' | '\t' | '\r' | '\n' | ';' | '&' | '|'))
    }

    /// `(( ... ))` wherever it stands (`time (( ))`, `{ (( )) }`, `for (( ))`, and glued to any keyword: `for((`,
    /// `while((`, `then((`, `do((`, `!((`).
    fn begins_arithmetic(&self) -> bool {
        let keyword = |w: &String| KEYWORDS.contains(&w.as_str());
        let closes = || {
            let (_, next) = balanced(&self.b, self.i + 2);
            self.b.get(next) == Some(&')')
        };
        let glued = || {
            self.words.iter().all(keyword)
                && !self.cur_quoted
                && (keyword(&self.cur)
                    || matches!(self.cur.as_str(), "for" | "time" | "select" | "foreach"))
        };
        self.at(1) == Some('(') && closes() && (!self.in_word || glued())
    }

    /// Arithmetic evaluates what it reads. A `<<` in it is a shift, never a heredoc: its text is read on its own so
    /// nothing after it is taken for a heredoc body; a substitution in it still runs. After a word that is not a
    /// keyword or a wrapper it may also be a zsh pattern group, so the command is marked.
    fn arithmetic(&mut self) {
        self.end_word();
        let leads = |w: &String| {
            KEYWORDS.contains(&w.as_str())
                || matches!(
                    w.as_str(),
                    "for" | "while" | "until" | "if" | "elif" | "time" | "repeat"
                )
        };
        if !self.words.iter().all(leads) {
            self.group = true;
        }
        self.end_cmd();
        let (inner, next) = balanced(&self.b, self.i + 2);
        self.evaluates = true;
        self.end_cmd();
        self.deeper(&inner, self.via);
        self.i = next + 1;
    }

    /// zsh's `=( ... )`: its commands run, and what they print is a file, as for `<( )`.
    fn printed_file(&mut self) {
        self.cur.clear();
        let (local, next) = self.apart(self.i + 1);
        self.takes_what_is_printed(&local);
        self.out.extend(local);
        self.cur.push_str("<(..)");
        self.i = next;
    }

    /// A process substitution: its commands run, and what they print is a file for the command it stands in.
    fn process_substitution(&mut self, c: char) {
        self.end_word();
        let (mut local, next) = self.apart(self.i + 2);
        if c == '<' {
            self.takes_what_is_printed(&local);
        } else {
            // `cmd > >(sh)`: the commands inside read what this command writes.
            for lc in local.iter_mut() {
                lc.pipe_from.get_or_insert(self.cmd_id);
            }
        }
        self.out.extend(local);
        self.cur.push_str("<(..)");
        self.in_word = true;
        self.i = next;
    }

    /// The commands of the group whose text begins at `from`, and the place behind it.
    fn apart(&mut self, from: usize) -> (Vec<Cmd>, usize) {
        let (inner, next) = balanced(&self.b, from);
        let mut local: Vec<Cmd> = Vec::new();
        parse(&inner, None, self.depth + 1, self.counter, &mut local);
        (local, next)
    }

    fn takes_what_is_printed(&mut self, local: &[Cmd]) {
        let texts = producer_texts(local);
        let printed = local.iter().filter_map(|lc| texts.get(&lc.id).cloned());
        self.procs.extend(printed);
    }

    /// An unquoted `(` inside a word, or after the program, starts no subshell: zsh reads it as a pattern group
    /// (`x(N)`, `(check|zz)`, `chec(k)`, `(a #b)`), bash's extglob too (`@(x)`), and a pattern may vanish or join
    /// its neighbours. `name()`, `a=(..)` and the lists of `for x (..)`, `select`, `foreach` and `case` patterns
    /// stay what they are.
    fn parenthesis(&mut self) {
        let (words, cur) = (&self.words, &self.cur);
        let lists = words
            .first()
            .is_some_and(|w| matches!(w.as_str(), "for" | "foreach" | "select" | "case"));
        // An empty `()` (or `( )`) defines functions, glued or not: `name()`, `name () {`, `function name () {`,
        // zsh's `name1 name2 () { }`. Its body is read as commands.
        let empty = balanced(&self.b, self.i + 1).0.trim().is_empty();
        let defines = empty
            && match self.in_word {
                true => words.iter().all(|w| w == "function"),
                false => !words.is_empty() && !lists,
            };
        // `name=(` and `name+=(` alone start an array; `/de[=v](..)` is a pattern.
        let array = self.in_word
            && words.is_empty()
            && (cur
                .strip_suffix("+=")
                .is_some_and(|k| is_assignment(&format!("{k}=")))
                || (cur.ends_with('=') && is_assignment(cur)));
        let list = !self.in_word && lists;
        if !(defines || array || list) {
            return self.pattern_group();
        }
        if !(defines || array) {
            self.group = true;
        }
        self.end_cmd();
        // Its `)` closes no subshell.
        self.sub_depth.push(false);
        self.i += 1;
    }

    /// A pattern group is part of the word: its text holds no command, no blank ends it and no `#` starts a comment
    /// in it.
    fn pattern_group(&mut self) {
        self.group = true;
        let (inner, next) = balanced(&self.b, self.i + 1);
        // A substitution inside a pattern still runs (`x(|$(cmd))`).
        for (code, v) in substitutions(&inner) {
            self.deeper(&code, Some(v));
        }
        if self.in_word {
            // The pattern is the word before the `(`: when that is the program, the program is a pattern too
            // (`b(f) record put` runs `bf` where a file `bf` exists).
            self.group_word = Some(self.words.len());
        }
        // zsh's `e` glob qualifier runs shell code: `x(e:'cmd':)`. Read fail-closed: the code of every group in a
        // word, with or without characters before it, unless its unquoted text holds `|` (an alternation,
        // `src/(a|b)/x`). zsh decides whether a group is the word's last at run time (an expansion after it may be
        // empty: `/(e:..:)$E`), and a `~` is special only under `extended_glob` (measured: both run their code). A
        // group that opens its word (`(e:'cmd':)`) runs nothing in zsh (measured), and is read anyway.
        let bare = unquoted_only(&inner);
        let explicit = bare.trim_start().starts_with("#q");
        if explicit || !bare.contains('|') {
            for code in qualifier_code(&inner, self.depth + 1) {
                self.deeper(&code, Some(&via_text("glob_qualifier")));
            }
        }
        // The group stays part of the word; the word goes on after it.
        let goes_on = |c: &char| !" \t\r\n;&|()<>".contains(*c);
        self.in_word = self.in_word || self.b.get(next).is_some_and(goes_on);
        self.i = next;
    }

    fn separator(&mut self, c: char) {
        let ended = self.cmd_id;
        self.end_cmd();
        // The `)` of a `case` pattern closes no subshell.
        match c {
            '(' => {
                self.sub_depth.push(true);
                self.sub_frames.push(fresh_frame());
            }
            ')' => {
                if self.sub_depth.pop() == Some(true) {
                    self.sub_frames.pop();
                }
            }
            _ if self.at(1) == Some(c) => self.i += 1,
            // `a | b`: `b` reads what `a` writes.
            '|' => self.pipe_in = Some(ended),
            _ => {}
        }
        self.i += 1;
    }

    fn ampersand(&mut self) {
        if self.at(1) == Some('>') {
            self.end_word();
            while self.at(1) == Some('>') {
                self.i += 1;
            }
            self.redir = Some(true);
            self.in_word = false;
        } else {
            self.end_cmd();
            if self.at(1) == Some('&') {
                self.i += 1;
            }
        }
        self.i += 1;
    }

    fn redirect(&mut self, op: char) {
        // zsh reads `<->` and `<1-9>` as a number range pattern, bash as redirects.
        if number_range(&self.b, self.i).is_some() {
            self.group = true;
        }
        // A file descriptor before the operator (`2>`), or a variable that gets one (`{fd}>`), belongs to it.
        let descriptor = self.cur.chars().all(|d| d.is_ascii_digit()) || is_fd_var(&self.cur);
        if self.in_word && descriptor && !self.cur.is_empty() {
            self.cur.clear();
            self.in_word = false;
        } else {
            self.end_word();
        }
        if op == '<' {
            self.reads_redirect = true;
        }
        let mut count = 1;
        while count < 3 && self.at(1) == Some(op) {
            self.i += 1;
            count += 1;
        }
        match (op, count) {
            ('<', 2) => self.open_heredoc(),
            ('<', 3) => {
                self.here_string = true;
                self.redir = Some(false);
            }
            _ if self.at(1) == Some('&') => self.descriptor(op),
            _ => {
                if op == '>' && self.at(1) == Some('|') {
                    self.i += 1;
                }
                self.redir = Some(op == '>');
            }
        }
        self.i += 1;
    }

    /// `>&2`, `<&3`, `>&-`: a word of digits or `-` alone names a descriptor. Any other word after it (`>&file`,
    /// `>& file`, `>&2x`) is the target: a file for `>&`, never a word of the command.
    fn descriptor(&mut self, op: char) {
        self.i += 1;
        let from = self.i + 1;
        let ends = |c: &char| " \t\r\n;|&()<>".contains(*c);
        let target: Vec<char> = self.b[from..]
            .iter()
            .copied()
            .take_while(|c| !ends(c))
            .collect();
        if !target.is_empty() && target.iter().all(|d| d.is_ascii_digit() || *d == '-') {
            self.i += target.len();
        } else {
            self.redir = Some(op == '>');
            self.dup = true;
        }
    }
}
