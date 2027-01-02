# Records

Everything Claude writes for an intent is a plain text file in one format. The engine reads it and remembers a few things about it. Nothing else about its shape is fixed.

## The format

One text format serves records, page data and the ledger. It is the format of the page template.

```
# A title
approve: decision

## A section
### A group
- A-1 | promise | One sentence that the human is asked to approve.
  state: open
  more: Detail that sits behind a fold.
- A-2 | note | A plain item that is not asked for approval.
```

- A **title** (`# ...`), then **head lines** (`key: value`), then `## section`, `### group` and **items**.
- An item is `- ID | kind | One sentence.` with indented **parts** below it (`name: text`). Sections, groups, kinds and parts are free. A part the engine does not know is kept as text. Part names are lower case.
- An item is a **promise** when its kind is `promise` or a kind that the head line `approve:` names.
- The part `options:` gives the answers to a question: `options: a) five minutes | b) ten minutes [my pick]`. A `|` stands between two of them, each starts with its letter, and `[my pick]` marks the one that Claude proposes. Options can also stand one on each line below the part. When the page is built, its tool refuses `(my pick)` and words such as `[recommended]` at the end of an option, a `|` right behind `options:` or behind the last option, `a.` for `a)`, and options parted by commas. The part `answer:` says how a question was settled, and `picked:` a contradiction. Without it the question is open, and an article with the buttons of a gate is refused.
- An item of kind `rule` that is no promise is a rule the lead set for this intent. It holds at once and shows on the list for the human. One with a part `from:` is history of an earlier run.
- A promise is known by its **id**, and an id is unique in the intent, across all its records. So a promise may move to another file, and a file may be renamed or split, with no effect.
- The **fingerprint** of a promise is a SHA-256 over its id, kind, sentence and all of its parts except `state`, after trimming and collapsing white space. Reordering items or parts does not change a fingerprint.
- The **promise set** of an intent is every promise in every record. Its hash is a SHA-256 over the sorted pairs of id and fingerprint.
- Some lines would drop words of a promise without a sign, so they count as a line that cannot be parsed: an item that is indented, an item with no id, kind or sentence, a sentence that goes on at the left edge, and a part that an unindented line has cut off from its item. Below `quote:`, `more:`, `code:` and `steps:` a line may look like an item.
- A record that cannot be parsed, or an id used twice, is an input error: the command that needed the records stops and names the file and the line. Nothing else is affected.
- The ledger and the state files are notes and are read softly: a line with no known form stands as it was written, and `- One sentence.` is an item.
- On the page of a final gate a link, a picture or options of the ledger that the page cannot show stand as text. In a record the page tool refuses them.
- Claude never tells the engine that it edited a record. The engine reads the records again when a gate opens, when a verification starts or is recorded, and for the checklist, and sees what changed.

## Where the files are

`<I>` is the intent's folder: `factory/spaces/<space>/intents/<intent>/`. An intent made before spaces, in the default space, lives directly in `factory/`.

| Path | What | Written by |
|---|---|---|
| `<I>/records/` | The intent's records: data files at any depth, with free names | Claude |
| `<I>/ledger.md` | The ledger, in the same format and a shape Claude picks | Claude |
| `<I>/jobs/NAME`, `<I>/handbacks/NAME` | A job for another session, and what came back | Claude, and `bf job handback` its own lines |
| `<I>/states/NAME` | What the session of the job NAME does now, in the form of the ledger | The session of the job |
| `<I>/evidence/` | The copies of the files that `bf duty prove` attached | The engine |
| `<I>/from/` | Decisions, cleanup entries and security passes without a seal, from machines without the key | The engine |
| `<I>/data/` | Page data of each gate (`gate-NAME.md`), the final page data, `ledger.json`, and for a gate with a checked article the manifest of the one that is linked, with those of the round that a message can still be about (`linked-gate-NAME.json`), that of the one the last yes was about (`approved-gate-NAME.json`), and that of each round that is over (`shown-gate-NAME-HASH.json`) | The engine |
| `<I>/log/events.jsonl` | The intent's log | The engine |
| `factory/policy.md` | The project's policy: the advisor's text | `bf init` its title, Claude the rest |
| `factory/slowness.md` | The list of what costs time in the build, when there is one | Claude |
| `factory/policy.toml` | Settings of the engine. A machine with the key reads the accepted text of it | `bf init`, the human |
| `factory/spaces/<space>/rules.md` | The rules of one space, a rule file like the policy. The folder `rules/` beside it belongs to an earlier engine and holds no rule files | Claude, when the human asks |
| `factory/config.toml`, `factory/workspace.toml` | The project's name and the code repositories of a workspace | `bf init`, `bf repo` |
| The state folder | The key when it is in a file, the log head, one-use passes, and quick copies of what the log says: the hook table, the duties, the accepted rules, the session ties | The engine, closed to every session |

