//! The words of a command that are a path in the state folder, whatever the program and however they are spelled.

use super::super::programs::text_words;
use super::super::refusals::No;
use super::super::targets::word_path_denial;
use super::super::variables::subst_vars;
use super::folder::Here;
use super::{no, spent, Line};
use crate::shell::Parsed;

pub(super) fn judge(line: &Line, p: &Parsed, here: &Here) -> Result<(), No> {
    let message_at = text_words(&p.words);
    for (k, w) in p.named().enumerate() {
        let steps = 1 + w.len() / 16;
        spent(steps)?;
        // The text of a commit message is text, whatever files it names.
        if message_at.contains(&k) {
            continue;
        }
        // A line that turns on `dotglob` or sets `GLOBIGNORE` changes what every glob matches: no
        // glob word on it can be decided.
        no(word_path_denial(line.table, w, &here.dir))?;
        // A variable the line set earlier: the word is judged under each value it may have, and a
        // variable nothing set (or a `~-`), followed by the path of a lock, is refused.
        if !w.contains('$') && !w.starts_with('~') {
            continue;
        }
        for r in &line.readings {
            spent(steps)?;
            let f = subst_vars(w, r);
            if f != *w {
                no(word_path_denial(line.table, &f, &here.dir))?;
            }
        }
    }
    Ok(())
}
