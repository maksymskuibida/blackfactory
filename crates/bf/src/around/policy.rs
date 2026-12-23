//! The policy file of a project: advice for Claude that the engine does not enforce. The engine only keeps
//! track of when the file changed, so the human sees an edit, and shows its text on the checklist.

use crate::remote::Factory;
use crate::store::{layout, Project};
use crate::strings::t;
use crate::util::sha256_hex;

/// The lines of the file the checklist shows; the rest stays behind a fold.
pub const SHOWN_LINES: usize = 40;

/// What a read of the file finds against the hash last noticed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// There is no policy file. Nothing is written for that.
    Missing,
    /// The file is as last noticed.
    Same,
    /// The file is new or differs from the last noticed hash: the hash goes into the event
    /// `policy.noticed`, an entry for the human. The first sight of a file counts as an edit.
    Edited { hash: String },
}

pub fn hash_of(text: &str) -> String {
    sha256_hex(text.as_bytes())
}

/// `text` is the file's text, or `None` when there is no file; `last` is the hash of the last
/// `policy.noticed` event of the intent.
pub fn seen(text: Option<&str>, last: Option<&str>) -> Seen {
    let Some(text) = text else {
        return Seen::Missing;
    };
    let hash = hash_of(text);
    if last == Some(hash.as_str()) {
        Seen::Same
    } else {
        Seen::Edited { hash }
    }
}

/// The text the checklist shows and how many lines are left behind the fold.
pub fn advisor(text: &str) -> (String, usize) {
    let lines: Vec<&str> = text.lines().collect();
    let shown = lines.iter().take(SHOWN_LINES).copied().collect::<Vec<_>>();
    (shown.join("\n"), lines.len().saturating_sub(SHOWN_LINES))
}

/// The note that says how much is hidden and in which file it is, or none when everything is shown.
pub fn more_line(hidden: usize, file: &str) -> Option<String> {
    (hidden > 0).then(|| {
        t(
            "around.policy.more",
            &[("n", &hidden.to_string()), ("file", file)],
        )
    })
}

/// The policy's text file as a path from the top of the repository that holds the factory.
pub fn file_shown(p: &Project) -> String {
    let file = layout::advice_file(&p.root);
    let below = file.strip_prefix(&p.root).unwrap_or(&file);
    let prefix = Factory::open(p)
        .ok()
        .flatten()
        .map_or(String::new(), |f| f.prefix);
    format!("{prefix}{}", below.to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_no_event_and_a_first_sight_is_an_edit() {
        assert_eq!(seen(None, None), Seen::Missing);
        assert_eq!(seen(None, Some("abc")), Seen::Missing);
        let Seen::Edited { hash } = seen(Some("be kind"), None) else {
            panic!("a first sight is an edit")
        };
        assert_eq!(hash, hash_of("be kind"));
        assert_eq!(seen(Some("be kind"), Some(&hash)), Seen::Same);
        assert!(matches!(
            seen(Some("be kinder"), Some(&hash)),
            Seen::Edited { .. }
        ));
    }

    #[test]
    fn the_checklist_shows_forty_lines_and_says_how_many_are_folded() {
        let text: String = (1..=45).map(|i| format!("line {i}\n")).collect();
        let (shown, hidden) = advisor(&text);
        assert_eq!(shown.lines().count(), 40);
        assert_eq!(hidden, 5);
        assert_eq!(
            more_line(hidden, "factory/policy.md").unwrap(),
            "5 more lines are in the policy file, factory/policy.md."
        );
        let (all, none) = advisor("one\ntwo\n");
        assert_eq!(all, "one\ntwo");
        assert_eq!((none, more_line(none, "x")), (0, None));
    }
}
