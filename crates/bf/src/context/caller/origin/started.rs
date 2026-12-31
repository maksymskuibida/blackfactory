//! Who started a session, as the first message in its transcript says.

use super::held::Ask;
use super::{Row, Transcripts, KIND, SOURCE, TURN};

/// Who started a session, by its first message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    /// The app: the human typed the message, or the platform handed it over, also one of another session.
    App,
    /// A script, such as one that calls `claude -p`.
    Script,
}

/// The mark of a message that a script gave Claude Code when it started it.
const OF_A_SCRIPT: &str = "sdk";

impl Transcripts {
    /// Who started the session, by the first message in its transcript. The app writes an origin into that row, and a script's
    /// call has none. None when no row says it: no transcript, an older version, or marks that are not known.
    pub(crate) fn started_by(&self, session: &str) -> Option<Start> {
        let rows = self.rows(&self.files(session), Ask::OfAnyPrompt);
        // A fork can begin with the rows of the session that it was made from.
        let is_own = |r: &&Row| r.session.is_empty() || r.session == session;
        let said = rows
            .iter()
            .filter(|r| !r.is_aside && !r.is_meta && !r.texts.is_empty());
        let first = said.filter(is_own).min_by_key(|r| &r.at)?;
        let has = |fields: &[&str], known: &dyn Fn(&str) -> bool| {
            let mut marks = first.marks.iter();
            marks.any(|(field, x)| fields.contains(field) && known(x))
        };
        if has(&[KIND], &|_| true) {
            return first.says().map(|_| Start::App);
        }
        has(&[SOURCE, TURN], &|x| x == OF_A_SCRIPT).then_some(Start::Script)
    }
}
