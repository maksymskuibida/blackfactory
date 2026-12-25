//! The workspace log (component: events workspace, D-49): the place of the events that belong to no
//! intent. Its file is `factory/spaces/log/events.jsonl`, its head lies in the state folder, and it is
//! sealed with the one key of the workspace. A project of an old kind gets this log only when its
//! first event of the workspace is written. Replaying it gives the state of the spaces, the accepted
//! hashes of their files, the change that waits and the writes put back, with no read of the log of
//! any intent (D-65).

use crate::events;
use crate::log::kinds::{Name, Past, Spaces};
use crate::refusal::R;
use crate::store::Project;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// One space as the workspace log last left it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceSt {
    pub archived: bool,
}

/// One intent as the workspace log last left it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntentSt {
    pub archived: bool,
    /// The `turn` of the latest `intent.created` with `log` = `workspace` that names one.
    pub created_turn: Option<u64>,
}

/// A message of the human recorded in the workspace log (a `human.turn` event), with what the replay
/// marks of it: `used` is set at once for text a program wrote.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnSt {
    pub seq: u64,
    pub text: String,
    pub at: String,
    pub transcript: String,
    pub session: String,
    pub space: String,
    pub intent: String,
    pub count: u64,
    pub mark: bool,
    pub notice: bool,
    pub after_notice: bool,
    pub no_id: bool,
    pub conductor: bool,
    pub used: bool,
}

/// A change of a space's files that waits to be accepted or dropped: its number and its paths.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitingChange {
    pub change: String,
    pub paths: Vec<String>,
    /// The recorded time the change was listed.
    pub at: String,
}

/// A note of code knowledge as the workspace log last left it, for one space and repository.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteSt {
    /// Whether a note was taken.
    pub taken: bool,
    /// The commit the engine read for the note taken, and the hash of its file as taken.
    pub commit: String,
    pub hash: String,
    pub at: String,
    /// The human asked for a rewrite since the note was taken.
    pub marked: bool,
    /// The write that is in flight, if any.
    pub asked: Option<AskedSt>,
    /// How many times the human asked for a rewrite: a sync of the main branch is owed once for each.
    pub refreshes: u32,
}

/// What the workspace log last recorded of the bringing in of a repository's main branch from its
/// remote, for one point of one intent (`bf repo sync`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncSt {
    /// The main branch before and after; equal when there was nothing to bring in.
    pub from: String,
    pub to: String,
    /// The sync stopped (diverged, a tree with changes, a remote out of reach) and moved nothing.
    pub stopped: Option<String>,
    pub at: String,
}

/// The place a sync is recorded under: space, intent, repository and the point of the run it was made for.
pub type SyncKey = (String, String, String, String);

/// A write of a note that was asked for and not yet taken.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedSt {
    pub intent: String,
    pub commit: String,
    pub copy: String,
    pub at: String,
}

/// The state the workspace log replays into.
#[derive(Clone, Debug, Default)]
pub struct WorkspaceState {
    pub spaces: BTreeMap<String, SpaceSt>,
    /// Keyed by space and intent.
    pub intents: BTreeMap<(String, String), IntentSt>,
    /// The accepted hash of each file of a space: space, then path.
    pub accepted: BTreeMap<String, BTreeMap<String, String>>,
    /// The accepted size in bytes of each file of a space, where the event that wrote it gave it.
    pub accepted_sizes: BTreeMap<String, BTreeMap<String, u64>>,
    /// The change of a space that waits, if any.
    pub waiting: BTreeMap<String, WaitingChange>,
    /// The notes of code knowledge, by space and repository.
    pub notes: BTreeMap<(String, String), NoteSt>,
    /// The writes put back, as space and path, in the order they happened.
    pub put_back: Vec<(String, String)>,
    /// The latest sync recorded for each place (`SyncKey`).
    pub synced: BTreeMap<SyncKey, SyncSt>,
    /// The spaces whose human gave their word, once, that the engine brings a main branch in by itself
    /// (the policy's `[repo] sync = "ask"`).
    pub sync_allowed: std::collections::BTreeSet<String>,
    /// The messages of the human that lie in the workspace log, in log order (the sessions tied to no
    /// intent, with their marks).
    pub turns: Vec<TurnSt>,
    /// The (log, sequence) pairs marked used: by `session.switched`, `intent.current.set` and every
    /// event that names a `turn` and a `log`.
    pub used: std::collections::BTreeSet<(String, u64)>,
    /// The sequence of the last `human.turn` or `human.turn.rejected`; zero when there is none.
    pub last_human_seq: u64,
    /// The sequence of the first `intent.moved` (C-55).
    pub moved_first: Option<u64>,
    /// Each event `decisions::audit::is_row_event` accepts, with the `human.turn` events they name
    /// (placed before the first decision that names them), in log order.
    pub decisions: Vec<serde_json::Value>,
    /// The sequences of the turns already kept in `decisions`.
    pub kept_turns: std::collections::BTreeSet<u64>,
    /// The events `state::fold::replay_log_with` can read a mark of a message from (every event but the
    /// registry's own kinds, which it passes over, and any event that carries a `batch`), in log order.
    /// `turns` and `marked_first` are what that replay gives over them.
    pub replay_events: Vec<serde_json::Value>,
    /// The first mark of each message used by a `message.used` event: the decision, the thing and the
    /// hash it named, as `state::fold::State::marked_first` gives it.
    pub marked_first: BTreeMap<u64, (String, String, String)>,
    /// `replay_events` grew since `turns` was settled.
    pub turns_dirty: bool,
    pub chain_ok: bool,
    pub chain_error: Option<String>,
    pub head_error: Option<String>,
    pub count: u64,
}

