//! The names of the lines of the lead's tools, of the state folder, a joined log and the rule files, and what each holds.

/// An entry of the hook table was set: the whole entry, as the table holds it, in `entry`. Workspace log. When it was
/// set on the human's word, `word` holds `quote`, `message`, `log` and `turn`.
/// Numbers: `word.turn`, the message in the log that `word.log` names.
pub const HOOK_ADDED: &str = "hook.added";
/// An entry was taken out or ended: the whole entry in `entry`, its `id` and `why`. Workspace log. With
/// `word`, as above.
/// Numbers: `word.turn`, the message in the log that `word.log` names.
pub const HOOK_REMOVED: &str = "hook.removed";
/// The lead named one more session that sets rules, and took one off again. Workspace log.
pub const SETTER_ADDED: &str = "hook.setter.added";
pub const SETTER_DROPPED: &str = "hook.setter.dropped";
/// A duty was set, dropped, and shown with a record or a piece of evidence. The intent's log.
pub const DUTY_ADDED: &str = "duty.added";
pub const DUTY_DROPPED: &str = "duty.dropped";
pub const DUTY_PROVED: &str = "duty.proved";
/// A job was handed back with `bf job handback`: the lines on its duties as they were written. The intent's log.
pub const HANDED_BACK: &str = "job.handback";
/// A check that ran on a remote machine, as Claude recorded it. The intent's log.
/// With a `content` and the name `security` it is a security pass (`facts::security`): `content`, the repositories that it
/// saw, as `verify.recorded` keeps them. `loose`: those whose files were not the files of their commit. `did`, `by_role`,
/// `by`: who did it and who recorded it. `saw`: one line on what was looked at. `ms`: when, in milliseconds.
/// No numbers.
pub const REMOTE_CHECK: &str = "check.remote";
/// The main session registered a check under a name. The intent's log. `name`, `repo`, `why`, `by`: the session. `argv`:
/// the program and its arguments, word by word. `files`: the hash of each file of the repository that a word names.
/// No numbers: whatever is about a check names the seal that its line had first ([`FIRST_SEAL`]).
pub const CHECK_ADDED: &str = "check.added";
/// The main session took a check off. The intent's log. `name`, `why`, `by`. It is about every
/// line of the name before it that it knew ([`PUT_BEFORE`]).
/// No numbers.
pub const CHECK_DROPPED: &str = "check.dropped";
/// A verifier asked for a check. The intent's log. `name`, `repo`, `argv`, `why`, `by`.
/// Numbers: `n`, the verification its token belongs to.
pub const CHECK_ASKED: &str = "check.asked";
/// The main session declined what a verifier asked for. The intent's log. `name`, `why`, `by`. It
/// answers every wish of the name before it that it knew.
/// No numbers.
pub const CHECK_DECLINED: &str = "check.declined";
/// The human let a file go that is written once, though it was changed or removed. The intent's log. `name`: the name
/// they used. `path`: from the top of the factory's project. `state`: what it is now, as `log::once::state_of` gives it.
/// `was`: what it held, in words. `by`, and `word`: who asked, and the human's message.
/// Numbers: `word.turn`, the message in the log that `word.log` names.
pub const LET_GO: &str = "once.let_go";

// The sealed lines of the state folder, of a joined log and of the rule files. All but `log.joined` go to the workspace
// log.
// A field that holds the number (`seq`) of a line says so here, because a sync that joins two logs moves those
// numbers.
// None of these lines may carry a field named `turn` or `batch`: the replay reads those as the use of a message.