The state folder is `<state>/<project id>/`, made with owner-only permissions (0700, the key 0600). `<state>` is `$BF_STATE_HOME`, else `$XDG_STATE_HOME/blackfactory`, else `~/.local/state/blackfactory`. Nobody edits it by hand.

One copy of the records exists however many checkouts the work uses: the engine follows a git worktree to the main checkout. Every command that reads the records prints their folder.

### `factory/config.toml`

```toml
project = "myproject"
project_id = "3f9c1a7e5b2d4c60"   # names the state folder outside the project
main_branch = "main"
```

### `factory/workspace.toml`

Present in a workspace only. One table per code repository:

```toml
[[repo]]
name = "app"            # letters, digits, - and _
path = "../app"         # absolute, or relative to the workspace folder
main_branch = "main"
public = false          # whether strangers can read it; left out when nobody said
```

`bf repo add NAME PATH [--branch B] [--public true|false]` adds a repository, and `bf repo list` shows them. The path is the top of its own git repository, not the workspace itself and not inside `factory/`, `.bf/`, `.claude/` or `.git/`. The branch defaults to the one checked out. A name is at most 64 characters and never starts with a dot. A project folder has exactly one repository, named `code`, at `.`. A session id is letters, digits and dashes, at most 64 characters.

### The policy

`factory/policy.md` holds the advisor's text: what cannot be undone here, how costly a redo may be before a guess must wait, whether a merge may happen while the human is away, and anything else the project needs said. The engine prints it into the checklist and enforces none of it. An edit never makes a command stop. The policy is a rule file: a change that the human asked for is accepted and goes on the list for the human, and one they did not ask for is taken back at the end of the turn and kept as a proposal (see [using.md](using.md), "Changing the rules").

How strict the judge is (`normal` or `strict`) is held by the engine, not by a file. Making it less strict needs the human's word.

## Receipts

Written only by the engine's check runner, sealed with the key in the state folder. A receipt for the final verification carries the name of its check, the intent, the verification and the repository it ran for, and names the line of the log that registered the check. A receipt of `bf duty run` names no verification and counts for none.

| Field | Meaning |
|---|---|
| `id` | `rc-00001` |
| `type` | `run`, `attach`, `fail`, `unreachable` or `support` |
| `check` | The name of the check, or of the duty |
| `check_line` | The seal that the line of the check had first. Sealed. The receipt counts only while that line stands with the same command in the same repository |
| `intent`, `verification`, `repo` | What the receipt belongs to. Sealed, so a receipt cannot be moved to another verification |
| `commit` | For a receipt of a verification: the commit of the checkout that the engine made for it. Sealed, and a receipt without it proves nothing for a verification |
| `gaps` | What that checkout lacked because it was not on the machine. Sealed |
| `duty`, `duty_set`, `checkout`, `duty_branch` | For a receipt of a duty: its name, the line of the log that set it, the checkout it ran in, as a hash of its path, and its branch. Sealed |
| `duty_commit`, `duty_commit_files` | For a receipt of a duty: the commit that checkout stood on, and the hash of the files of that commit. Sealed |
| `ran_by`, `ran_in` | Who ran it for a duty as the guard named the caller, or else the session that the environment named. Sealed |
| `command`, `argv`, `exit` | The command as one text and word by word, and its exit code |
| `content_hash` | The hash of the files the command ran on (the folders of the factory and OS junk left out) |
| `output_hash`, `bytes`, `output_tail` | SHA-256 of the full output, its length, and the last bytes |
| `at`, `seconds`, `folder` | When, how long, and where |
| `program`, `sandbox` | The program that ran the command, and `sandbox-exec` or `none` |
| `seal` | HMAC over the key and the fields above |

