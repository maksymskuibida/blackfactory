//! What a sync is asked, and what it says that it did.

use crate::remote::own::Kind;
use crate::remote::shown_name;
use crate::strings::t;
use std::collections::{BTreeMap, BTreeSet};

/// How a sync is asked for.
#[derive(Clone, Debug, Default)]
pub struct Ask {
    /// Go straight to this machine's waiting branch.
    pub waiting: bool,
    /// The remote's commit that the last "no" for a conflict named: the files that this "no" listed are taken as they
    /// stand here, as long as the remote still has the texts it had there.
    pub solved: Option<String>,
    /// The branch that is to carry the state, and the remote that holds it, where somebody named them.
    pub state_branch: Option<String>,
    pub on_remote: Option<String>,
}

/// The words of a command that name a branch, with the space before them.
pub(super) fn words_for_branch(name: &str) -> String {
    t("sync.words.branch", &[("name", &shown_name(name))])
}

/// The same for a remote.
pub(super) fn words_for_remote(name: &str) -> String {
    t("sync.words.remote", &[("name", &shown_name(name))])
}

impl Ask {
    /// The words of a command that asks for the same again.
    pub fn more(&self) -> String {
        let waiting = self.waiting.then(|| t("sync.words.waiting", &[]));
        let branch = self.state_branch.as_deref();
        let remote = self.on_remote.as_deref();
        let words = [
            waiting,
            branch.map(words_for_branch),
            remote.map(words_for_remote),
        ];
        words.into_iter().flatten().collect()
    }
}

/// A log that this machine may not commit, with the command that puts the file back, and how many of its lines no commit
/// here holds: the command throws those away.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    pub path: String,
    pub restore: String,
    /// What the command does first with a text that is only staged, in words.
    pub staged: String,
    pub own: usize,
}

/// What a sync did.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub remote: String,
    pub branch: String,
    /// The commit the branch ends on, short.
    pub commit: String,
    /// No branch was checked out, and the state branch went forward to this commit, short, which was the head, and is
    /// checked out now.
    pub used: Option<String>,
    /// No branch was checked out, and these files stood in the way of what the remote brings, so only the lines of the logs
    /// went.
    pub blocked: Vec<String>,
    /// The state branch was named by this sync.
    pub named: bool,
    /// Why it is that one, in words.
    pub why: String,
    /// The head stood on no branch and had commits that the state branch lacks: the branch that holds them now.
    pub kept_on: Option<String>,
    /// The branches that held the state before and name the new one now, and those that could not be told, each with why.
    pub told: Vec<String>,
    pub untold: Vec<(String, String)>,
    /// The branch of a workspace that was left for the state branch, because the state goes to that one.
    pub moved_from: Option<String>,
    /// The branch that keeps the commits of a workspace from before it went on with the state branch, which shares none with them.
    pub left_behind: Option<String>,
    /// Files that keep a workspace from going on with the state branch, and what is checked out there meanwhile.
    pub in_between: Option<(String, Vec<String>)>,
    /// The command that makes a folder of its own for the records.
    pub beside_command: String,
    /// The state branch of a workspace holds code. The name for one that does not.
    pub on_the_code: Option<String>,
    /// The branches of the remote that a push of this sync went to.
    pub sent_to: BTreeSet<String>,
    /// What went to the remote and what came from it, by kind: files, and for a log its new lines.
    pub went: BTreeMap<Kind, usize>,
    pub came: BTreeMap<Kind, usize>,
    /// The rule files that came.
    pub rules_came: Vec<String>,
    /// The rule files left out because no line accepts their text.
    pub rules_held: Vec<String>,
    /// Those of them that hold an update of the harness, which the next session takes up by itself.
    pub rules_update: Vec<String>,
    /// The held rule file of which the part that needs no verdict went.
    pub rules_part: Option<String>,
    /// The rule files that came with a text no line accepts: it waits as a proposal, and the accepted one is back.
    pub rules_back: Vec<String>,
    /// The rule files whose accepted text went back, because the human closed the change to it with a later word.
    pub rules_closed: Vec<String>,
    /// The logs a machine without the key left out, each with the command that puts it back.
    pub left_out: Vec<LeftOut>,
    /// The factory's own files that git is told to ignore, so that they stay here.
    pub ignored: Vec<String>,
    /// The first push from this machine to this remote.
    pub first_push: bool,
    /// The logs whose lines here went after lines of the remote.
    pub joined: Vec<Joined>,
    /// The waiting branches taken in, each with why it still stands on the remote, if so.
    pub taken: Vec<(String, Option<Kept>)>,
    /// The waiting branches that an earlier sync took in and that this one could delete.
    pub cleared: Vec<String>,
    /// The waiting branches left as they are, each with why.
    pub skipped: Vec<(String, String)>,
    /// The waiting branches a machine without the key found.
    pub known: Vec<String>,
    /// The logs whose last line was never finished and was taken away.
    pub unfinished: Vec<String>,
    /// The copies of the logs that were shortened or written anew, in words.
    pub kept: Vec<String>,
    /// The logs that lack lines which this machine counted: after the sync, or before it when they did not come back.
    pub short: Vec<Short>,
    /// The files that both sides changed and that were taken as they stand here.
    pub solved: Vec<String>,
    /// The branch checked out, or the words for none, when only the lines of the logs went from there to the state branch.
    pub beside: Option<String>,
    /// The other files of the factory that were changed there and differ from the state branch.
    pub stays: Vec<String>,
    /// The commits went to this machine's waiting branch and not to the state branch.
    pub waits: Option<Waits>,
}

/// A log that lacks lines which this machine counted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Short {
    /// Its path in the repository.
    pub log: String,
    pub why: String,
    /// The seal of the last line that was counted.
    pub(super) last: String,
    /// It verifies again, with lines of the remote and without the missing ones.
    pub is_over: bool,
}

impl Short {
    pub fn says(&self) -> String {
        let key = match self.is_over {
            true => "sync.was_short",
            false => "sync.short",
        };
        t(key, &[("log", &self.log), ("why", &self.why)])
    }
}

/// What a join did to one log.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub log: String,
    /// How many lines got a new number.
    pub lines: usize,
    /// The ids that changed: the old one and the new one.
    pub ids: Vec<(String, String)>,
    /// The verifications that count no more, and the final gate that has to be opened again.
    pub verifications: Vec<u64>,
    pub gate: Option<String>,
    /// The sessions of the human's messages, when there are two or more.
    pub sessions: Vec<String>,
}

/// Why a waiting branch that was taken in still stands on the remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The remote did not let this machine delete it.
    Refused,
    /// Its machine sent more to it since.
    Moved,
}

impl Kept {
    pub fn key(self) -> &'static str {
        match self {
            Kept::Refused => "refused",
            Kept::Moved => "moved",
        }
    }
}

/// The waiting branch the commits went to, and git's reason when the state branch did not take them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waits {
    /// What this machine had waiting there from an earlier sync and these commits do not hold: the files, and the commit
    /// that holds them here.
    pub replaced: Vec<String>,
    pub was: String,
    pub branch: String,
    pub why: Option<String>,
}