impl WorkspaceState {
    /// Whether a human message came after the one that created the intent in hand, as the text pass over
    /// the workspace log answers it: the last `human.turn` or `human.turn.rejected` lies at or after the
    /// intent's creating turn. An intent with no creating turn in the workspace log is not elsewhere.
    pub fn human_elsewhere(&self, space: &str, intent: &str) -> bool {
        self.intents
            .get(&(space.to_string(), intent.to_string()))
            .and_then(|i| i.created_turn)
            .is_some_and(|from| self.last_human_seq >= from)
    }
}

fn text(ev: &Value, key: &str) -> String {
    ev[key].as_str().unwrap_or("").to_string()
}

fn paths_of(ev: &Value) -> Vec<String> {
    paths_in(ev, "paths")
}

/// The files an event wrote into a space: their hashes and sizes, and the paths it removed.
fn accept_files(st: &mut WorkspaceState, space: &str, ev: &Value) {
    if let Some(h) = ev["hashes"].as_object() {
        let files = st.accepted.entry(space.to_string()).or_default();
        for (path, hash) in h {
            if let Some(h) = hash.as_str() {
                files.insert(path.clone(), h.to_string());
            }
        }
    }
    if let Some(h) = ev["sizes"].as_object() {
        let files = st.accepted_sizes.entry(space.to_string()).or_default();
        for (path, n) in h {
            if let Some(n) = n.as_u64() {
                files.insert(path.clone(), n);
            }
        }
    }
    for gone in paths_in(ev, "removed") {
        if let Some(f) = st.accepted.get_mut(space) {
            f.remove(&gone);
        }
        if let Some(f) = st.accepted_sizes.get_mut(space) {
            f.remove(&gone);
        }
    }
}