A receipt counts only if its seal is valid, its exit code is 0 and its `content_hash` equals the content that is being judged.

**The content hash** is a git tree hash of every file of the folder that is tracked, staged, or untracked and not ignored. It leaves out the factory folders and OS junk (`.DS_Store`, `._*`, `Thumbs.db`). It is taken before and after the command, and no receipt is written if the two differ. Build output must be in `.gitignore`, or it changes the hash. Two hashes that differ only in the harness are compared as the same product for a verification, a final gate and a security pass, as `docs/engine.md` says under `bf verify`. A receipt needs the very same hash.

## The log

One event per line, each with `seq`, `at`, `kind`, `prev` and `h` (an HMAC under the key in the state folder). A line that a sync put after those of another machine also has its first seal (`first_h`), the lines it did not know (`put_before`) and, when its id was taken, the ids it had before (`ids_before`). The first line of an intent's log is `intent.begun` with the version of the event language. A log whose first line is something else, and is not empty, belongs to a run of an earlier engine.

The head of the log (its length and last hash) is kept in the state folder, outside the project. A log that is shorter than the head, or that differs from it at that place, was rolled back and is refused. The last lines that no commit holds have a copy in git's own folder (see `bf log --bring-back` in [engine.md](engine.md)). A line cut short by a killed process is ignored and removed by the next write. `bf doctor` and `bf log --verify` still work on a damaged log.

