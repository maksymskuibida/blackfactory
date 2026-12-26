//! The rule files and their accepted text: the policy files, the rule file of each space, the instruction file of the
//! factory's repository, its rules folder and the paths that the policy's head line `rules:` adds.
//!
//! The accepted text of a file is that of the newest line `rulefile.accepted` for its path. Any difference
//! between a file and its accepted text is a change, whoever made it. A change that happened during a turn and that
//! no verdict covers goes back at the end of the turn and waits as a proposal. The engine holds no edit and
//! refuses no command because of a rule file: only the end of a turn and the sync act.
//!
//! - [`watch`] says which files are watched and what they hold.
//! - [`quick`] is the copy of what the log says, so that a hook reads no log.
//! - [`turn`] acts at the start and at the end of a turn.
//! - [`propose`] writes a change down and puts the text back that stood there.
//! - [`rule`] is `bf rule propose`: a proposal that no edit of the file made.
//! - [`list`] puts what waits on the list for the human, and does what their word says of it.
//! - [`layer`] is the line under a rule that comes from a run of an earlier engine.
//! - [`ask`] is the judge's part: `bf verdict ask --rule` and its answer.
//! - [`carry`] is the sync's part.
//! - [`stands`] says whether the text of a rule stands in a file.
//! - [`told`] tells a running session that the rules changed.

pub mod ask;
pub mod carry;
pub mod list;
pub mod of_intent;
pub mod plain_answer;
pub mod propose;
pub mod rule;
pub mod seen;
pub mod stands;
pub mod told;
pub mod turn;

use crate::events;
use crate::refusal::R;
use crate::state::flow::{EntryText, POLICY_NOTICED};
pub(crate) use crate::state::rulefiles::accepted_line;
pub use crate::state::rulefiles::{copy as quick, layer, sha_of, watch};
use crate::store::accepted::RAW;
pub use crate::store::accepted::{asked_settings, asked_words, settings_text};
use crate::store::{layout, Project};
use std::collections::BTreeSet;
use std::fs;

/// Accept a rule file that a command of the engine wrote itself, from accepted texts. Without this the end of the
/// turn would take it for a change.
pub fn accept_own(p: &Project, file: &std::path::Path) -> R<()> {
    let q = quick::fresh(p)?;
    let (Ok(text), Ok(below)) = (fs::read_to_string(file), file.strip_prefix(&p.root)) else {
        return Ok(());
    };
    if !q.begun() {
        return Ok(());
    }
    let path = format!("{}{}", q.prefix, below.to_string_lossy());
    let line = accepted_line(&path, Some(&text), "engine");
    crate::context::record::append_many_at(
        p,
        events::Place::Workspace,
        vec![(events::RULEFILE_ACCEPTED.to_string(), line)],
    )?;
    quick::fresh(p)?;
    Ok(())
}

/// The advisor's text in force: the accepted text of `policy.md` with the section on the way of building as it
/// stands in the file now. The file as it is on a machine without the key, and where no text is accepted yet.
pub fn advice_text(p: &Project) -> Option<String> {
    let now = fs::read_to_string(layout::advice_file(&p.root)).ok();
    if crate::reader::is_reader(p) {
        return now;
    }
    let Some(q) = quick::read(&p.state_dir()) else {
        return now;
    };
    let path = watch::advice_path(&q.prefix);
    let Some(held) = q.files.get(&path) else {
        return now;
    };
    if watch::stands_for_other(held.text.as_deref())
        || watch::canon(&q.prefix, &path, now.clone()) == held.text
    {
        return now;
    }
    watch::render(&q.prefix, &path, held.text.as_deref(), now.as_deref())
}

/// The edits of the policy whose text nothing holds any more, of these lines of the log of an intent: a line keeps the hash
/// alone of a very large text, and another one is in force now.
pub fn policy_edits_without_text(p: &Project, lines: &[serde_json::Value]) -> BTreeSet<String> {
    let edits = lines.iter().filter(|l| l["kind"] == POLICY_NOTICED);
    let mut hashed = edits.filter(|l| !l["text"].is_string()).peekable();
    if hashed.peek().is_none() {
        return BTreeSet::new();
    }
    let now = advice_text(p).map(|text| crate::util::sha256_hex(text.as_bytes()));
    hashed
        .filter(|l| l["hash"].as_str() != now.as_deref() || now.is_none())
        .filter_map(|l| l["id"].as_str().map(str::to_string))
        .collect()
}

/// Put the policy text in force where an entry about an edit holds only its hash, so that the human sees what they are
/// asked about. The log keeps no very large text.
pub fn fill_policy_texts<'a>(p: &Project, entries: impl Iterator<Item = &'a mut EntryText>) {
    let texts = entries
        .filter(|e| e.kind == "policy")
        .flat_map(|e| [&mut e.was, &mut e.now])
        .filter(|text| watch::is_raw(Some(text.as_str())));
    let mut texts = texts.peekable();
    if texts.peek().is_none() {
        return;
    }
    let Some(now) = advice_text(p) else {
        return;
    };
    let hash = [RAW, &crate::util::sha256_hex(now.as_bytes())].concat();
    for text in texts.filter(|text| **text == hash) {
        text.clone_from(&now);
    }
}