fn paths_in(ev: &Value, key: &str) -> Vec<String> {
    ev[key]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// Replay the workspace log into the state of the spaces. It reads the workspace log only.
/// A replay remembered from an earlier command is used when the log still begins with the very bytes
/// it was made from: only the lines after them are checked and replayed (T-15).
pub fn replay_workspace(p: &Project) -> R<WorkspaceState> {
    super::memo::replay_workspace(p)
}

/// The same, with the cached head the state stands at, when the log is sound.
pub(crate) fn replay_workspace_at(p: &Project) -> R<(WorkspaceState, Option<events::CachedHead>)> {
    super::memo::workspace_state_at(p)
}

/// Fold events another append wrote (or a tail read) into a state, as the memo's warm path does: each
/// applied in order, the count moved to `count`, the turns settled with the policy's words.
pub(crate) fn fold_events(
    st: &mut WorkspaceState,
    evs: &[serde_json::Value],
    count: u64,
    words: &crate::words::decide::Words,
) {
    for ev in evs {
        apply(st, ev);
    }
    st.count = count;
    settle_turns(st, words);
}

/// The state of the spaces from a workspace log already loaded, so one read serves several uses.
pub fn replay_log(log: &events::Log) -> WorkspaceState {
    let mut st = WorkspaceState {
        chain_ok: log.chain_ok,
        chain_error: log.chain_error.clone(),
        head_error: log.head_error.clone(),
        count: log.events.len() as u64,
        ..Default::default()
    };
    for ev in &log.events {
        apply(&mut st, ev);
    }
    settle_turns(&mut st, &crate::words::decide::Words::default());
    st
}

/// The same with the policy's words, as the command's own state reads the messages.
pub fn replay_log_words(log: &events::Log, words: &crate::words::decide::Words) -> WorkspaceState {
    let mut st = replay_log(log);
    st.turns_dirty = !st.replay_events.is_empty();
    settle_turns(&mut st, words);
    st
}

/// One event of the workspace log replayed onto the state before it.
pub(crate) fn apply(st: &mut WorkspaceState, ev: &Value) {
    let kind = ev["kind"].as_str().unwrap_or("");
    let space = text(ev, "space");
    let intent = text(ev, "intent");
    fold_extras(st, ev, kind);
    match Name::of(kind) {
        Some(Name::Spaces(kind)) => of_spaces(st, ev, kind, space, intent),
        Some(Name::Past(kind)) => of_the_past(st, ev, kind, space, intent),
        // They lie in the log of an intent, or a quick copy of their own repeats them.
        Some(
            Name::Human(_)
            | Name::Flow(_)
            | Name::Verify(_)
            | Name::Hooks(_)
            | Name::Duties(_)
            | Name::Sync(_)
            | Name::RuleFiles(_)
            | Name::OldRun(_),
        )
        | None => {}
    }
}

/// A line about a space, an intent or a code repository.
fn of_spaces(st: &mut WorkspaceState, ev: &Value, kind: Spaces, space: String, intent: String) {
    match kind {
        Spaces::SpaceCreated => {
            st.spaces.entry(space.clone()).or_default();
            accept_files(st, &space, ev);
        }
        Spaces::SpaceArchived => {
            st.spaces.entry(space).or_default().archived = true;
        }
        Spaces::SpaceUnarchived => {
            st.spaces.entry(space).or_default().archived = false;
        }
        Spaces::IntentCreated => {
            let i = st.intents.entry((space, intent)).or_default();
            if ev["log"] == "workspace" {
                if let Some(t) = ev["turn"].as_u64() {
                    i.created_turn = Some(t);
                }
            }
        }
        Spaces::IntentArchived => {
            st.intents.entry((space, intent)).or_default().archived = true;
        }
        Spaces::IntentUnarchived => {
            st.intents.entry((space, intent)).or_default().archived = false;
        }
        Spaces::EditListed => {
            st.waiting.insert(
                space,
                WaitingChange {
                    change: text(ev, "change"),
                    paths: paths_of(ev),
                    at: text(ev, "at"),
                },
            );
        }
        Spaces::EditAccepted => {
            accept_files(st, &space, ev);
            st.waiting.remove(&space);
        }
        Spaces::EditDropped => {
            st.waiting.remove(&space);
        }
        Spaces::RepoSynced | Spaces::RepoSyncStopped => {
            let stopped = (kind == Spaces::RepoSyncStopped).then(|| text(ev, "why"));
            st.synced.insert(
                (space, intent, text(ev, "repo"), text(ev, "point")),
                SyncSt {
                    from: text(ev, "from"),
                    to: text(ev, "to"),
                    stopped,
                    at: text(ev, "at"),
                },
            );
        }
        Spaces::RepoSyncAllowed => {
            st.sync_allowed.insert(space);
        }
        Spaces::EditPutBack => {
            st.put_back.push((space, text(ev, "path")));
        }
        // Which intent a session works on say the ties and the quick copy of the current one.
        Spaces::ProjectInit | Spaces::SessionSwitched | Spaces::CurrentSet => {}
    }
}

/// A line of an older engine: its rules and its notes on the code still say which files of a space are accepted.
fn of_the_past(st: &mut WorkspaceState, ev: &Value, kind: Past, space: String, intent: String) {
    match kind {
        // A rule's block written or removed by the engine moves its layer file's accepted hash.
        Past::RuleAccepted | Past::RuleRetired => accept_files(st, &space, ev),
        Past::KnowledgeAsked => {
            let n = st.notes.entry((space, text(ev, "repo"))).or_default();
            n.asked = Some(AskedSt {
                intent,
                commit: text(ev, "commit"),
                copy: text(ev, "copy"),
                at: text(ev, "at"),
            });
        }
        Past::KnowledgeRefreshed => {
            let n = st.notes.entry((space, text(ev, "repo"))).or_default();
            n.marked = true;
            n.refreshes += 1;
        }
        Past::KnowledgePut => {
            accept_files(st, &space, ev);
            let n = st.notes.entry((space, text(ev, "repo"))).or_default();
            n.taken = true;
            n.commit = text(ev, "commit");
            n.hash = text(ev, "hash");
            n.at = text(ev, "at");
            n.marked = false;
            n.asked = None;
        }
        Past::ScanRun
        | Past::RuleProposed
        | Past::RuleDeclined
        | Past::CostRecorded
        | Past::FixDesigned
        | Past::PolicyListed
        | Past::PolicyAccepted
        | Past::ChecksInherited
        | Past::LinkChecked => {}
    }
}

/// Whether `state::fold::replay_log_with` can take a mark of a message from this event. The registry's own
/// kinds (a space, an intent, a rule, a knowledge note, a repository sync, a session, the log's own
/// part marks) are passed over by it, unless the event carries a `batch`, which its batch rule reads.
fn marks_turns(kind: &str, ev: &Value) -> bool {
    const PASSED_OVER: [&str; 7] = [
        "space.",
        "intent.",
        "rule.",
        "knowledge.",
        "repo.",
        "session.",
        "log.",
    ];
    ev.get("batch").is_some_and(|b| b.as_u64().is_some())
        || !(kind == "human.turn.rejected"
            || crate::log::kinds::LEAD_KINDS.contains(&kind)
            || PASSED_OVER.iter().any(|p| kind.starts_with(p)))
}

/// Settle `turns` and `marked_first` as `state::fold::replay_log_with` gives them over the workspace log with
/// the policy's words, when events that can mark a message were folded since: the replay runs over those
/// events only, which gives the same marks as over the whole log.
pub fn settle_turns(st: &mut WorkspaceState, words: &crate::words::decide::Words) {
    if !st.turns_dirty {
        return;
    }
    let log = events::Log {
        events: std::mem::take(&mut st.replay_events),
        chain_ok: true,
        chain_error: None,
        head_error: None,
        last_hash: String::new(),
        valid_len: 0,
        file_len: 0,
    };
    let rs = super::fold::replay_log_with(&log, words);
    st.replay_events = log.events;
    st.turns = rs
        .turns
        .into_iter()
        .map(|t| TurnSt {
            seq: t.seq,
            text: t.text,
            at: t.at,
            transcript: t.transcript,
            session: t.session,
            space: t.space,
            intent: t.intent,
            count: t.count,
            mark: t.mark,
            notice: t.notice,
            after_notice: t.after_notice,
            no_id: t.no_id,
            conductor: t.conductor,
            used: t.used,
        })
        .collect();
    st.marked_first = rs.marked_first;
    st.turns_dirty = false;
}

/// What the workspace state keeps beside the spaces: the messages, the used marks, the last human
/// sequence, the first move and the kept decisions.
fn fold_extras(st: &mut WorkspaceState, ev: &Value, kind: &str) {
    let seq = ev["seq"].as_u64().unwrap_or(0);
    let log = ev["log"].as_str().unwrap_or("");
    if kind == "session.switched" || kind == "intent.current.set" {
        if let Some(n) = ev["message"].as_u64() {
            st.used.insert((log.to_string(), n));
        }
    } else if let Some(n) = ev["turn"].as_u64() {
        if !log.is_empty() {
            st.used.insert((log.to_string(), n));
        }
    }
    match kind {
        "human.turn" | "human.turn.rejected" => st.last_human_seq = seq,
        "intent.moved" if st.moved_first.is_none() => st.moved_first = Some(seq),
        _ => {}
    }
    if marks_turns(kind, ev) {
        st.replay_events.push(ev.clone());
        st.turns_dirty = true;
    }
    if let Some(tseq) = super::rows::row_turn(ev) {
        // The message a decision names goes in before the first decision that names it.
        if ev["message"].as_str().is_none() && !st.kept_turns.contains(&tseq) {
            let at = st
                .replay_events
                .partition_point(|e| e["seq"].as_u64().unwrap_or(0) < tseq);
            if let Some(t) = st
                .replay_events
                .get(at)
                .filter(|e| e["kind"] == "human.turn" && e["seq"].as_u64() == Some(tseq))
            {
                let kept = serde_json::json!({
                    "kind": "human.turn",
                    "seq": tseq,
                    "text": text(t, "text"),
                    "intent": text(t, "intent"),
                    "space": text(t, "space"),
                });
                st.decisions.push(kept);
                st.kept_turns.insert(tseq);
            }
        }
        st.decisions.push(ev.clone());
    }
}

/// The count of events in the workspace log, which a human turn stores to tell what came before it
/// (D-52). A workspace with no log yet has a count of zero.
pub fn workspace_count(p: &Project) -> R<u64> {
    Ok(events::load_workspace_log(p)?.events.len() as u64)
}