| Kind | Holds |
|---|---|
| `intent.begun` | `format` |
| `gate.opened` | the gate, its kind, the snapshot (id, fingerprint and text of each promise), the id, section and fingerprint of every other item of the records on its page (`also`), the entries and the open changes its page shows, in `without_text` the edits of the policy whose text it could not show, the hash of the page data, the checks it shows, by the seal each line had first, and for a final gate the content it is about and the ids of the security findings that were open (`findings`) |
| `list.shown` | the open changes, the entries and the lines without a seal that a list printed by the main session, or by a session under another in which the human had typed, showed for the first time (an entry that was redone counts as new, one that has an id which stood for another entry before a sync is written down once for each session, and one that so far only sessions without the human listed is written down again), the session, whether the human had typed in it (`human_typed`), and the promises whose shown change went off the list (their text now, twice). The data form (`--json`) shows nothing, and neither does a list that an agent, any other session under another or a caller the engine cannot tell printed. Only the promises whose shown change went off the list are noted by any of these lists, because that shows nothing and ends older words. An edit of the policy's text counts as shown by `bf next` alone, which prints the text. One whose text is missing never does: it is written down in `without_text`, and only when its id stood for another entry before a sync |
| `check.remote` | a check that ran on a remote machine: its name, `passed` or `failed`, the repository, the minutes and who recorded it. It proves nothing. Under the name `security` and with a `content` it is a security pass (`bf check security`): `passed` for a clean one and `failed` for one with something still open, the repositories with commit and hash of the files (`content`), those with changes that no commit had (`loose`), who did it (`did`), who recorded it (`by_role`, `by`), one line on what was looked at (`saw`) and the time in milliseconds (`ms`). A finding that is set aside is a `decision.added` with the field `security_aside`: its id, who decided, and the human's words when there are any. One that is marked as fixed is a `decision.added` with the field `security_fixed`: its id and who decided |
| `check.added` | a check of the main session: its name, the repository, the command word by word (`argv`), why, who registered it, and the hash of each file of the repository that a word of the command names |
| `check.dropped` | the name of a check that was taken off, why and who. It is about every line of that name before it, but for one of another machine that it did not know |
| `check.asked` | a check that a verifier asked for: the number of its verification, the name, the repository, the command, why and who |
| `check.declined` | the name of a check that was asked for and refused, why and who |
| `page.published` | the name of the page (`gate-NAME` for a gate) and its link, and for an article recorded with `--built` the hash of the data it was built from (`shows`), of the built page (`page_hash`) of the reader's report (`report`) and of its manifest (`manifest`), and the two sentences of its buttons (`press`) |
| `word.recorded` | the human turn and every act it carried: gate approval (with the ids left out), changes approved by id (with their text), a no to the page of a gate with why it is one, changes to take back, entries to keep or to redo, seen, judge mode, absent flag, that the build of an approved design waits (`build_waits`) and the word to build it (`build`). An engine up to 0.1.5 passes over the last two and reads the rest. Beside seen, `leave_open` names the entries that the human could read nowhere. Beside seen and a yes to a final gate the line says instead which entries were closed, as entries to keep. `not_counted` says why the final gate of the word did not count. A yes to a gate whose page was a checked article has the hash of that page (`page_hash`). A yes in a round for which an article was recorded has the hash of the manifest that was kept with it (`manifest`), wherever it was given, and that is empty when it could not be kept |
| `verdict.asked` | who asked, and for each edited promise the id and both fingerprints |
| `verdict.given` | the id, both fingerprints, `fix` or `change`, who gave it, one sentence of why |
| `verdict.refused` | the ask it belongs to and why the judge's answer was refused. It uses the token up |
| `change.filed` | the id, both fingerprints, how to take the change back, what a redo costs |
| `decision.added` | the id, important or note, what, why, how to take it back, what a redo costs, and from the engine that moved old runs the run it set aside (`oldrun`), the files that git does not keep, with their names and places (`outside_git`), or the failed readings that it answers (`reading_cleared`). A note of that engine has in `outside_git` under `settles` the ids of such entries that ask nothing any more |
| `entry.redone` | the entry of the list that was redone and waits for the human again |
| `reminder.given` | the human turn that ended the absence and was answered with the reminder to show the list |
| `policy.noticed` | the hash of the accepted text of the policy, and the text up to 256 KB, when a read saw it differ from the one before. The question about an edit shows a larger text as long as it is the text in force: the page data of a gate then holds it too, and a sync carries it. When it is not in force any more, the question says that the text is missing |
| `cleanup.added`, `cleanup.removed`, `cleanup.stays` | the key. An added entry has its kind, target, who made it and why, the machine that added it and `remote` as its place when the thing lives on the remote. A removed one has who closed it, and why when it had no seal or was of another machine. One that stays has the reason |
| `verify.started` | the number, the asker, the token's hash, the content, the promise set, the judge mode |
| `verify.recorded` | the number, the holder, the content, the promise set, for each promise `pass`, the receipts' state and the sentence, and the lines of the checks whose receipts it counted (`checks`) |
| `numbers.start` | (up to v0.1.5) the old run that moved into this intent, and in `above`, for each of the letters `D`, `P` and `C`, the highest number that an old id has: the engine counts its own ids from above it |
| `oldrun.reading.asked`, `oldrun.reading.recorded` | (up to v0.1.5) the old run that moved into this intent, who asked for a reading of its new files, how many items there were and which, and the hash of the token, or who read, and for each item the verdict, one sentence, the words that keep each unit, and the fingerprints of the texts that were read |
| `verify.abandoned` | the number, why the verification was given up, and who did it |
| `mode.set` | the judge mode |
| `duty.added` | the name, whom it is for, what proves it, whether it is firm, the check it names (an older engine kept the command itself), why, and who set it |
| `duty.dropped` | the name, the whole duty as it was, why, and who took it off |
| `duty.proved` | the name, the copy of the file with its SHA-256, who attached it, the session it was attached in or the job it is for, and the content of the checkouts at that moment |
| `once.let_go` | a receipt or a piece of evidence that was changed or removed after it was written, and that the human let go: its name, its path, the hash of what it is now or `gone`, in `lost` git's id of the text that goes, in `last` the id of the text that the branch held of it last, what it held, who asked, and in `word` the human's message |
| `job.handback` | the job, the lines on its duties as they were written, the firm duties with a reason in place of a proof, the version of the job it answers, and who handed it back |
| `absent.set`, `absent.stay`, `absent.release` | the session, and the human turn that set the absent flag through the hook, kept it on or ended it |
| `absent.refused` | the session, the human turn and why the command of the flag set nothing |
| `human.turn`, `message.used` | the human's message as the hook recorded it, and its use. `by_meaning` says that the session worked on the intent because of words that do not name it. `carried_from` is on a message that tied its session and names what it is about, such as a press, with the number it has in the workspace log. A press that was read in the thread of a page has `from_page_thread`: the id of the comment, its thread, the page, and in seconds when it was written and sent. `link_recorded_later` says that the page of the gate was recorded only after the press. Its `typed_at` is the time of the comment, and `put_before` names the lines above it that are younger |
| `human.turn.rejected` | a message that did not count as the human's, and why. |
| `session.switched` | the session that moved, and the space and intent it left and went to. `by_meaning` holds the log, the number and the quoted words of a message that does not name the intent. A message that is used up stands in `message` |
| `head.accept` | the human turn and quote that took a log as it stands, what was wrong with it, and in `unsealed` what the lines said that the taking took out |
| `scan.run` | the receipt of a `bf scan`, what it looked for and its exit code |
| `log.joined` | the two sessions that both hold messages of the human after a sync joined two logs |
| `rulefile.accepted`, `rulefile.proposed`, `rulefile.closed` | the path of a rule file with its accepted text, or a proposed change with both texts (and from `bf rule propose` the level, the reason, the words of the rule and those of the rule it changes or takes out, `replaces`), or its closing with the texts it leaves out of force (`texts`, each with its hash and, where a rule of an old run stands in it, the hash without the line on its layer) |
| `rulefile.asked`, `rulefile.judged` | who asked the judge about a rule change, with the quote, the hashes and the token's hash, and the answer |
| `waiting.taken` | the name of a waiting branch that a sync took in, and the commit it stood at |
| `log.taken_out` | nothing: it stands where a taking took out a line without a good seal, so that the others keep their numbers |
| `state.branch` | the branch that carries the factory's state, as the sync of a machine with the key found it |
| `state.carried` | that the state folder of an old machine was carried into the log once |