/// It stands where a taking took a line out that had no good seal, so that the others keep their numbers. It says nothing.
/// No numbers.
pub const LINE_TAKEN_OUT: &str = "log.taken_out";
/// The state folder of a machine from before these lines was carried over, once. `hooks`: how many entries.
/// No numbers.
pub const STATE_CARRIED: &str = "state.carried";
/// A sync joined two sides that both hold a message of the human. It stands in the joined log itself, the log of an
/// intent. `sessions`: the sessions of both sides.
/// Numbers: `first` and `last`, the moved lines in the same log.
pub const LOG_JOINED: &str = "log.joined";
/// A sync took in a waiting branch. `branch`: its name. `commit`: the whole hash of the commit it stood at. Workspace
/// log. No number of a line.
pub const WAITING_TAKEN: &str = "waiting.taken";
/// The branch that carries the factory's state, in `branch`, as the sync of a machine with the key found it. The first
/// sync writes it, and the next one after the branch changed. The newest line holds. Workspace log. No number of a line.
pub const STATE_BRANCH: &str = "state.branch";
/// A text of a rule file that is in force. `path`: from the top of the factory's repository. `text`: the whole
/// text, absent when the accepted change deleted the file. `sha256`: the hash of the text, absent with it.
/// `from`: where it comes from, one word: `first` (first sight), `engine` (a text this engine ships), `verdict`
/// or `human`.
/// `message_log`: the log that holds the human's message the text rests on (`space/intent`, or `workspace`), and
/// `message_at`, when it was recorded, with `from` = `verdict` or `human`. `session`: who recorded that word, with
/// `from` = `human`. `changed`: true where a first sight came only at the end of a turn that had changed the file. `link`: where the file led, when it was accepted as a link to another file. `sight`: one name for all lines of a first sight, which has a line without a text for a rule
/// folder and for a file that is not there.
/// Numbers: `message`, that message in the log that `message_log` names, and `judged`, the line `rulefile.judged`
/// in the same log, with `from` = `verdict` only.
///
/// A text that starts with a NUL byte stands for something that is no text: `raw:` and the hash of a file that is no
/// text or too large, or `link:` and where a link leads that leads to no file.
pub const RULEFILE_ACCEPTED: &str = "rulefile.accepted";
/// A change that no verdict covers, kept before the accepted text goes back. `id`: `RP-1` and on. `path`.
/// `old` and `new`: both texts, absent where there is no file. `old_sha256`, `new_sha256`. `session`. `why`: the
/// judge's sentence, when there is one. `left_sha256`: the text that stayed in the file, where that is not `old`.
/// No numbers; the `id` is counted by the engine.
pub const RULEFILE_PROPOSED: &str = "rulefile.proposed";
/// The judge is asked about changes of rule files. `who`: who asked. `pairs`: for each file `path`, `old_sha256`,
/// `new_sha256`, for a proposal its `proposal` id, and `by_hand` (true) for a change that was on the list as one made by
/// hand. `quote`. `token_hash`: the hash of the one-use token.
/// `message_log`: the log that holds the quoted message (`space/intent`, or `workspace`).
/// `message_at`: when the message was recorded.
/// Numbers: `message`, the quoted message in the log that `message_log` names.
pub const RULEFILE_ASKED: &str = "rulefile.asked";
/// The judge's answer, or a refused try. `who`: who answered. `answers`: for each file `path`, `old_sha256`,
/// `new_sha256`, `asked` (true or false), `why` and, for a proposal, its `proposal` id. `refused`: why a try was
/// refused, and then no `answers`.
/// Numbers: `ask`, the line `rulefile.asked` in the same log.
pub const RULEFILE_JUDGED: &str = "rulefile.judged";
/// A word of the human closed entries about rule files. They show in every intent, so the line that closes them
/// lies in the workspace log. `ids`: the entries. `word_log`: the log of the word (`space/intent`).
/// `message_log` and `message_at`: the log of the human's message and when it was recorded.
/// Numbers: `word`, the line `word.recorded` in the log that `word_log` names, and `message`, the human's message in
/// the log that `message_log` names. An id `RP-1` in `ids` follows its
/// proposal when a sync gives that a new one.
pub const RULEFILE_CLOSED: &str = "rulefile.closed";

/// The field of a line that a sync moved: the seal it had first. No number.
pub const FIRST_SEAL: &str = "first_h";
/// The field of a line that a sync moved: the lines from elsewhere that were put before it, as a list of ranges
/// `{"from", "to"}`, both ends included. Numbers: both, in the log the line lies in.
pub const PUT_BEFORE: &str = "put_before";
/// The field of `verify.started` and of `verdict.asked` that holds the SHA-256 of the act's token. No number.
pub const TOKEN_HASH: &str = "token_hash";
/// The field of `intent.archived` that holds how many lines the intent's log had then: the tokens given out up to
/// there are over. The number of a line, in the log of the intent that the line names.
pub const INTENT_LINES: &str = "intent_lines";
