//! Heredocs: the word that ends one, its body on the lines below, and the command it is fed to.

use super::super::feeds::via_text;
use super::super::quotes::{backtick, balanced, evaluates_at, substitutions};
use super::{parse, Cmd, Scan};
use std::collections::HashMap;

/// A heredoc whose body comes after the end of the line.
struct Pending {
    cmd: usize,
    delim: String,
    strip_tabs: bool,
    expands: bool,
}

#[derive(Default)]
pub(super) struct Heredocs {
    pending: Vec<Pending>,
    /// The text fed to each command, and whether the shell expands it.
    bodies: HashMap<usize, (String, bool)>,
    /// Bodies whose delimiter line was not found.
    unclosed: Vec<String>,
}

impl Heredocs {
    pub(super) fn feed(&mut self, cmd: usize, text: String, expands: bool) {
        self.bodies.insert(cmd, (text, expands));
    }
}

impl Scan<'_> {
    /// A heredoc: `<<`, `<<-`, `<<'EOF'`, `<<"EOF"`. Begins at the last sign of the operator and ends at the last one
    /// of the delimiter.
    pub(super) fn open_heredoc(&mut self) {
        let strip_tabs = self.at(1) == Some('-');
        if strip_tabs {
            self.i += 1;
        }
        while matches!(self.at(1), Some(' ' | '\t')) {
            self.i += 1;
        }
        let (delim, quoted) = self.delimiter();
        self.heredocs.pending.push(Pending {
            cmd: self.cmd_id,
            delim,
            strip_tabs,
            expands: !quoted,
        });
    }

    /// The delimiter is one shell word: a quoted part keeps its spaces (`<< "E F"`).
    fn delimiter(&mut self) -> (String, bool) {
        let mut delim = String::new();
        let mut quoted = false;
        while let Some(c) = self.at(1).filter(|c| !" \t\n;|&()<>".contains(*c)) {
            self.i += 1;
            match (c, self.at(1)) {
                // `$'E'` and `$"E"` are the delimiter `E`.
                ('$', Some('\'' | '"')) => {}
                // `$(x)` and a backtick stay in the delimiter as written.
                ('$', Some('(')) => {
                    let (inner, next) = balanced(&self.b, self.i + 2);
                    delim.push_str("$(");
                    delim.push_str(&inner);
                    delim.push(')');
                    self.i = next - 1;
                }
                ('`', _) => {
                    let (_, j) = backtick(&self.b, self.i);
                    let end = j.min(self.b.len() - 1);
                    delim.extend(self.b[self.i..=end].iter());
                    self.i = end;
                }
                ('\'' | '"', _) => {
                    quoted = true;
                    while let Some(inside) = self.at(1).filter(|x| *x != c) {
                        self.i += 1;
                        delim.push(inside);
                    }
                    if self.at(1).is_some() {
                        self.i += 1;
                    }
                }
                ('\\', next) => {
                    quoted = true;
                    if let Some(next) = next {
                        self.i += 1;
                        delim.push(next);
                    }
                }
                _ => delim.push(c),
            }
        }
        (delim, quoted)
    }

    /// The heredocs declared on a line read their bodies at its end. Begins at the newline and ends at the one that
    /// ends the last delimiter line, or at the end.
    pub(super) fn read_heredocs(&mut self) {
        for p in std::mem::take(&mut self.heredocs.pending) {
            let mut body = String::new();
            let mut found = false;
            self.i += 1;
            while self.i < self.b.len() {
                let rest = self.b[self.i..].iter();
                let line: String = rest.take_while(|c| **c != '\n').collect();
                self.i += line.chars().count();
                let ends = match p.strip_tabs {
                    true => line.trim_start_matches('\t'),
                    false => line.as_str(),
                };
                if ends == p.delim {
                    found = true;
                    break;
                }
                body.push_str(&line);
                body.push('\n');
                self.i += 1;
            }
            // A body whose delimiter line never comes may be a misreading: its lines are also read as commands, so
            // nothing the shell may run is hidden.
            if !found {
                self.heredocs.unclosed.push(body.clone());
            }
            self.heredocs.feed(p.cmd, body, p.expands);
        }
    }

    /// Gives each command its body, and reads the substitutions that an expanding body would run.
    pub(super) fn attach_heredocs(mut self) {
        let mut extra: Vec<Cmd> = Vec::new();
        for cmd in self.out.iter_mut() {
            let Some((body, expands)) = self.heredocs.bodies.remove(&cmd.id) else {
                continue;
            };
            if expands {
                for (inner, v) in substitutions(&body) {
                    parse(&inner, Some(v), self.depth + 1, self.counter, &mut extra);
                }
                let b: Vec<char> = body.chars().collect();
                let open = |k: usize| k == 0 || b[k - 1] != '\\';
                cmd.evaluates |= (0..b.len()).any(|k| evaluates_at(&b, k) && open(k));
            }
            cmd.heredoc = Some((body, expands));
        }
        // Marked as read from a heredoc body, so nothing in it counts as a plain call or a definition.
        let how = via_text("heredoc_body");
        for body in std::mem::take(&mut self.heredocs.unclosed) {
            parse(&body, Some(&how), self.depth + 1, self.counter, &mut extra);
        }
        self.out.extend(extra);
    }
}