The workspace log, `factory/spaces/log/events.jsonl`, holds the events that belong to no intent, among them these:

| Event | What it holds |
|---|---|
| `project.init` | the name of the project that `bf init` set up, and in `wrote` the policy files that it wrote, each with the hash of its text |
| `space.created`, `space.archived`, `space.unarchived` | the space, and the human's words |
| `intent.created`, `intent.archived`, `intent.unarchived`, `intent.current.set` | the intent and its space, and the human's words |
| `repo.synced`, `repo.sync.allowed` | the repository that `bf repo sync` updated and where its main branch stood before and after, or the human's words that allow it |
| `oldrun.started`, `oldrun.done`, `oldrun.aside` | (up to v0.1.5) the old run, and the intent it moves to or why it is set aside |
| `hook.added` | the id, the whole entry, who set it (`by`, empty when the engine could not tell) and the human's words it rests on (`word`), if any |
| `hook.removed` | the id, the whole entry, why, and the same two fields; an entry that ended by itself has neither |
| `hook.setter.added`, `hook.setter.dropped` | the session that may set rules or no longer may, who said so, and why when a reason was given |

A decision is valid only when the replayed log accepts it. A `word.recorded` approves something only if its turn is a human turn, recorded after the gate's page link, and not used before. It covers a change or an entry only if a line older than the human's message showed it. A line that anyone writes by hand into the log counts for nothing.

## Old runs

A run started on an engine of the earlier flow has a log whose first line is an event other than `intent.begun`. A first line that is no event at all, such as zero bytes or half a line, is damage and says nothing of the flow. The engine never replays such a log and never changes it. The log, the records and the receipts stay where they were, as history.

Up to v0.1.5 the engine could move such a run to a new intent. The records of a moved run still name what they keep of the approved texts at the end of a line, such as `[R-12 3-4]`, `[R-12 field why]` or `[R-12 all]`, and in the parts `pins:`, `from:` and `see:`. The engine reads all of that as plain text of the item, but for an item of kind `rule` with a part `from:`: it is history and is not listed for the human.
