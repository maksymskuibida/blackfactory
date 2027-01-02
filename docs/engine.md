# The engine: `bf`

`bf` is the Black Factory engine, one Rust binary. This page lists every command it serves. The design is in [architecture.md](architecture.md), and the record format, receipts and log are in [records.md](records.md).

## What it is

- Each command is one short process, with no daemon and no background work.
- The engine opens no network connection itself, and its only network traffic is git (`bf repo sync`, `bf sync` and `bf watch --remote`).
- A command you register as a hook can do anything a shell command can, network included.
- It remembers the human's word, the promises and their edits, the final verification, the gates, the list for the human and the cleanup list.
- It limits no edit and no command of yours. It says "no" to its own acts and to input it cannot use.
- The one edit it takes back is a change of a rule file that the human did not ask for.
- A word that is no command is refused with the nearest one, and an option that the command does not take with the ones it takes. Nothing is run then. The three commands of the hooks (`bf guard`, `bf hook` and `bf human-turn`) take any option, because the settings of a project may be of another release.
- A word of the earlier flow (units, checkpoints, reviews and the rest) answers with one sentence that says it is gone.

## Where it keeps files

`<I>` is the intent's folder, `factory/spaces/<space>/intents/<intent>/`. Only the one intent of a project made before spaces lives directly in `factory/`.

| Path | What |
|---|---|
| `<I>/records/`, `<I>/ledger.md` | Your records and your ledger |
| `<I>/data/` | Gate page data and `ledger.json`, written by the engine |
| `<I>/log/events.jsonl` | The intent's sealed, append-only log |
| `<I>/jobs/`, `<I>/handbacks/` | Jobs you write for other sessions, and what comes back |
| `<I>/states/` | What the session of each job does now, in a file named after the job |
| `<I>/receipts/` | Sealed receipts of checks |
| `<I>/from/` | Lines without a seal from machines without the key |
| `factory/spaces/log/events.jsonl` | The workspace log: events that belong to no intent |
| `factory/config.toml`, `factory/workspace.toml` | The project's name, and the code repositories of a workspace |
| `factory/policy.md` | The policy: the advisor's text, which the engine prints and enforces none of |
| `factory/slowness.md` | Your list of what costs time in the build. `bf pulse` prints its open lines |
| `factory/spaces/<space>/rules.md` | The rules of one space, beside its settings. The folder `rules/` there belongs to an earlier engine and holds no rule files |
| `factory/policy.toml` | Settings of the engine. A machine with the key reads the accepted text of it, a reader reads the file. On a machine that came to the project later, a setting that could ask less of the human or let a check do more counts only once the human asked for it. On every machine that holds for the five word lists under `[human]`. `bf doctor` names the settings that do not count |
| `.bf/` | Derived files, among them the guard table. Not in git |

- A command finds `factory/` by walking up, a workspace above wins, and a git worktree of one uses the main checkout.
- A project may keep git's own folder elsewhere (`git init --separate-git-dir`). Git does not record where the main checkout of such a repository is, so the engine never uses the copy in one of its worktrees. It uses a project around the worktree, or in the folder that the git folder lies in, when there is one. With neither it refuses and says why: work in the project folder. `bf init` in such a worktree is refused and writes nothing.
- In a submodule of a project the project around it is used, also when the submodule holds a `factory/` of its own, unless that one is a workspace.
- State is replayed from the log, and locks are taken in one order: intent, repositories, workspace, log.
- A second command waits up to three minutes (`BF_LOCK_WAIT_MS` changes it) and is then refused.

### The key

- The state folder is `<state>/<project id>/`, outside the project, open to its owner only.
- `<state>` is `$BF_STATE_HOME`, else `$XDG_STATE_HOME/blackfactory`, else `~/.local/state/blackfactory`.
- It holds the key that seals the log and receipts, the head of each log, and quick copies of what the log says: the hook table, the session ties, the current intent and the old-run state.
- No file holds the text of a token. The line that opens a verification or an ask holds its hash.
- When it is lost and the key is there, the next command makes it again from the log.
- A log that is shorter than its head, or differs from it, was rolled back and is refused.
- The heads and the accepted rules are quick copies of sealed lines too. The lines are the source.

### The key from the environment

- The variable `BF_PROJECT_KEY` holds the same text as the file `key` of the state folder. A key file wins over the variable, and `bf doctor` says which of the two is in use. It also compares both with the newest sealed line of the workspace log and of the log of the intent in hand, and counts a key in use that did not seal it as a problem. The variable has one name for all projects and may hold the key of another, so where it is not used, beside a key file that fits or on a reader, the row stays `ok` and only says that it does not fit.
- The key is right when it made the seal of a line in a log of the project. With a missing, empty or wrong key the machine is a reader.
- The key is never written to a file and never printed. The engine takes the variable out of every process it starts, so no check, hook command or git sees it.
- A program that reads its own environment does see the variable. That is why builders and conductors get an environment without it.
- The guard has no rule for the variable. The rule file that the installer writes forbids printing, copying or passing on the key.
- `bf init` of a project that exists writes no key file while the variable is set.

### A state folder made again from the log

- A machine with the key whose state folder has no head of the workspace log builds it again, at the start of a session or with the first command that needs it. It makes no network call.
- It checks every seal and compares each log with the history of the remote's state branch in this clone. A log that lost lines is a "no" that names the commit to restore. A line there that the project's key did not seal says nothing against the log. A line is known by the seal it had before any join moved it, so a moved line is still held. The good lines of an older version have to be here in the same order, and other lines may stand between them. The rebuild and `bf doctor` name each such line by its log, commit and number. The log of an intent that was deleted, emptied or covered is looked for in the whole history. When an old version holds a good line that no version holds together with the lines here, and a sync brings nothing more, the human can take the log as it stands with `bf head accept`.
- It cannot know lines and messages that were never pushed, whether a main branch moved while no machine watched, or which notices a session has seen. A lost token means its act is started again.
- Until it works, the machine answers as a reader and each sealed act says why.
- Lines that came with a sync or a pull are taken in by the next command when the line at the head's count still has the head's seal.

### Rule files

- The rule files are the policy, the file `rules.md` of each space, the instruction file of the factory's repository, its rules folder and the paths that the line `rules:` in the head of `factory/policy.md` adds. That line takes none away. They are watched in the main checkout while the state branch is checked out.
- Each has an accepted text, the newest line `rulefile.accepted` of the workspace log. After a sync joined two logs, a moved line that did not know a text the human asked for replaces it only when it rests on a later message. When the human closed a change on one machine with a later word than the one a verdict on another machine rested on, the text from before stays in force, and the sync puts it back. The first sight accepts the files as they stand, with one entry for the human.
- A file that is word for word one of this engine or of an earlier release, at its own path in `.claude/`, is the product's own and stands in no entry for the human. The same holds for a policy file that is as `bf init` wrote it: the command seals the hash of what it wrote, and in a project from before that only `policy.md` with its title alone is known. An update by the installer, from the text of a release to the one of this engine, is accepted without a verdict. Every other text at such a path was changed by hand and is treated like any rule file.
- At the end of a turn a change made during it that no verdict asked for is kept as `rulefile.proposed` and the accepted text is put back. On a reader it is kept without a seal.
- A change found at the start of a turn stays in the file and is not accepted. Only a verdict `asked`, or the human's Keep that names it, accepts it. The message of such a Keep holds the word "keep" or one of the policy's `approval_words`, and none of its `refusal_words`: a redo of something else goes into a message of its own.
- A change that is no text, is larger than 256 KB, goes through a linked folder or turns a file into a link is shown to the human and never accepted.
- The section on the way of building is left out of all of this, but an edit of it goes on the list for the human.
- Sync carries no rule change without a verdict.
- A running session gets one line when a newer accepted text arrives. For the rules of a space only a session that works on an intent of that space gets it.

### A machine without the key

- A machine without the key, such as a fresh clone, is a reader, and its output says that the log is not checked there.
- A session on a reader hears once, at its start, that the human's words are not recorded there and approve nothing.
- It reads, for example with `bf status`, `bf gate show`, `bf decision list` and `bf cleanup list`.
- It can also run `bf decision add`, `bf cleanup add|done|stays`, `bf check security` and `bf verify run`, which needs no token there.
- `bf duty list`, `run` and `prove` and `bf job handback` run there too, and what they show carries no seal.
- Its decisions, cleanup lines and security passes carry no seal and go into `<I>/from/<who>.<machine>.jsonl`, so git can carry them.
- Every machine adds them to the open list and the cleanup list, marked as not sealed, with ids that start with `from-`.
- On the machine with the key, `bf word --keep`, `--seen` or a gate approval covers such a decision.
- A line without a seal never closes a sealed entry, and it closes only what the same session added. A session without an id is another one on each machine.
- A name in `--intent` that neither a folder nor the workspace log knows is refused there too.
- A file of such lines that is damaged is named, and what cannot be read in it is not shown.
- A line that is added to such a file, or to the notes on duties, the notices of waiting sessions and the notes of the guard, begins on a line of its own when a killed process left the last one without its end. So a torn line costs itself alone. `bf duty list` and `bf absent status` say how many they passed over. The guard drops a torn note without a word, and the pass it named runs out by itself.
- A reader's receipt carries no seal and counts for no verification.
- Sealed acts get one "no": `word`, `verdict`, `change`, `decision redone`, `verify start|record|abandon` and `gate open|approve`.
- So do `check security aside` and `check security fixed`, `hooks add|remove|setter`, `duty add|drop`, `judge mode <mode>`, `repo sync`, `head accept` and changes to intents and spaces.
- Any other command that writes the sealed log is refused too.
- `bf guard` denies nothing for a missing table, and no entry of the hook table stops a call there.
- With the key's variable set, right or wrong, `bf guard` still refuses in any folder what poses as the human: a direct call of `bf human-turn`, `bf hook` or `bf guard`, a write to the harness's transcripts and session files, a session that is taken up with words for it, a question box that comes with its answer, and a line too long or too tangled to judge in time.
- Its hooks show the reminders and notices of the table that fit, each marked as not checked here, and run no command and no engine action. `bf hooks list` shows the entries with the same words.
- Its hooks record nothing else, and a rule change there goes back at the end of the turn and waits as a proposal.
- `bf init` there makes no key, and `bf init --new-key` makes a new one when the old key is lost.
- Lines sealed with the old key are then no longer checked, and `bf head accept` takes the log on the human's words.

## Calling it

- `bf --version` prints the version and the commit the program was built from, plus `changed files` when the working tree was not clean at build time, or says that it was built without git.
- `-C DIR` runs the command as from that folder.
- `--space S` and `--intent I` name what one call acts on and move no session.
- Without them, a command acts on the session's intent, and a call with no session id on the workspace's current intent.
- Output that prints data starts with a line that names the space and the intent (`bf gate open` has none).
- `--json` prints data as JSON with the fields `space` and `intent`, and a list comes under `items`.

### Exit codes

- `0` is done, `2` is refused, `1` is an error.
- `bf doctor` and `bf log --verify` exit `2` when they find a problem.
- A refusal of `bf human-turn` exits `1`, because `2` would block the human's prompt.

### A refusal

A refusal has four parts, printed on stderr: `refused:` (what), `because:` (why), `do this:` (numbered steps) and `it worked when:` (how to check). With `--json` it goes to stdout as `{"ok": false, "refused", "because", "do_this", "it_worked_when"}`, and an error as `{"ok": false, "error"}`.

## Who may run a command

- **Human's word** means `--quote` holds words the human typed, in a message of this session that no other decision used.
- **Verifier** and **judge** mean the agent that holds the token the engine issued for that act.
- **Main session** is what the harness asks for, and the engine does not check it.
- **Anyone** means the engine asks for no proof.
- `bf verify start`, `bf verify record`, `bf verdict ask`, `bf verdict give` and `bf space edit accept` need a pass that the guard files for the caller.
- Run all eight from Claude Code, because a plain terminal has no pass and is refused.
- Run them alone on their line, with the token written out. Only `bf verdict ask`, `bf verdict give` and `bf space edit accept` may stand in a longer line and take a here-document or a pipe, but not inside another program or `$(...)`.
- `bf next` and the other lists, and the commands that set rules, duties and cleanup entries learn their caller the same way and run without a pass too. The guard names the caller of each such call that is written out, wherever it stands in the line. It does so behind `env`, `timeout` or `sh -c` too. In a loop it names the caller of `bf hooks`, `bf duty` and `bf rule propose` in every round, and that of an agent that prints a list too. Of any other command it names the caller in the first round. For those three commands it does so also when the id, the level or the text of a refusal is a variable or a pattern: the name then stands for any call of that command. It names nobody for a call that `xargs`, `find -exec` or `cargo run` makes: such a call runs with no known caller, also when an agent makes it.
- `bf verify run`, `bf verify record` and `bf verdict give` work on the intent that their token belongs to, whatever the session is tied to.
- When two callers make the same call at once, a command that needs a pass is refused for both. Run it again, one caller at a time.
- The same holds while another caller has a longer line under way that writes the same call out, such as `sleep 5; bf verify record --token T --file F`. A line in the background counts until its session ends.

## Gates and the human's word

### `bf word`

Records one message of the human, once, with every act it carries. Human's word.

- `--quote W` is required.
- `--gate NAME [--except IDS]` approves a gate as a whole. The yes also keeps and closes the entries under "Open list" on its page, and the answer names each of them. See "What an approval of a gate closes". A message that asks for a change to its page is recorded as a no to it instead, and the command ends with a refusal. See "A yes that comes with a change".
- `--except IDS` beside `--gate` leaves out a rule that is proposed or was changed by hand (`RP-1`, `RC-..`), which is no promise of the page. A proposed rule stays on the list anyway, and one changed by hand stays only with this option. With `--except` for anything else, or with `--redo`, the gate is not approved. `--redo` then records what the human wants redone beside the no.
- `--change IDS` approves open changes.
- `--keep IDS` and `--redo IDS` answer entries of the open list. `--keep` covers an entry that a printed list or a linked page had shown before the message, as it is now, and one that the human's own words name, each by its id written out. A range such as "D-1 to D-4" names only its two ends for that.
- The ids behind an option stand with commas or, behind the only such option, with spaces. Any other word that stands loose in the line is refused, as in `bf word --quote W --absent now`; earlier versions passed over it.
- `--decline IDS` closes a proposed change of a rule file (`RP-1`), so it stays out. Here a "no" beside the id is what the command does: "I do not want RP-1", "decline RP-1", "drop RP-1" and "no to RP-1" are taken, by `--keep` too. "Keep RP-1" and "yes to RP-1" ask for the change, so both options refuse them and name `bf verdict ask --proposal`, which takes the same words. A no counts only when the engine knows the whole message: each part of each sentence is one of the short forms listed in `strings/en/rules.toml`. A reason, a condition, a question, quoted words or anything else beside the no makes it ask again. One pair of quotation marks around the whole message does not count, because the list prints its sentences with them. Everything else is refused with both forms, also a message that does not name the id and a bare Yes or No picked in a question box. Of a proposal that takes a rule out, or whose new text only loses lines, "keep" and "drop" can mean the rule or the proposal, so they are read as neither. One that can no longer be made is also closed by "Keep RP-1".
- `--seen` says the list was seen. It covers the entries that a printed list or a linked page had shown before the message, as they are now. A list of another session counts only when the human had typed there before it. An entry that the human could read nowhere stays open and is named, and when that is all there is, the word is refused and asks for `bf next`. A list says itself whether the human had typed in its session, by the transcript of the machine that printed it, and a message that could not decide anything does not count. The line of an engine up to 0.1.11 does not say it. For `--seen` the messages in the logs then say whether the human had typed there, and a brief that reads as typed counts. `--keep` takes an entry that the words do not name, and `--change` takes a change, by the same rule, but there every list of such an engine counts. When the last list on it did not count, the refusal of `--seen` and of `--change` says why, by a note of this machine in the state folder that decides nothing. An edit of the policy whose text is missing and was never shown stays open, and `bf next` says that the text is missing. A proposed change of a rule file is closed by it only when the message says nothing but that the list was seen, such as "Yes, I saw the list.", beside a redo, a yes to the plan or an answer on other ids. In every other case, and for a picked answer, it stays on the list, and the command says so.
- A message sent with Done from a question page or an article counts as typed, here and for every other command that takes `--quote`, whether it starts a turn or comes in the middle of one, and `bf word` says "sent with Done from a page". It is read by the same rules as a typed one. Only a gate is not approved by it: ask for that in the chat, in a question box or with the button on the gate's own page or on its checked article. Its lines are also read for a no to a gate that was approved before. The short forms that leave the yes are the same as in the chat, see "A later no". A word that waits, stops, refuses or takes back does so in any line, also behind the number of a question or the id of an entry: "2: typed: stop", "Keep D-1 (1: A) | typed: but do not build yet", "I changed my mind". So does a no in a line that names the gate or speaks of all of it. A plain no in a short form speaks only for the question or the entry of its line: "2: typed: no", "2: B | typed: not longer", "D-1: no" and "Redo D-1" leave the yes as it is. In doubt the yes is taken back, which costs one more yes: "2: B, more of that later" does it too. This reading is by words and can miss a phrasing, such as "2: typed: I would sleep on it". The app hands it over as a comment on an artifact: a frame of its own words around the page's text, which stands with `> ` before each line between a BEGIN and an END line with one token. The engine knows it by its structure: the message begins with the app's first line, then come the artifact, the thread and the time, and there is one BEGIN and one END line with the same token, whose block begins with `Questions answered. Picks:` or `Questions answered, part 2 of 3. Picks:`. With any text above the first line it is a typed message that is read whole. Only the block is read. A line outside it that `harness/claude/adapter.toml` does not hold as the app's is shown to the session when the message comes and again by `bf word`: "These lines around the answers are new to the engine. If the human added them, read them before you go on." So a no that is written outside the block answers nothing in it. It takes back a yes to a gate that no command has recorded and that came before it, and for all else it is only shown. The log then holds the answers as the message, without that line and the words of the app, and the whole beside them. A line of the log from an engine that recorded such a message whole is read as its answers alone. A line of the transcript with `origin.kind = human` has to hold it, as for a typed message.
- `--absent` and `--back` set and clear the absent flag, with a message written after the flag was last moved.
- `--loosen-judge` allows the judge to be less strict, with a message written after the mode was last set.
- `--build-later` beside `--gate` says that the yes to a design lets its build wait, for words that the engine does not know. It turns no word of refusal into a yes. `--build NAME` records the human's word to build a design whose build waits. See "A yes that lets the build wait".
- When the message is too old for one of these three options alone, the refusal names the option to leave out, and the rest of the message can be recorded.
- It refuses a word with no act, an unknown gate or id, a change that is not open and an entry that is not on the list.
- It refuses an approval with no effect: a page not linked, a gate already approved or a final gate whose conditions do not hold.
- It refuses words that are not a fresh message of the human written after what it answers.
- `--decline`, and `--keep` of a proposed rule or of a rule file changed by hand, refuse an older message when a newer one names that id or file and does not say the same, and show the newer one. It is the check of `bf verdict ask --proposal`, and `bf verdict ask --rule` makes it for a file that stands on the list as changed by hand when the judge is asked, and again when the verdict is given. With `--proposal` it does so too when a change by hand on the list brought the text of the proposal and the quoted words, or the question that they answer, name that change or its file, also when they name the proposal beside it, and also after the human took the change out of the file. Words that name neither the change nor its file are held only against what is said of the proposal or of the change by its id.
- It refuses a yes to a gate or a change when the message names another open intent. The steps give a question box with both. "Approved for shop.", "the intent shop" and "shop's gate" name it for sure. "The shop page looks good, approved." only holds the word, and counts for neither. A name that stands there for sure counts whatever waits in that intent. When the message names both for sure, it counts only while something waits there. A word alone counts only while something waits there or its records do not read, and not when the message names this intent for sure. A word that is also the name or the kind of the gate in hand counts for nothing. A no is held to the same before it is recorded for the page, so "No, the look of shop is not approved." leaves no mark on another intent. An answer in a question box is read without its question when it names an intent itself. A press is not held to this.
- `--seen` leaves every rule open that another message of the human named since the list showed it, whatever that message says, and names those rules. What counts as a name, and what the option does not check, stands under "Known limits".
- What `bf word` approves, keeps, closes or loosens is held against every newer message of the session. See "A later no" below. `--redo`, `--absent` and `--back` look for none.
- It prints the words it took, the whole message, and a caution when the message also holds a word that points the other way. `bf gate show` prints them for an approved gate.

**What a word approves.** One rule, for approving a gate or a change, for `--keep`, for `--seen` and for `--loosen-judge`. The engine reads the whole message, not only the quoted part.

- A message with several lines that answers ids one by one is read as "A message with a line for each answer" below says. All else is held to the rules here.
- A message with none of the policy's `refusal_words` (such as "not", "redo", "wait", "later", "unclear", "change it") approves what the command names.
- A plain refusal of the approval approves nothing either, though it holds none of these words: "I approve nothing.", "Neither gate is approved.", "I take back my yes.", "We decline to approve this.", "I will approve it tomorrow." The phrases stand under `flowcmd.word.refuses` in `strings/en/flowcmd_word.toml` and are tied to the approval, so "Nothing to add. Approved." and "Approved. I decline the coffee." stay a yes. They do not count in a message with a sentence that holds a word of approval and nothing against it, such as "Approved.", but for the ones that take the approval back: "I withdraw my approval." and "I take it back." A sentence such as "Denied." or "I decline." counts unless an approval stands behind it, also with a lead-in: "Approved. Sorry, I take it back."
- One reading says whether a whole message gives leave (`words/leave.rs`). A message that refuses in any known short form approves, makes, closes, redoes and sets nothing, in every command: "No.", "n", "I disagree.", "Not ready.", "OK, no.", "Yes, but not now.", "Nej tak", "не треба", "lieber nicht". The lists stand under `decisions.leave` and `security.words` in `strings/en`, and `flowcmd.word.no_whole`. A phrase of them counts only where it is a whole part of a message that says nothing else, so "без проблем" and "не проти" stay a yes.
- A complaint such as "Bad idea." or "Too expensive." refuses an approval and the archiving of an intent. For a redo or a rule it counts as an order, because it can be the reason.
- "No, keep it." is a yes to keeping and to nothing else: it redoes, closes, makes and sets nothing. "Don't redo it." redoes nothing.
- The policy's `harmless_phrases` (such as "no problem" and "no changes needed") are taken out of the message first.
- At a gate such a word approves nothing. Without a gate, a message with such a word approves only through a command that says what is left out: `--redo`, with every id that stands beside such a word. It must also hold one of the policy's `approval_words`, whatever the command approves. For `--seen` without a gate, words such as "I have seen the list" count as that, and so does "keep" for `--keep` while no gate of the intent is open. Neither word counts for what `--change` or `--loosen-judge` agrees to. The approval then covers the rest.
- `--change` and `--keep` approve, so they leave nothing out, and an id they name must not stand beside such a word. In a message with a line for each answer such an id is left out by itself, see below. "Change" alone is no word of refusal, but "change it" and "needs changes" are. Where a project has "change" in its own list, the word is no refusal beside an id they name, or in a message that also holds a word of approval.
- Ids that the message names limit what it approves to those ids. "D-1 is fine" does not close the rest of the list with `--seen`, unless other words of the message say that the list was seen.
- Beside `--gate`, `--loosen-judge` or `--absent`, `--seen` is held to the whole list, the proposed rules that it leaves open included: "OK. Drop RP-1." with `--seen --decline RP-1` is refused while RP-2 stands there too.
- With `--redo` beside something that is approved, the message must hold a word of approval, also when it holds no word of refusal. "N-2 is hard to read." approves nothing.
- When every id that the message names is agreed to with `--keep` or `--change`, a gate beside it needs a yes of its own: a word of approval or the name of the gate in a part of the sentence that names no id, or both of them together, as in "Approve the plan and keep D-1."
- For a gate and for `--loosen-judge` a word of refusal counts whatever it is about, also in the answer to a proposed rule: "OK. I do not want RP-1." with `--gate` alone or with `--decline RP-1` approves nothing. With `--decline RP-1` the answer to the rule is recorded all the same, and the refusal says so.
- `--except RP-1` leaves the rule out. So while the rule waits, "OK. I do not want RP-1." with `--gate NAME --except RP-1` approves the gate and does not answer the rule.
- `--absent` alone, or beside `--redo` alone, looks for no word of refusal: "Not yet." sets the flag. Beside an option that approves or closes something, `--decline` and `--keep` too, a message that is refused for such a word does not set the flag either.
- An entry about a rule file is named by its id, by the path of the file or by the last part of the path. The last part counts only where no other rule file has it.
- Words that name only some items of a page, as in "N-2 is fine", do not approve its gate, whether the item is a promise or not.
- Everything else is refused. The refusal says why and asks for the approval in a message of its own, or for the command that names what is left out.
- The engine reads no further into a sentence. The lists stand under `[human]` in `factory/policy.toml` and are the project's to edit. A list that equals an older default was never edited, so it is read as the default of today.
- The engine's own word lists are the floor on every machine, also on the one the project was started on and before a first policy text is accepted. A change that makes a yes harder counts at once: a word added to `refusal_words`, or one taken out of `approval_words`, `harmless_phrases`, `removal_words` or `taking_words`. A change that makes a yes easier counts only once the human asked for it: a word taken out of `refusal_words`, or one added to any of the other four. A first sight of the file asks for nothing. An asked change makes count only the words it takes out or adds itself: words that stood so before it stay held, also when it touches the same line. To have such a word count, the list is put back and accepted, and then the change is asked for. A no that stands beside one of the engine's words of approval takes back an older yes also when the project took that word out of its list. In the same way a message that takes a second rule off with one of the engine's `removal_words` is still read as doing so. One of those four with none of the engine's words in it leaves the engine's list in force until then. `bf doctor` names the lists that do not count as written.

**A message with a line for each answer.** For `--keep` and `--change`, also with `--redo` and `--seen` beside them, a message of several lines that names an id of the command is read line by line. A gate, `--loosen-judge` and `--absent` are held to the whole message, and so are a picked answer and a command that names a proposed rule. `--decline` has a reading of its own.

- An answer starts at a line with an id that exists, or with an id or a number of its own, such as "Q-3", "3:", "3)" or "Question 3:". It goes on up to the next such line.
- A word of refusal or of putting off counts for the ids of its answer. "D-1: keep it", "D-2: not now", "3: B, more of that later" on three lines keeps D-1 and leaves D-2 as it was.
- What is left stays as it was, the rest of the command is recorded, and the answer names what was left with the word that was read as a no. That word can stand in another line that counts for the id. `--json` holds it as `left`. When nothing of the command is left to record, it is refused.
- With `--seen` beside `--keep`, an open entry that a line says no to stays open, also when the command does not name it.
- `--seen` alone is read so when a line names an open entry: an entry with a no stays open, and the rest is closed. The message must say yes to one entry or say that the list was seen. The entries that it names limit it, as above: when it answers some of them and does not say that the list was seen, it closes none.
- "No idea, you decide" is no refusal: in the line of an entry, words of not knowing do not count when a part of the same line leaves the decision to the session, such as "you decide", "your call" or "up to you". That part has to end with these words, the ids of the line all stand before the answer, and the line holds no condition and no time: "your call sounds risky" and "you decide, but only after Friday" leave the entry open. The entry is recorded with what the command says, the answer says that the human left the decision, and `--json` holds the entry as `handed`. Any other no in the line still counts, and not knowing alone leaves the entry open. This holds for entries of the list only, not for a gate, a rule file, a change of a promise, the judge or the absent flag.
- "The rest is up to you" as the last line does the same for the entries that no line answers. "Up to you" without words for the rest covers none.
- In a line with several ids, a no in a part that names some of them is about those: "D-1 to D-3: yes, but not D-2". One that names none of them is about all ids of the line.
- "Except" and words like it leave out the id behind them.
- A range such as "D-1 to D-3", "D-1..D-3" or "D-1 to 3" names each entry in it, also in a message of one line. A range of rules names only its ends.
- "D-2: same as 3" and "D-2: ditto" are a no when the other line is one. Lines of ids alone above or below a no belong to it.
- "5: no" is a no to D-5 when the command names D-5, no line is about D-5 alone, no other number of the message shows that they count other points, and the answer is short.
- An answer of nothing but "skip it", "neither", "leave open" or another phrase under `flowcmd.word.lines.short_no` is a no too, though it holds no word of refusal.
- Numbered lines below an answer that ends with a colon, or further in than it, belong to that answer. A line that names an id only in its middle starts no answer, unless the command answers that id.
- "Not now:" above lines of ids alone is the answer to each of them.
- A sign such as "✗" or an empty box "[ ]" is a no, and so is an answer that ends with a question.
- A line above the first answer counts for all of them only when it asks to wait ("Hold on.", "Read this first."), or when it says no to all of them, to the list or to the answers. "I could not open the page on my phone." says nothing of them, and "Questions answered. Picks:" is no refusal. "No to D-2" there is about D-2.
- After the answers, a no in a paragraph or a last line of its own counts for all of them, and so does one beside words on all of it such as "all of these", "none of it", "the rest" and "the list". "Actually, leave all of these for later" records nothing.
- A numbered line about something else keeps its no to itself when it answers a question ("3: B, more of it later", "3: no") or names its subject near the start ("3. The lamp does not work"). "4. Not yet though." and "3. On second thought, hold on." do neither, so they count for all.
- When an answer is recorded and the message has lines that were counted for no entry, the output prints them word for word under this sentence: "These lines were not counted for any entry. If one of them takes an answer back or asks to wait, undo it now and ask." `--json` holds them as `uncounted`. The session stops and asks only if one of these lines takes an answer back, limits it or asks to wait. If none does, it goes on without a question. An answer to an entry is taken back with `bf word --redo ID` and a new message of the human, because a message is recorded once. No command takes back the approval of a change: the old text is put back.
- Such a message may end with a question. The line in the log holds the whole quote, and beside it as `judged` the words before the question. An engine from before this field does not count that line, so there the entries stay open.
- Where the whole message counts, it is judged as a message of one line is.
- With `--redo` beside `--keep`, the other lines need no word of approval, because each has its own answer. With `--change` beside a redo the message needs one.
- The words stand under `flowcmd.word.lines` in `strings/en/flowcmd_word.toml`.

**A yes that comes with a change.** At every gate, a message that approves and also asks for a change to what the page shows approves nothing. "Yes, but rename the button.", "It is fine once you change the title.", "Yes, except N-7." and "Yes, but redo N-1." are each a no to the whole page.

- `bf word --gate` and `bf gate approve` record the message as a no to the gate, with what it says of the list, and refuse. The refusal names the words that were read as a change.
- So is a yes that a word of refusal holds back ("Yes, but not the footer.") and one that stands in a message of nothing but questions ("Yes, could you change the title?"). The refusal says that a new yes is needed. The message is read for a no before the ids of the command are looked at, so a wrong id loses no no. A word of refusal about a rule is no no to the page.
- A message is judged gate by gate. A sentence that is a plain yes, no, not yet or change of another gate of the intent says nothing of this one, whatever that gate waits for. "I approve the gate plan. The gate look is not approved." approves plan, and the same command records the no to look. When the command names look, it is refused, nothing is recorded, and it says to run the command for plan, because one message is recorded once.
  - Only short known forms are taken so, such as "The gate look is not approved.", "Not yet for the gate look.", "The gate look has to wait." and "Rename the button on the gate look." Their words stand under `flowcmd.word.by_gate` in `strings/en/flowcmd_word.toml`. A sentence with any other word, such as "Not without the gate look.", is read as one on the gate in hand.
  - Beside it the yes to this gate has to be plain too: "I approve the gate plan." or "Approved." The command may take nothing else from the message, such as `--keep`.
  - Only a plain no is recorded for the other gate, not a change that the message asks for there.
  - A plain no to the gate in hand is recorded there too: "Not the gate plan. The gate look is not approved.", or "Neither is this." behind the no to look.
  - "No. The gate look is not approved." is no no to plan. Nothing is recorded, and an older yes to plan still counts. A bare "No" goes with a plain no to another gate behind it, and a bare "Yes" with a yes. Before a change or a wait, as in "No. The gate look has to wait.", the "No" counts for this gate.
  - A message that says yes to two gates approves the one that the command names. The other needs a message of its own.
- The message is used up, so no other quote from it approves anything.
- A yes to that gate, or to a change of a promise on its page, counts only when it was written after the no. An older yes is refused.
- The record says why it is a no: the message asked for a change, held the yes back or asked a question. The page of the gate says so at every opening until a yes.
- A yes to a final gate that was recorded and does not count, for example because the files changed after the page was made, is told the same way: the next page says in one line why it does not count and that it needs a new yes.
- The gate then waits for the change and not for the human: `bf gate list`, the checklist and `bf waiting` show it so. After the change, open it again and ask for a new yes.
- A later plain yes to the same page counts, such as "Approve it as it is."
- `--except` or `--redo` with an id that the message does not name is refused, and nothing is recorded.
- What counts as a change is a short table of words under `flowcmd.word.asks` in `strings/en/flowcmd_word.toml`. It has verbs that order a change where an order can stand ("please remove ..", "once you rename .."), everyday verbs such as "put" that do so only beside a part of a page such as "title", and phrases such as "should be", "without the", "if the" and "too long". A part of the message that says "as planned", or that is about something on no page such as the docs, the tests or a rule, asks for none.
- A plain yes comes first: what the table does not know, it passes over. See "Known limits".
- A log of an earlier engine can hold a yes that left a promise out. It counts as it did then.

**A yes that lets the build wait.** "Approved, build later.", "Yes, but don't build yet." and "The design is fine, wait with the build." approve the design in full, as any yes does: the round, the article and the promises are kept and closed. Beside it stands one mark: the build of this design waits for the human's word.

- The words that put the build off are taken out of the message. It is a yes only when every other word is one of a plain yes, the name of the gate or that of the intent: "Do not build yet, I want to read it before I approve." and "Yes, I am reading it, don't build yet." are none. A bare "OK", "Fine", "Good" or "Sure" beside such words is none either, because it can agree to leave it all. A part that puts the build off counts as such only when all its words stand in the short lists under `flowcmd.word.build_later` in `strings/en/flowcmd_word.toml`, and one of them speaks of the build. "Later", "Not now" and "Wait" alone do not, so they stay a no beside a yes. "Do not build the export yet" speaks of a part, and "wait with the build until the button is blue" sets a condition, so both are no such words.
- It holds for a gate of kind `design` alone, and every message that puts the build off beside anything else is recorded as a no and asked about.
- Where a yes to a design is refused for words on the time, the refusal names the way on: a question box with the answers Approve, Approve and build later, and Reject.
- `--build-later` puts the mark there when the session reads it from words that the engine does not know, such as another language. A word of refusal that the engine knows still refuses.
- A newer message that says nothing but that the build is to wait takes no yes back that was not recorded yet. The yes is recorded with the mark. On a design that is approved already, `--gate NAME` with such a message puts the mark there.
- `bf next`, `bf status` and `bf waiting` say it in one sentence. While the design approved last waits, they name no missing verification, no way of building and no watch, and `bf intent list` calls the intent "design approved". `bf status --json` names the designs in `build_waits`.
- The engine refuses no command because a build waits. The mark says what the human wants, and the session keeps to it.
- `bf word --quote ".." --build NAME` takes the mark away, on the human's words from after the mark, typed, picked in a question box or sent with Done. Older words, a message that says no or puts the build off, and one that a newer message takes back are refused. The page of the approved design stays open for its two yeses: a press of Approve says to build, one of Approve, build later puts the mark there, from the thread of the page too, and `--gate NAME` records either. The newer answer holds, whichever is recorded first.
- A new opening of the gate has no mark, and neither has a design once a final gate over its work is approved. A Reject after the approval records nothing, so the mark stays until the gate is opened again.
- The mark is the act `build_waits` in the line of the word, and the word to build is the act `build`. An engine up to 0.1.5 passes over both and takes the word as the approval alone, so on such a machine nothing says that the build waits.

**A later no.** An older yes counts for nothing once a newer message of the same session refuses, puts off or asks for a change: "No.", "Wait, not yet.", "Please rename the button." "Thanks!" and "When will it be ready?" take nothing back. A short no to one question, entry or promise speaks for that one only: "2: no" leaves a yes to a gate as it is.

- The check runs when `bf word --gate` or `bf gate approve` uses the yes. The refusal quotes the newer message, of a message with several lines first the line that took the yes back, and says what the human can type.
- The newer message is recorded as a no to the gate, so the next page says that it is not approved yet. One that is used up already is not recorded again, and the older yes is refused all the same.
- It is read with the words that judge a yes to a gate. What it says of a proposed rule does not count, and neither does what it says of another gate, read gate by gate as above. A part that names another waiting gate as a gate, between two commas, does not count either: "Thanks, the gate look is not approved." A no that goes on from it to this gate, such as "Neither is this." or "Same here.", counts. "Wait. I have to see the look gate first." counts, because its "Wait" stands in a part of its own. "Not yet, I want to have a look." counts, also when a gate is named look. A question counts only when it asks for a change or puts off, as in "Can you wait until Monday?" A message that is nothing but one of the noes under `flowcmd.word.no_whole`, such as "Pause." or "Forget it.", counts too. A picked answer counts only where a yes picked for the same question could approve the gate, and the refusal quotes it with its question. A "No" to "Shall I tidy the readme too?" takes nothing back.
- For a yes to a gate, a no to one question, entry or promise takes nothing back where its whole line is a known short form, typed in the chat or sent with Done: "2: no", "2: B, A week, not longer", "D-1: no", "Redo D-1", "N-1: no", "Do not build N-1", "2: change the button to blue". When the change is made, the content decides whether the gate needs a new yes.
  - This is all that may stand in a short form, as `flowcmd.word.sent` in `strings/en/flowcmd_word.toml` lists it:
    - First the number of one or more questions with a colon, a dash or a pick behind it, such as "2:", "Question 2:", "1, 2:" or "2 B", or one or more ids of entries and promises that exist. Beside an id can stand "keep", "redo", "drop", "please", "no", "not", "to" and "and".
    - Behind a number, a pick: one capital letter, and then its label. A typed label has at most six words, starts with no word such as "I", "we" or "this", and holds no word of refusal, of change or of order in time such as "first" or "only".
    - Then one answer: "no", "nope", "nein", "non", "yes", "ok", "fine", "keep", "redo", "please redo", "no thanks", "not that one", "not this one", "not longer", "not shorter" or "no more than that". Another answer needs an id of its own before it: "D-1: fine, N-1: no". Behind a typed label only "not longer", "not shorter" and "no more than that" leave a yes standing: "2: B, A week, not longer" does, and "2: B, go ahead: no" takes it back.
    - Or "do not build", also with "don't" and "please", and one id. "Do not merge N-1" is none.
    - Or a change: "change .. to", "rename .. to", "replace .. with" or "replace .. by". What changes is an id, or "the" and one name of a part of a page from `flowcmd.word.asks.parts`, such as "the button". What it becomes has at most three words, and none that refuses, puts off or names a time. "Change my answer to negative" is none.
    - Only where Done sent it, one free word behind a no: "2: typed: no, blue". A time is none.
  - A line with a word that waits, stops or takes back, that names the gate, a plan, a page or a design, or that speaks of more than its one thing is no short form, whatever else stands in it: "2: no, not today", "Do not build N-1 yet", "2: no to the rest", "Redo D-1 first, then we go." A second sentence and a question are none either.
  - In the chat every line has to be a short form. With any other text beside them, such as "Same for the gate." or only "Thanks!", the message is read as a whole, and a no in it takes the yes back.
  - What Done sent is read line by line, because each line there is an answer to its own question. The label of a pick is the page's text, so a "no" in a label counts for nothing, but a word that waits or stops does. The lines of an article start with the id of the question (`Q-3: B, ten minutes`) and are read more strictly than those with a number: any "no" in one takes the yes back, also one to that question alone or in the label. A line that is no short form takes the yes back when what the human typed in it holds a word of refusal, ends in "first" or asks for a change in any other form than those above, or when it says "same" or "too" of the gate beside a no in another line.
  - The text of Done can also come without the frame of the app, pasted or handed over: "Questions answered. Picks:" and the answers below it. When every line below is an answer, it is read line by line in the same way. With any other text beside them it is read as a whole, without the lines that are the page's own.
  - Several picks of one question are several lines with its number, "2: A, The edit history" and "2: C, The names", and each is read as one answer.
  - Known limits: the engine does not check that a question with that number was asked, or that the words behind a pick are its label. So "2: no" leaves the yes also where nobody asked a question 2, and "2: B, Better with less, not longer" is taken as a pick with its label. In doubt the yes is taken back: "I do not like D-1.", "2. No.", which can be a point of a list, and "D-9: no" where nothing has that id. The human then has to say yes again.
- The same check runs for `--change`, `--keep`, `--seen` and `--loosen-judge`. It leaves no line in the log there. A newer message that names only something else is passed over: "Redo D-2." takes no yes to D-1 back, but it takes back "I saw the list", because D-2 stands on that list. Once `--redo D-2` is recorded from a message that says nothing else, such as "Please redo D-2.", it takes "I saw the list" back no more: `--seen` closes the rest, and D-2 stays open. An answer to a proposed rule has a reading of its own.
- Once the gate is approved, no later message takes the approval away. After a yes that was recorded and did not count, `bf gate open` records such a message, so the next page names the no and not the older reason.

**What an approval of a gate closes.** A yes closes only what the page of the gate showed, as it stood there. The note under "Open list" says it on the page before the yes. This holds for all three kinds, `design`, `look` and `final`:

| On the page | What a yes does with it |
|---|---|
| A promise | Its text on the page is approved, and an open change (`chg-..`) to that text is closed |
| An open change of a promise that this page does not hold, as with `--file` | Stays open |
| A promise that is gone | Closed, where the page says that it is gone and shows the words that it had. The gate's own page does, and so does a checked article, because the page tool asks for its entry in a point. Else it is refused, see below |
| An important decision (`D-1`), also one without a seal, and a verification that was given up | Closed, as with Keep |
| An edit of the policy (`P-1`), such as one of the way of building | Closed, as with Keep |
| An edit of the policy whose text the page cannot show | Stays open. The log holds only the hash of a text above 256 KB, and that text is no longer in force. The page and the answer both say so. `Keep P-1`, recorded with `bf word`, closes it. "I have seen the list" closes it only when `bf next` had shown the text while it was in force |
| The rule files that were taken as they stand (`RF-..`), an accepted change of the settings (`RA-..`), a rule of this intent | Closed, as with Keep |
| A rule file changed by hand (`RC-..`) | The question is closed and nothing is accepted: the change is not in force. The page and the answer both say so and name the way: the human types `Keep RC-..`, recorded with `bf word --quote ".." --keep RC-..`, also after the yes |
| A proposed rule (`RP-1`), also one that can no longer be made | Stays open |
| An entry that waits for a redo | Stays open |
| A note | Asks nothing, so nothing is closed |

- A yes covers a removal only from the page that it was given on: a press from the page that was pressed, typed words from the page that was linked last before them. A page from before the removal says nothing of it, so the removal stays open.
- The yes is refused, and nothing is recorded, when a promise was gone as the gate was opened and that page did not show it with its words: an article of an older page tool, a gate that an engine before 0.1.8 opened, a gate that was shown in the chat, or a promise whose approved words the log does not hold. Then the human types words on it, such as "Approved, N-2 can go.", and the command names it with `--change N-2`. Typed words cover a removal only when they are nothing but a yes, such as "Approved." or "Yes, approved, thanks!", also with "build later". Words that say more, such as "Approved, but keep the printing.", can be about what is gone, so they always need the option. A picked yes is read with its question: "Yes" under "Approve the gate plan, and keep the printing?" is refused when the promise "It prints on one sheet." is gone, and the refusal gives a question that works. That holds only where a part of the question plainly keeps this very promise: a word such as "keep" or "stays" beside its id or words of it, and nothing else that tells something. A question with an "or", a part that says no, and one that only tells something, such as "which keeps orders on one page", are a doubt. In doubt the yes covers the removal. The words stand under `flowcmd.word.removed_asked` in `strings/en/flowcmd_word.toml`.
- After every yes to a gate the answer names each promise that the yes lets go, with the sentence that it had, and says how it comes back. `--json` holds them as `gone`.
- Approve, build later covers a removal as Approve does. Reject covers none.
- An entry that was filed or redone after the page was made stays open.
- What differs between the kinds is the gate itself. A yes to a `design` gate also lets a final gate open. A yes to a `final` gate counts only under the conditions below, and it closes the entries of its page also when the gate does not count.
- `bf word` and `bf gate approve` name each entry that the approval closed, with its id and the first line of it, and `--json` holds them as `closed`. What the command names itself with `--keep` or `--change` is not told twice. When nothing else was closed, the answer says nothing of it.
- With `--seen`, beside a gate or alone, the entries that the list had shown are closed and named the same way. So they are when the yes beside it is refused for a change and `--seen` still counts: the refusal names them.

**What an approval of the final gate covers.** Exactly the files and the promises that its page showed. The engine reads both again when the word is recorded, in the checkout the gate was opened from. When that checkout is gone or not clean, the one the command runs in stands for it, if it is clean and holds the same files.

The word is recorded and the gate does not count as approved when:

- the files or the promises are not the ones the page showed, or they cannot be compared,
- the checkout is not clean and no other stands for it, also when its files are the ones the page showed: what is approved has to stand in a commit,
- a verification that started after the page was made is under way, failed, or was about something else,
- the word was written while the human waited for a redo, or it is one of an earlier engine that left something out,
- the human was shown another text of a promise after the page, or an entry of the page was redone since,
- a sync brought lines of another machine that the page or the word did not know.

The word still covers the rest of what the page showed, and the answer and `bf status` say why the gate does not count and what to do. After a gate that counts, a later change of files or promises takes nothing back. When an intent counts as finished stands under `bf cleanup`.

### `bf gate`

- `bf gate open NAME --kind design|look|final [--file PATH] [--dir NAME=PATH]` keeps a snapshot of the promises and writes the page data. Main session.
- The page tool guards against accidents and careless pages: whoever writes a page's own code can always send a message from it, so the writer of a page is trusted as the session itself is, and what stays a fault is data (records, options, notes, ids, titles) that changes what a press sends.
- The page of every gate has the buttons Approve and Reject. That of a design has Approve, build later between them, and beside each yes stands what it starts. The third one is left out when the session's own line `string.yesStartsDesign` says that nothing is built after a yes. `bf gate open` writes the sentence of each into the log and into the page data (`press`, for the third as `build_later: true`): "I approve the design gate plan of shop, round 2, content 01234567." The last word is the start of the hash of the page data.
  - The first press on the page says in a few sentences what it does, and a second press sends. Approve names the gate, the intent, the round, the number of promises and how many questions of the page have no answer. Reject takes a note, which may stay empty, and the notes that the reader wrote on the points of the page.
  - Each of these notes is one line, `Note: reminders (A visit is not forgotten) | typed: too late`, with its line ends folded, so none can begin a line. What one comment does not hold goes on in the next, and each part is the whole sentence with `Note: part 1 of 2` below it. So every part is a no to that gate, and nothing in it can be taken for another act.
  - The page of a design or a look gate takes no answer to a question. An open one stands there with its options and a sentence that says so. An article with the buttons is refused while a question or a contradiction in a record is open. In page data that an engine up to v0.1.5 wrote for a moved run, a contradiction before the open list stands with its proposal, which a yes takes.
  - An entry of the open list that a yes does not answer carries `waits: you` in the page data, and the page never hides it.
  - Marks of Not like this, on a final gate the answers, and before a yes the notes, go first when they were not sent yet, as a message of their own in the form of a question page. So a "no" in one of them is no no to the gate that the press after it approves.
  - A press is known by its whole sentence, in the same frame and with the same `origin.kind = human` as a message sent with Done. It counts at the start and in the middle of a turn. `bf word --gate NAME` records Approve as a yes and Reject as a no, as from a typed message, and a later no takes the yes back in the same way.
  - It is a press only when the whole message is the sentence, or the sentence of the no with its `Note:` below it. With any other word it is an ordinary message: a no in it counts, and a yes that holds the sentence and more approves nothing.
  - A press is about that gate alone. No other act and no other command takes it, such as `--absent`, `--loosen-judge` or `bf duty add`.
  - Only the page of the newest opening of the gate counts. A press on an older page or on that of another gate is refused in one sentence, also when its sentence was copied into the chat.
  - An article that was recorded with `bf page set --built` can have the two buttons too. Its sentences name the page before the content: "I approve the design gate plan of shop, round 2, page 76543210, content 01234567." That name is the start of the hash of the built file, taken with zeros in its place. Such a press counts only when that article was the page linked last as the press came, for the newest opening, and still is when the press is recorded. For a link that was forgotten there is one exception, see [Hooks](#a-press-in-the-thread-of-a-page). The same article linked again in between changes nothing. So an old article, an edited one that was built again and one that was never recorded approve nothing. This guards against an old article, and one that was edited and built again, and claims no more: whoever writes the code of a page can send any message from it, and a file that is changed at its link afterwards still sends the sentence it had. The buttons of the gate's own page count beside it as before.
  - A Reject after the approval was recorded records nothing, as any later no. The way back is to open the gate again. The files of a final gate are read again as for any yes.
  - The prompt hook tells the session of a press: to read the comment thread first, to record only a comment by the user, and to say in one line in the chat what was approved or rejected. It shows a command only for a sentence that the log holds, and never the text of the comment. The engine cannot check who pressed. A line around the frame that the engine does not know as the app's is shown to the session. When it reads as a no, a wait, a wish for a change or a question, the press approves nothing, and takes an older yes back.
  - In a cloud session a press reaches an idle session as a notice without its words. It then counts from the comment thread of the page, see [Hooks](#a-press-in-the-thread-of-a-page).
  - The page tool takes the hash of the page data itself and refuses data that does not fit its two sentences, another round, and words of a data file for the buttons or for what they send. It cannot know whether the gate is still open, and whoever changes the built page afterwards is not held by it. A page data file of an engine from before has no buttons.
- `bf gate approve NAME --quote W` is a short form of `bf word --gate`, and takes its other flags too. Human's word.
- It refuses an older quote when a newer message takes that yes back.
- `bf gate list` and `bf gate show NAME` read the gates, their snapshots and page links. Anyone.
- A gate name has at most 60 letters, digits, `-`, `_` and `.`.
- No gate opens while an edited promise has no verdict.
- No gate opens or is approved in an intent to which the move of an old run was started and neither finished nor set aside. The refusal names v0.1.5, the last engine that can finish it. A sync joins logs with the lines of such a move as any others.
- A `final` gate also needs an approved design gate, no open change and no entry waiting to be redone.
- It needs a current, passing verification and a clean checkout of what was verified. When the verification ran on other files, the "no" names both commits and the command that verifies the right one.
- A `final` gate is refused on an old commit, with `--dir` or without: one that the trunk has gone on from with other files. The "no" names both commits and the commands that verify the trunk. `bf verify start` says so before anybody checks anything.
  - The trunk is the branch of the line `trunk:` in the way of building, else the repository's main branch, as it stands in this clone. The fetched branch decides only where there is no local one that git can compare with, so what others push closes no gate otherwise. Where it decides, `bf verify start`, the answer of `gate open`, its "no" and the top of the page say so with its commit. With several remotes and none called `origin`, the fetched branch counts when those that have it agree on its commit. When the fetched one holds other code that the local one lacks, `bf verify start`, the answer of `gate open` and the top of the page say so with both commits, and whether the verified commit has it. The fetched trunk itself is called that. Where git cannot compare the fetched one with the local one, they say that.
  - The engine cannot always check it. The clone may have no branch of the trunk's name, neither local nor fetched, or git may be unable to compare the commits, because the clone is shallow or damaged. Then the gate is not refused, and `bf verify start`, the answer of `gate open` and the top of the page say in one line that the engine could not check that the verified commit is the newest of the trunk, with that commit. The line calls it the main branch.
  - A shallow clone is not always in the way: what the history that is here proves still counts, so an old commit is refused where the way from it to the trunk is in the clone.
  - Where no branch of the trunk's name is here and the main checkout is on some branch, a commit that this branch has gone on from with other files is refused too. The "no" says what it was compared with. Any other commit gets the line that it could not be checked.
  - A commit that lacks only commits with the factory's own files is not old. Where a shallow or damaged clone hides how the two stand, a commit with the same files as the trunk counts as the trunk.
- On a page of a final gate these warnings say in words what is different and what it means for the yes, always in the open. The commits they are about stand in a fold under each, named "Which commits". So do the names of the records in the warnings on missing or changed records of the checks, under "Which records". The terminal and the text file of the page data keep the commits in the line.
- A verified commit that is ahead of the trunk or beside it opens the gate. The answer and the top of the page say which commit and branch it is and that it is not the main branch, which is what these lines call the trunk.
- The answer and the page of a `final` gate name each job of the intent, open or closed, whose branch the verified commit does not hold. `bf status` and `bf next` name them too from the first verification until the intent is finished. It stops nothing. The branch is the one of the job, or of its hand-back when the job names none. A branch that is not known here is named at the gate only.
- It reads the worktree the command stands in, and `--dir NAME=PATH` names the folder of another repository.
- With several repositories the "no" of a `final` gate names each one that stands in the way: every old commit, every other commit than the verified one, and every folder with changes that no commit has. Each `bf` command it prints for them holds the folder of every repository, so one verification and one opening settle all of them. Where a clean checkout has to be made, its command is a step before them.
- The page of a `final` gate says at its top how the security pass stands (`bf check security`). What it shows stops nothing.
- `bf word` and `bf gate approve` refuse a yes that would approve a `final` gate while a security finding is open that was not there when the gate was opened, whether it was recorded here or came by a sync. Nothing is recorded.
  - The refusal names each finding and the two ways on: mend it, or set it aside. The same words count once none of them is open, as long as the files are still those of the page and no sync brought other lines since. When the human wrote something after the yes that puts anything off, such as "S-3fa29c can wait.", it takes the yes back, so ask for a new one.
  - The findings are read under the lock that the yes is written with, so one that another session records at the same time is before the yes and holds it back, or comes after it.
  - A finding without a seal that is older by its clock than the newest clean pass on its repository counts as closed, also when it came later, and holds nothing back.
  - The line of the opening names the findings that were open then. For an opening by an engine before that, the place in the log says what came later, and the clock for a finding without a seal.
  - A yes that does not count for another reason is recorded as before. An approval that is recorded already stays, also when a sync brings an older finding afterwards.
  - An engine from before this rule, on the same project, records such a yes, and then the gate is approved for every engine.
- The page that the engine writes for a `final` gate asks whether the human accepts the finished work and says that the yes covers exactly the files and the promises the page shows. The page of any other gate asks for its promises.
- When the ledger names nothing that was built, the page of a `final` gate says so in a sentence, and `bf gate open` says what to add and where. It stops nothing.
- The page that the engine writes for a `final` gate shows an edited promise as the words that changed since the design was approved first, after the reason, with both whole texts in one fold. What was answered already stands in one closed section after the open list. Who did a thing and the pins and pointers that a move wrote stand in folds. The page tool does this from the facts in the part `final` of the data file, so data of an engine up to 0.1.6 is shown as before.
- On the page that the engine writes for any gate, what to know before the answer stands under "Before you answer", and who did a thing stands in a fold. A time that the engine wrote is shown in the time zone of the reader, and its UTC form stands in its tooltip.
- The page of a `final` gate that follows an earlier one has a section, before the one on the verification, that says what changed since: the files of the code in each repository between the commits of the two pages, and the promises. Other records and the engine's own folders are not compared, and the section says so. It compares with the final page that the human approved last, under whatever name. While no approval counts, it says so and compares with the last one that was published. A first page has no such section, and neither has one whose earlier page was recorded without its commit.

### `bf page`

- `bf page set NAME URL` records the link of a published page, and a gate's page is named `gate-NAME`. Main session.
- `bf page set gate-NAME URL --built DIR` records an article as the page of the gate. DIR is the folder that `page/article.py` wrote. Main session.
  - The engine reads `manifest.json` there and compares hashes. It refuses an article that was built from other data than the gate was opened with last, a built file that was changed after the check, a draft, a gate that was never opened, and for a final gate an article that the page tool did not check as a final page, as one from before 0.1.7 does not. It reads no HTML: that the article names every promise, question and entry, and which promises it shows as gone (`removed`), is the check of the page tool, and a manifest written by hand is not found out.
  - On a gate that is approved it compares the promises of now with those of the page data that the yes was about. An edit that the judge called a fix is no difference, and neither is a promise whose text has a yes through another gate. The yes stays, and so does the manifest it kept.
    - An article that the page tool built with `--added` (`checked` is `added/1` in its manifest) says that it changes no promise. When promises differ it is refused, and the refusal names their ids, `bf gate open` and `bf verdict ask`. The page tool reads the records and refuses to build it then too, before anything is published. It is refused too when no yes to the gate counts.
    - Any other article is taken. The answer names `--added` in one line, or the ids that differ.
    - The page tool reads the day of the yes and the links after it from the log, and counts the version from them. The log gets no number of a version. Links of the same words, as with another report, are one version.
    - A round that is opened later counts rounds alone. After version 1 and additions 2 and 3 its page calls itself version 2 again and has its buttons. What the additions brought is marked there as new since the yes, in the colour of version 1 and with "New in version 1", and what this round brings reads "New in version 2". Only the words of the last addition are kept for that, so what an earlier one had and the last one had not is not named.
    - An engine up to 0.1.11 takes an article with an addition and compares no promise. There only the page tool looks, so a promise that is edited between the build and the link is not seen, and the page can then say wrongly that it changes none. Such an engine keeps no text of an addition either, so its words count for the next one.
    - The link of a page after a yes to a final gate says nothing of `--added`, because the page tool refuses it there.
  - For the article of a `final` gate the engine writes the part `final` into the page data: the lines of the top of its own page and the jobs whose work is missing, each promise with its result and what was seen, each promise that differs from the design as the human approved it first, with both texts, and the result of each check. A promise has one such edit from its first approved text to the one of the records now, also when the judge called a step a fix or it was edited several times, and none when it is back at its first text. The page tool shows the article from these and refuses one that leaves out an edit, an open entry, a line of the top, a promise that did not pass, or a check that failed, did not run in this verification or was asked for and not made. What a style of the page hides it does not see. What makes a yes to a final gate count is the same on both pages.
  - The line in the log gets the hash of the data, of the built page and of the reader's report. The line of a yes to the gate gets the hash of the page when the yes is about an article, and `bf gate show` names it.
  - It keeps the manifest in the folder of the page data. A yes to the gate keeps the one it is about, and the log holds its hash. That is the article recorded last in the round that is open, before the human spoke, wherever the yes was given: on the article, on the gate's own page or in the chat. An article of another round, or one recorded after the human spoke, also on another machine whose lines a sync put before the message, is never kept with it. A press on an article names its page, so that one is kept wherever its link was recorded. When another machine recorded a newer article before the message reached it, the manifest of the one that the yes is about is lost, and the answer says so. The next `bf gate open` names the file and the hash in the page data (`approved_page`), and the page tool marks in the next article what is new, changed or gone since. The data also has the fingerprint of each promise (`fingerprints`), which the manifest keeps, so that an edit counts as a fix only when the judge's verdict leads from the very text of that yes, with every line under it, to the one now. The file of a yes has one text, and beside the linked one stand only those of the round that a message without a recorded word can still be about.
  - It also keeps what stood on the article of each round, and names it in the page data of the next rounds (`versions_before`), so that the page tool can say what came with which version. A version is a round of which something was shown. Several links within one round are one version, and its text is the article that was linked last. An article counts before the gate's own page and the chat, whatever was linked last. Nothing that a yes, a press or the judge is held against comes from here.

    The list has one row for each of the last five versions, the oldest first, and it is absent when there is none. The round that the data is for is the next version and has no row.

    | Field | What it holds |
    |---|---|
    | `version` | its number among the versions, from 1. A round that nobody was shown has none |
    | `round` | the number of the round, as it stands in the answer of `gate open` and on the buttons. After a sync it can be another one than before |
    | `at` | when that article was linked, in UTC. The page makes the day of it where the reader is |
    | `file`, `sha256` | the file beside the page data with the manifest of the article, and the hash of its text. Both are there or none |
    | `points` | beside them, the id of each point of that article with its hash (`h` in the manifest). A point with another hash than in the version before says or shows something else, or an entry that it is tied to changed |
    | `none` | in place of these three: `no_article` when the gate's own page or the chat was all that was shown, `not_kept` when there was an article and no text that fits the log is here |
    | `yes` | only when a yes came in the round: `this` when it was about what this version showed, `other` when it was about another article of the round or the log does not say which. A later no does not take it out, as with `approved_page` |

    - The file is `shown-gate-NAME-HASH.json`, with the first 16 characters of the hash. It is written when the next round opens, from the file of the linked article, so a round has one file however often its article was built. An article that is linked after the yes of its round gets its own at once. A link writes it too when a sync brought an article of an earlier round.
    - It lies beside the page data and not in the log, which every command reads whole. A full sync carries it as the other files of that folder, so each machine names the same versions. When two machines each linked an article before they synced, the sync puts the texts of both into the list `manifests` of `linked-gate-NAME.json` and asks nobody. Only a file that one side removed or that cannot be read as such a list is a conflict. An engine up to 0.1.9 still stops there: then put the entries of both sides into the list before `bf sync --solved`. A sync that carries the lines of the log alone brings the row without its text, until the files come too.
    - The line of the link in the log holds the hash of the text, under its seal. The engine reads the file against it at each `gate open`. A `shown-` file with another text is not used, and the answer names it. A file of the linked article that changed since its link is named in one line too, when the text of the last article was only there. Its version is then `not_kept` until the file is put back and the gate opened again. Nothing is said when that file is missing, or holds only texts of earlier links, because the lines of the log can come before the files. A `shown-` file that is missing is `not_kept` and nothing is said, because the log does not show whether an engine from before ever wrote it. The page tool holds the file against `sha256` again, as it does for `approved_page`.
    - Rounds from before 0.1.9 have no such file. The next opening keeps what is still there: the article that was linked last and the one of the last yes. What came before the first row with a `file`, and up to it, counts together as "before version N", with the number after that row. A gap later on, as from a round that an older engine ran, belongs to the next version that has a text.
    - The page data stays small after many rounds: it has five rows at most, and a row holds hashes and no text. Versions older than the first row count as "before version N" too. They keep their numbers and their files: the engine deletes none.
    - Rounds of a final gate are no versions of a design that had the same name, nor the other way round. So when a design is opened again under the name of a final gate, its versions start again at 1. The number in `round` goes on.
  - When no article was recorded for the round of the last yes, the page data says so in place of the file, and the next article says in one line that there is nothing to compare with, and why. It does the same when the manifest was not kept or is not the one that the log names. In the first case the answer to the yes says it too, and the yes counts, and in the second `gate open` does.
  - It warns when no report of a reader is on the page, and so does `bf gate show`. It cannot tell who wrote a report, nor whether the article was changed after it. For a page that was linked without `--built`, `bf gate show` says "Page not checked".
  - It opens no connection, so it knows the built file and never what stands at the link.
- `bf page set gate-NAME --chat` says that the whole text of the gate was shown in the chat, where no page can be published. It counts as the link, for the gate as it was opened last: a gate that is opened again has to be shown again, and a yes covers the text of that opening alone. When the transcript of the session holds no words of a promise since the opening, the answer names it. The engine looks again for three seconds first, because the harness writes the transcript a moment late. That refuses nothing. Without a transcript nothing is said.
- `bf page list` lists the links. Anyone.
- It refuses a name with other than letters, digits, `-`, `_` and `.`, and a link that is not an `https` address.

### `bf verdict`

- `bf verdict ask` lists the edited promises with both texts and issues the judge's one-use token. Main session.
- `bf verdict ask --rule <path> --quote <words>` asks the judge whether the human's words ask for the change of a rule file. A message that also turns a proposal for that file down ("Keep RP-1 and RP-3. I do not want RP-2.") counts only when the file holds the wanted proposals word for word and nothing else new. A refusal names the other way, and what becomes of the text that was written. `--proposal <id>` asks about a proposal: a change that went back, or a rule of `bf rule propose`. Several files may go with one quote. A file has one open ask at a time: a newer one ends the older one, says so, and the older judge's answer is refused, because each verdict changes the text that the next judge has to see. Main session.
- `bf verdict give --token T --file F` records the answers, and `--file -` reads them from stdin. Judge.
- Each answer is one line, `- ID | fix or change | One sentence why.` For a rule change it is one line for each file, `- <path> | asked | why` or `- <path> | not asked | why`.
- `ask` refuses when no edited promise waits for a verdict.
- `give` refuses a wrong token, a caller that is not the judge agent, the one who asked and an installed role file that was changed in more than its `model` and `effort`.
- `give` refuses answers that do not match the listed promises one to one, and texts that changed after the ask.
- A token is one try. A refused `give` is written to the log as `verdict.refused` and uses the token up, so a new `ask` is needed.

### `bf judge`

- `bf judge mode` shows the mode, `normal` or `strict`. Anyone.
- In `strict` mode every edit of a promise is a change at once.
- `bf judge mode strict` is free, and `bf judge mode normal --quote W` needs the human's word.

### `bf decision`

- `bf decision add --important|--note --what T --why T` files a decision made without the human. Anyone.
- An important decision also needs `--undo T` and `--redo-cost T`, and it goes on the open list. `--who N` names its maker.
- It refuses neither or both of `--important` and `--note`, and a missing text.
- `bf decision list` shows what is open for the human now, and the notes, each decision with its reason. Anyone. `--json` also gives who made it.
- `bf decision redone ID` puts an entry the human asked to redo back before them. Main session.
- `redone` refuses an entry that no redo was asked for.

### `bf change`

- `bf change file ID --undo T --redo-cost T` says how to take back an open change and what a redo costs. Anyone.
- It refuses an id with no open change and a missing text.

## Verification

### `bf verify`

- `bf verify start [--dir NAME=PATH]` prints the brief and the verifier's token. Main session.
- `bf verify run --token T NAME` runs the check that is registered under the name (`bf check`) and writes a sealed receipt. Verifier.
- `bf verify record --token T --file F [--dir PATH]` records one `pass` or `fail` item for each promise. Verifier.
- Over no promise nothing can be verified. Nothing is refused, but the brief, the answer to `record`, `bf verify show`, the page of the final gate, `bf status` and `bf progress` say that there was no promise and nothing was verified.
- An item names its proof with `receipts: rc-00001, rc-00002` or `steps: what was done`, and a `pass` with neither does not count as passed.
- With several repositories `record` needs one `--dir NAME=PATH` for each. A check runs in the repository it was registered for.
- `bf verify abandon V-n --why T` gives up a verification that was started and not recorded. The one before it is the newest again, and its token counts again. Main session.
- While a verification is under way the final gate does not open. Once it is given up the one before it counts again, and the human sees it on the open list.
- `bf verify show [V-n]` shows the newest verification that counts, or the one of that number. Anyone.
- `start` and `record` read the worktree the command stands in when it belongs to the repository, else the main checkout. `--dir` names another folder.
- A folder that shares no commit with the repository it is named for is refused.
- An edit inside a submodule, or of a file marked assume-unchanged or skip-worktree, counts as an edit.
- The same files under a new commit are the same content, so committing the records leaves a verification current.
- **The harness is not the product.** An update of the harness leaves a verification, an opened final gate and a security pass as they stand. Where two contents differ, a file below `.claude/` is left out of the comparison only when every text that stands at its path on the two sides is one that a release shipped there, and `.claude/.bf-harness` is always left out.
  - The engine knows these texts by the lists that were built into it, and reads no hash from `.bf-harness`, because anybody can write that file. So the texts of a harness newer than the engine count until the engine is updated too.
  - A harness file that somebody changed counts, and so does every other file below `.claude/`, such as a `.bak` copy that the installer makes. It makes none of a `settings.json` that stands in the last commit as it is, and says that the earlier text is in git. So commit your changes before an update. A copy counts no more once it is deleted or ignored.
  - In an agent file the `model:` and `effort:` of its head are the person's. A change of them counts, and an update that keeps them does not.
  - In `settings.json` every rule, hook and status line that some release shipped is left out, as long as the permissions and hooks of at least one release stand there whole. Everything else in the file counts. When those of no release are whole, because somebody took out or changed one that every release has, any change of the file's settings counts.
  - So what only returns to a release makes nothing older: the whole settings or a file of an older release put back, a rule taken out that an older release did not have, or a harness file deleted. Look at the diff of `.claude/` for these. `bf harness check` names them too.
  - Another file mode counts, also with the text of a release. A harness file that is new counts by its text alone.
  - A final gate still needs a clean checkout, so the update is committed first.
  - In a code repository of a workspace every file counts, because the installer never touches one.
  - The log keeps the hash of all files. The line of a final gate, and the line of the word on it, name the hash that the verification recorded, with the commit of now. So an engine from before this rule counts such an approval too. By itself it still calls a verification or a pass older after an update.
- `start` refuses while an edited promise has no verdict.
- `run` works in a checkout that the engine makes at the first run of a verification, and it takes no `--dir`.
  - It lies in the system's temporary folder, holds the files of the commit the verification was started for, and stands at that commit with no branch. It has the project's tags, so `git describe` answers as in the project.
  - It takes everything from this machine: submodules from the project's folder or from what git kept of them, and the contents of Git LFS files from the project's store. What this machine does not hold (a submodule, the contents of LFS files, files that a partial clone never fetched) is missing there as it is in the project. `start`, the brief, the sealed receipt and the top of the final gate's page name it. A run after it was fetched gets a new checkout.
  - Later runs of the verification use it again, with the output that earlier ones built. Its files are compared with the commit before and after each run, by the content hash, which leaves out ignored files and, in a project folder, `factory/`. A tag that a run makes stays. When a run changed them it gets no receipt, and the next run gets a new checkout.
  - It goes when the verification is recorded or given up, and when the next one is started or run. One that nobody used for a week goes too. A run under way keeps it.
- Who runs a check does not matter and the receipt does not say it. The final gate's page shows the command, and every run of the verification that failed, whatever its name.
- `run` refuses a wrong token, a name under which no check stands, a command or a repository of the caller's own, a command that the guard refuses to everybody and one that changes the files of the checkout.
- A receipt counts only while the check it ran stands: `record` names one whose check was taken off, also when it was registered again, one whose name two machines gave to different commands, and one of a check that the session that records registered itself, unless that session asked for the verification too.
- A record that an older engine wrote with receipts names no check. No final gate opens on it, and one that is not approved yet does not count it, so verify again. An approved gate stays.
- `record` refuses an unknown or used verification, a wrong token, the one who asked, other content and an unclean folder.
- A verification that did not pass is recorded all the same, and a receipt proves only what its command ran.
- `bf verify record` and the page of a final gate say which receipts of the intent are missing, cannot be read, are a link or lie behind one, have a seal that does not hold or were written for another intent, and which evidence is gone or changed. A receipt is missing when its number lacks in the row, when a commit of this branch once added it, or when the log names it as the proof of a promise or of a scan. It stops nothing. What the human let go with `bf sync --let-go` is named with what it held.
- A receipt is written whole beside its place and then put there, so a process that is killed leaves no half receipt. An engine before this one could leave one. A receipt that cannot be read is named as unfinished, with the step that lets it go, when git holds no other text of it in its index, on any branch or in what a branch held before, and no line of the log names it as a proof. Where git cannot say, as in a clone with a part of the history alone, it is not called unfinished.

### `bf check`

A check is a command with a name that a verification or a duty runs. It belongs to one intent. The main session chooses the commands, and a verifier and a worker bring none of their own to a check.

- `bf check add NAME [--repo R] --why ".." -- PROGRAM ARGS` registers one. With several repositories `--repo` is a must. A name that stands is refused: take it off first. Main session.
- `bf check drop NAME --why ".."` takes one off. Every receipt of it stops counting, also when the same command is registered again. It is refused while a duty names the check. Main session.
- `bf check list` shows each check with its command, why, who registered it and when, those taken off, and what a verifier asked for and did not get. Anyone.
- `bf check ask NAME [--repo R] --token T --why ".." -- PROGRAM ARGS` asks for a check. It registers nothing. Verifier, with its token.
- `bf check decline NAME --why ".."` answers it with a "no". Registering a check of that name answers it too. Main session.
- `add`, `drop` and `decline` refuse an agent, a session under another, a session that was named to set rules, and a caller that the engine cannot tell. The human's words with `--quote` do not change that. The guard's pass is for the very words of the call.
- A check is one program with its arguments, word by word, and the engine runs it without a shell. `add` and `ask` refuse a shell operator, a line break or another sign that a reader does not see, a shell that is given a text to run (`sh -c`, also behind `env`, `timeout`, `nice` or `xargs`), and a word that is a path outside the repository (one that is absolute, or begins with `~` or `../`). The steps belong into a script in the repository, where they can be read and their changes show.
- The guard judges the command at `add` and `ask`, and again at each run in the folder it runs in, as it judges a call of the shell.
- `bf next` shows the main session what the verifier of the verification under way asked for.
- After a sync two machines may have registered one name. With the same command in the same repository it is one check. Else nothing runs or counts under the name until the main session took it off and registered it again, and `bf next` says so. `drop` works then also while a duty names the check.
- A machine without the project's key runs nothing by its name, neither a check nor the command of a duty, because it cannot check who registered it. The caller writes it out: `bf verify run NAME [--repo R] -- COMMAND` or `bf duty run NAME -- COMMAND`. The receipt has no seal and counts for no verification.
- `bf head accept` ends every check, and every command that an older engine kept in a duty, whose line this machine's key had not sealed, and names them. So a project that was cloned from elsewhere brings no command that runs.

**`bf check security clean|open --saw ".." [--did agent|session|human] [--repo NAME] [--dir NAME=PATH]`** records a security pass: somebody looked the product over for security. Anyone.

- It refuses nothing later, but for one thing: an open finding that came after the page of a final gate was opened holds the human's yes to that gate back (see `gate`). No gate, no hand-back and no sync asks for a pass. It is a reminder and a record. The only "no" of this command is to a call that says too little: another word than `clean` or `open`, no `--saw`, one of more than 500 characters, or an unknown `--did`.
- `clean` says that nothing is open, `open` that something was found and is still open. `--saw` is one line on what was looked at, and for `open` on what was found, so that the fix has something to work from. The human reads it on the page of the final gate.
- Without `--did` the pass is the caller's own, as the guard names the caller. The main session records with `--did` what a worker, another session or the human in an interactive session did. That is the recorder's word, and the engine checks nothing of it. The page names who recorded it too.
- The pass stands on the content of now: the files on disk of every repository of the project, read as `bf verify record` reads them, in the folder the command stands in or the one of `--dir`. With changes that no commit has the answer says so, and the pass stands on them once they are committed unchanged.
- With several repositories each is judged for itself, by the newest passes that cover it. `--repo`, which may stand more than once, says that the pass saw only these. So two passes add up, and a clean one on one repository closes no finding in another.
- A finding stays open until a newer clean pass covers its repository, it is marked as fixed or it is set aside, whatever changed since. A clean pass closes every open finding of the repositories that it covers.
- Each open pass is one finding with an id such as `S-3fa29c`, so several findings are several passes. The id comes from the line itself, and a sync changes nothing in it.
- The main session decides what becomes of a finding: it is fixed, by itself or by a worker with a job, and a new pass looks at the new content; or the human is asked; or it is set aside for later. The engine makes no job and sets no duty for it. `bf next` and `bf status` name the fix as the next step from the moment the finding is recorded, also before the first verification, until a clean pass, a decision to set it aside or to mark it as fixed, or the approval of the final gate.
- While a finding is set aside, the page of the final gate says so with what was found and who set it aside. The sentence on a clean look then says that nothing was left open but what was set aside.
- `bf check security aside ID --why ".." [--quote W]` sets an open finding aside. Main session. It needs no word of the human. With `--quote` it says that it rests on their words, which are checked as for a duty, and which have to be newer than the finding and about it. See "Words for a finding" below. A session under another may do it only with `--quote`, and only once the human typed a message there, by the same rule as for a list that counts as shown (`bf next`). It refuses an agent, any other call of a session under another, a machine without the key, an id that is not open and a missing reason. A caller that the engine cannot tell may do it, and the page says so.
- Words for a finding: a message is about it when it holds its id, a word of what was found, or a word for a finding such as "security" (`security.finding_words` in `strings/en/security.toml`). A plain answer such as "Yes, later is fine." counts when what the session wrote in the chat since the message before it does. An answer in a question box counts when it or its question holds the id. Words from before the finding are refused. The refusal says to ask the human, and that the main session may leave `--quote` out.
- What the words say of a finding is read with the question that they answer: the one in the question box, or what the session wrote since the message before. Words that say it themselves count whatever was asked: "No, set it aside." lets it wait, and "no, fix it" does not. A bare no in the words of the lists sets no finding aside. "Not now." does after "Shall I fix S-3fa29c now?" and not after "May S-3fa29c wait?". A bare yes does not after a question about the fix. The refusal says to fix the finding, or to ask whether it may wait. The lists of words are `security.words` in the same file.
- A bare yes that was picked does not decide the opposite of its question: after "May the plan wait?" it approves no plan, after "May D-1 stay?" it redoes nothing, and after "Shall the intent stay open?" it archives nothing. This holds only where the question clearly asks for the opposite, in a verb behind "I" ("Shall I hold the plan?") or in a state right behind the name, and every other word of it says nothing by itself (`decisions.opposite` in `strings/en/decisions.toml`). A question that asks for more, such as "Shall I approve the plan and let the rest wait?", is read as before. The refusal gives a question that works.
- A message that is only a no, in the words of the lists, gives leave to nothing, typed or picked, in every command with `--quote` but two kinds. The first is an act that a no asks for, such as `bf word --build-later` for a design that is approved and `--decline`. The second is `bf verdict ask --rule`, which hands the words to a judge.
- What is set aside is a note among the decisions (`bf decision list`), and the line on the page of every final gate names it from then on until it is marked as fixed, beside a clean pass too: how many, their ids and who decided. A later clean pass does not take it off. It comes back as open only when a pass records it again, with a new id. A pass whose finding was set aside counts for the content that it saw as one that left nothing open.
- `bf check security fixed ID --why ".."` marks a finding as fixed, an open one or one that was set aside. Main session, and it refuses an agent, a session under another also with the human's words, a machine without the key, an id that is neither open nor set aside, and a missing reason. The page of the final gate does not name the finding from then on, and it stays among the decisions with its reason. It is the word of the main session, and the engine checks nothing of it. It takes the place of no pass: after a change of the product the reminder asks for a look at the new content. When the files did not change since the finding, nothing more is asked: what was wrong may have lain outside them, as a key that was replaced, and the engine cannot tell. The page says then that what the pass found was marked as fixed, without its id. The decision names who marked it, also as a caller that the engine could not tell. The command takes no `--quote` and refuses it. When two machines set one aside and mark it as fixed, it is fixed. An engine from before this command does not know the mark: it still names the finding, as open or as set aside.
- Only the files of the product make a pass older. Factory records do not, and neither does a new commit with the same files or an update of the harness. See "The harness is not the product" under `bf verify`.
- The page of a final gate always has one line on it at its top: no pass is recorded, a pass is on older content and how much changed since, a pass found something still open, or a clean one stands on this content, with who did it and what was looked at. The line says how it stood when the gate was opened.
- `bf gate open` for a final gate, `bf status` and `bf next` say the same with the command that records a pass, as long as no clean one stands on the latest content. `bf status` and `bf next` do so from the first `bf verify start` until the final gate is approved. Nothing is said after an approval, also when files change later, until a final gate is opened again.
- How much changed is the number of files and commits between the two commits. It cannot be told when the pass saw changes that no commit had, or when git cannot compare the commits in this clone. The sentence says so then. Where the commit read now does not go on from the one of the pass, as in the main checkout while the work lies in a worktree, it says in how many files the two differ and does not call the pass older.
- A repository whose files are those that its main branch had when the intent began needs no pass. When that holds for all of them, there is no reminder. Changes that other intents landed since then count as a difference too, because the engine compares contents and does not know whose a change is. So the sentence speaks of the content and never says that this intent changed something. Where the start cannot be read, the reminder comes. It comes too when a verification or a pass of the intent was about other files than those read here, because the work may lie in another checkout. A verification that was started on the files of the start, with no pass, gives no sign of such work.
- A machine without the key writes the pass into its own file (`from/`), which git carries like its decisions. Every machine counts it, marked "not sealed". A clean one closes no finding that carries a seal.
- Which pass is the newest is said by the order of the lines in the log, whatever the clock of the machine said. A clean pass never closes a finding that stands after it there, nor one of another machine that a sync put before it and that it did not know. Between the log and the files of machines without the key the clocks decide.
- The pass is the line `check.remote` with a content. `bf pulse` does not count it. An engine from before the security pass reads the line as a check that ran on a remote machine: its `bf pulse` counts a check called `security`, passed for a clean pass and failed for an open one, and it reminds of nothing. A check that `bf pulse record security` recorded is no pass.

The page of every gate has a section "Checks": each check with its command, why and who registered it. It marks what was added, changed or taken off since the page that the human approved last, what was registered after the verification was started, and a check whose command names a file that changed after it was registered. The final page also lists what verifiers of the intent asked for and did not get as they asked, whichever verification it was for. The section asks nothing and holds up nothing.

### `bf scan`

- `bf scan secrets` runs `gitleaks` over the files and the history. Anyone.
- `bf scan licences` checks the licences of the dependencies with the tool for the kind of project.
- A missing tool is a refusal that names it, never a pass.
- `factory/licences.toml` may add `allow` and `refuse` lists.

## The factory's state on the remote

### `bf sync`

- Anyone, on a machine with or without the key. It commits the factory's own files, fetches, puts the local commits on top of the remote's and pushes.
- It sends no product file to the main branch of the code. When a commit that the remote lacks holds one there, the sync is a "no" and sends nothing, the factory's own commits neither. Every other branch goes whole, with its commits listed first: a state branch of its own, a work branch and the branch of a workspace.
- What counts is the branch of the remote that the sync pushes to. It is the main branch of the code when `main_branch` in `factory/config.toml` names it, or when it is the default branch of the remote. The "no" says which of the two it was. A default branch that holds only the factory's files on the remote is not the main branch of the code, unless `main_branch` names it. When the remote names no default, only `main_branch` counts.
- The sync asks the remote for its default branch only when that decides. `bf sync --check` opens no connection and says what depends on it. A workspace has no main branch of the code, unless it lists its own folder as a code repository.
- A product file is every file that is not one of the factory's own, which are listed below. Three kinds of files do not count, though no sync commits them itself: anything else below `factory/`, the `.gitignore` beside it, which `bf init` writes and the person commits by hand, and the `.bak` copies that the installer keeps below `.claude/`. A file that a later commit took back counts too, because a push sends the history.
- That "no" comes last, after every other check. What the remote had is brought in by then, and the first step says what that changed here. It names the commits and the files and prints two ways on. A plain `git push` of the commit that was checked sends everything on purpose, after the human said so. It forces nothing, and git rejects it when the remote moved. The other command keeps the commits on a branch `kept-<commit>` and takes them back here without a change to a file, and the next sync sends what the factory owns in them.
- So in a project folder whose state branch is the main branch, code that was committed or merged there has to be pushed on purpose before the records can go. The end of a turn says that once for the same commits, also when something else stopped or went through in between.
- `bf sync --waiting` sends such commits, because a waiting branch is no main branch. The one exception is a state branch that somebody picked. A sync that would take that branch in to the main branch of the code names it and leaves it as it is. `bf sync --check` names them as of the last fetch (`product` with `--json`).
- On a branch that the remote does not hold yet the whole history goes with the first push, so all of its commits count, and there is no way back to print.
- The factory's own files are what the engine keeps under `factory/`, jobs and hand-backs, the rule files and the files on the installer's list `.claude/.bf-harness`.
- The rule files are the policy files, `factory/spaces/<space>/rules.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `.claude/rules` and the paths that the line `rules:` in the head of `factory/policy.md` adds. `CLAUDE.local.md` belongs to one machine and is watched only when that line names it.
- A file whose name starts with a dot is taken for litter below `factory/`. The one exception is `<I>/receipts/.gitignore`, which the engine writes itself so that git leaves out the whole outputs of runs.
- Nothing else is committed, and whatever else is changed or staged stays as it is. A file that git ignores stays out, also by an ignore file of the person's own git settings, and an ignored factory folder is a "no".
- Nobody names the state branch. When `factory/config.toml` holds no `state_branch`, the sync finds it, whatever is checked out: a branch, no branch, or one that tracks nothing. The order:
  1. The branch that the newest sealed line about it names.
  2. The branch of the remote that holds this factory's own log. The remote is asked for its first branch, for `factory-state` and for each branch that a waiting branch waits for. A log counts as its own when the configuration beside it has the same `project_id`. When several hold one, the one with all lines of the others is taken. When each has lines that another lacks, the sync is a "no" with a pick: the last commit, the number of lines and the intents of each, and the command that takes it.
  3. The first branch of the remote, when no branch holds a log. In a project folder the records so stay with the code.
     A workspace has its code in repositories of its own, so there a first branch that holds code is never offered. The branch that is checked out is taken when it holds the factory and no code, is not that first branch, and the remote lacks it or has it without code. Else it is `factory-state`. A first branch with only files of the factory, a README and a licence holds no code.
     Before the state begins there, every branch of the remote is looked at. When one holds this factory in this folder, the sync is a pick, so that no second state begins unseen. A branch with another factory is no choice: the question before the first push says in one line how many there are.
  4. A new branch `factory-state`, when the first branch takes no push and the human says yes to that one too. By itself a sync takes a branch of that name only when it holds this factory's log, or no code and no other factory, as an empty one that somebody made for it.
- It then says in one line which branch it took, why, and how to change it: `bf sync --state-branch NAME`. That command moves the state to another branch, once every line of the branch before is here, and creates the branch when the remote lacks it. It also takes a branch that holds no log yet, and only another factory there is a "no". Where a sealed line names another branch it needs the key. The branch before gets one commit that names the new one, so a sync of any other machine or new clone there is a "no" with the command filled in, and nothing more is written on the old branch. When that branch takes no push, the sync says so, and the command is needed once on each of them.
- A branch that was named with that command may be one of a session, with its code. `state_picked = true` beside the name in `factory/config.toml` says so to every clone, and no sync of any machine sends a commit with a product file on it, as on the main branch of the code, and `bf sync --waiting` sends none for it either.
- The name is written into `factory/config.toml` and sealed only after the first push went through, and goes with a second push.
- Where nothing holds the state yet, that first push is one commit with only the factory's own files on top of what the remote has on that branch. It is made beside the files here, so no commit of anybody goes along, and a push that is refused changes nothing here. A head on no branch with commits that the state branch lacks gets a branch `kept-<commit>`, which no sync sends. To an empty remote the history here goes too, when it holds only the factory's files. Else the sync stops after the yes, names the commits and prints the push that sends them on purpose.
- In a workspace a branch that the sync makes beside code has a history of its own, with no code in it and no commit of the code below it. It is the history of the workspace only when every path in every commit of it is a file that a sync carries or the ignore file beside `factory/`. The question before the first push names those commits, and so does the sync before it pushes them. With any other path in any commit, also one that a later commit took out and one below `factory/`, none of these commits goes. The branch then starts on a commit with no file that is the same on every machine, so that two machines which begin apart share it.
- A workspace that shares no commit with the state branch goes on with that branch by itself, with the key also later than the first push. The lines of the logs are joined first. A file goes on as the side has it that wrote it last, as the two histories tell. Where they do not tell, or for a rule file, nothing is written over: the sync names the files and prints the command that makes a folder of its own for the records. The commits from before stay on a branch that the report names. When the state branch holds code, none of it comes into the workspace: only the lines of the logs go, and the sync prints the command that gives the records a branch without code.
- Such a workspace is refused before anything goes or comes when a link stands here in the place of a folder that the state branch has files in, such as a linked `factory/jobs`. Git would put a folder there, and the next sync would delete at the remote what lies behind the link. Put a real folder there first.
- In a project folder a new branch goes on from the newest commit here that the remote holds. When the branch that is checked out shares no commit with the remote's, the "no" prints a command for a folder of its own where the records are there already, and else one for a branch with a name that is free.
- A "no" that comes after a push went through says first what is on the remote and on which branch, and then what is left.
- When the remote takes no push to the first branch, to `factory-state` or to a waiting branch, the sync is a "no" with a pick. It offers the branches that the commit here stands on, the nearest first, each with its command and the commits that stay here, and never takes one unasked. A workspace is offered none that holds code.
- Before the first push to a branch that holds nothing of this factory, the sync is a "no" that asks for one yes or no. A yes means the branch in the question and no other. The text of a no says how the records go to a branch of their own: `bf sync --state-branch factory-state`, which asks again, about that branch. It names the branch and says that each sync is a commit on it, because a push to a main branch can start a deploy or break a rule of the team. It shows the address without a password, says that the log quotes the human's words, and says whether the repository is public as far as the settings tell: no host is asked. Each address that a push goes to is asked about by itself, because it can differ from the one that a fetch asks and there can be several.
- `bf sync --send yes --quote W` takes a yes that came after the question and is about this address: picked for the question that the engine gives, with the branch and the address in it, or typed as a message that says only the yes and the address. It counts for the branch in the question. Words that name another branch are no yes to it, and typed words have to name it while two are asked about. A yes to one branch is none to another one of the same address, so also a move of the state to a branch without it is asked about. The branch before is told only at addresses that had a yes to it, and else the sync lists it as not told. The waiting branches of a branch go with its yes. Any other word beside it can turn the yes, so the sync asks again. A machine without the key holds the typed words against the transcript of the session. It takes none when the key of the project lies on this machine in another state folder. `bf sync --send no` keeps a no in the state folder, also while the remote is out of reach. It is about the whole address, whatever lies there. It holds for every way to write the address: the host and the path count, or the folder. A yes counts for the address as it was written. From then on nothing goes there but to a branch that has a yes from after the no, and the branch before is not told of a move either. `--state-branch` with a branch that had no such answer asks about that one, and the end of a turn is quiet. It takes back an earlier push only with `--on-remote NAME`. A no with `--state-branch NAME` to a move is about that branch alone, and the state stays where it is. Where a push goes to another place than a fetch asks, no new branch is offered or made, because no sync would see it again. An address that a `bf` before 0.1.5 pushed to counts as agreed for the branch that holds the state.
- The end of a turn picks no branch. It says once that none is named yet.
- With several remotes the only one that holds this factory's log is taken. Otherwise the sync is a pick with a command for each (`--on-remote NAME`), and one that cannot be reached is not passed over.
- Later runs carry the state to the branch that `factory/config.toml` names. On a machine with the key the sync also writes the branch into the workspace log, and again after it changed. A new machine whose `factory/config.toml` names another branch than the newest such line, or none, is not made from the log: the "no" names the commands. Without such a line its logs are held against every branch of the remote that the clone holds.
- While another branch than the state branch is checked out, a machine with the key carries the lines of the logs alone. They are joined with those of the state branch as the lines of a waiting branch are, with the same checks, and the logs here become the joined ones. Nothing is committed on the branch checked out, and the report names the factory's other files that were changed there and differ. The state branch of the clone moves along when it is only behind and no working copy has it checked out. Waiting branches are left to a sync on the state branch. A log that git ignores there is not carried and stays as it is.
- With no branch checked out and a state branch named, as in a session that starts from a kept setup, the sync first moves the state branch of the clone forward to the commit that is checked out, checks it out there and says so in one line. No file changes by that, and what follows is the sync of any clone on the state branch. It works with and without the key.
- It is a "no" when that commit is not on the remote's state branch, when the state branch of the clone has commits that it lacks, when another working copy has the branch checked out or rebases it, or, on a machine without the key, when files that no sync carries stand in the way of what the remote brings. The "no" changes no branch and no file. It prints one command that leads on: nothing is forced and nothing is reset. Commits that hold only the factory's files go along with the state branch. Any other commit that the remote lacks is set aside on a branch named `kept-<commit>`, also when the state branch of the clone holds it, so that no printed step publishes it.
- Where files that no sync carries stand in the way of what the remote brings, a machine with the key still sends the lines of its logs from there, as from another branch, and names those files. A machine that has lines to send while it stands on a commit of its own is told to make a branch there, from which only the lines go.
- After a switch to an older branch the logs here can lack lines that the state branch holds. The same sync brings them back.
- No printed step of a project folder leaves the code for a state branch that is not its main branch. A machine without the key, which cannot sync from there, gets a command that makes a folder of its own for the records beside this one, `<folder>-records`, and `bf sync` runs in that one.
- On a machine without the key another branch is a "no". It names the lines of the logs that the state branch lacks, and prints commands that work in this clone. So is a state branch that the newest sealed line does not name.
- A state branch that is checked out and tracks no branch of a remote is made to track the remote's when no commit on it is ahead of that. Else it is a "no". The sync asks each remote whether it has the branch. When one has it, the printed command only has the branch here track it, and publishes nothing. With several remotes the "no" asks which one it is, and gives a step for each. When the remote has no such branch, the first push cannot avoid publishing: the text says so and names every commit. `bf sync --check` opens no connection, so it goes by the last fetch.
- No printed step publishes a commit with a product file, pushes to another remote than the state branch's own, or sends an empty commit. The two exceptions are that first push and the push on purpose, and both ask for the human's word first. A new machine that has to fetch the state branch while several remotes are there asks which one holds it. A commit that holds only what a sync carries goes along, and the step says so. Any other commit on the state branch that is checked out is kept on a branch `kept-<commit>` and taken back, and no file changes: the next sync commits what the factory owns, and what else it held stays changed here. Each such step is one that the guard lets a session run.
- While another branch or none is checked out and the state branch tracks nothing, a repository with several remotes gets a "no" that asks which one holds the state: one may be a fork, and the sync guesses none.
- A `state_branch` that git takes for no name of a branch is a "no", and every name in a printed command is quoted.
- It never makes a merge commit, never uses the stash and never resolves a conflict: it takes the rebase back and names the files. The one exception is `linked-gate-NAME.json`, whose two lists make one that lacks nothing (see `bf page`).
- After a conflict Claude puts what both sides say into the files here and runs `bf sync --solved <commit>`, with the commit of the remote that the "no" names. The sync takes the files that the "no" listed as they stand here, while the remote's texts are still the ones of that commit, and names them. It joins the logs itself.
- When one side removed a rule file and the other holds another accepted text of it, the "no" says so and names two ways on: the text stays, or the removal is taken. The human says which. What changes the accepted text of this machine needs their words and the judge, as every change of a rule file does.
- With other uncommitted changes and a remote that moved, it keeps its commit and names the files in the way. The printed command commits them on a branch `kept-<commit>`, which no sync sends, and takes them out of the files here. A changed submodule is named in words and gets no command, because git leaves its folder as it is. Where only the index holds another text of a file, the command keeps the whole index on a branch `kept-<commit>-staged`, takes that text out of the index and writes no file, so a session may run it for a log too. A staged change counts, and so does a file here that no commit holds and that the remote brings with another text, also when git ignores it.
- A merge commit made here is taken apart when the remote moved. When a file would not end as the merge left it, the sync is a "no" that names the file. A merge that holds only the factory's files is turned into staged changes by the printed command, and so is any other, which a branch `kept-<commit>` keeps first.
- A `pre-push` hook of the person's own does not run for a sync.
- Whoever may push to the state branch is trusted with the factory's state. The key keeps them from adding a line to a log, and the logs of a machine that already works with the key stay the record: its sync refuses a log that lost or changed a line.
- A log only grows. One that lost lines here or on the remote is a "no", and so is a new line of the remote without a good seal. When the key here sealed no line of any log here, the "no" says that the key may be the wrong one and asks nobody to change the remote. When it sealed none of a log on the remote that both sides have, the key was changed elsewhere or somebody without it put another log there, and the "no" has the human asked which of the two it is before anything is pulled or put back. A machine without the key never sends a log. Where its log holds lines that nobody else has, the "no" gives their number and asks for the key first.
- The engine takes nothing of a log away that it cannot give back whole. Before it cuts off the end of a log, writes one anew after a taking or puts a joined log in its place, it copies the file below `.git` when something of it would be gone, and the command names the copy. After a sync the copies stand in its report (`kept` with `--json`), and after any other command on standard error. A hook that makes such a copy, as when it adds a message to the log, names it in its answer, as a line that the human sees. The hooks of an event whose answer shows no text name it on standard error only.
- A sync commits a file of the factory as it lies here. A staged text that would be nowhere after that is copied below `.git` first, and the sync names the copy in its report or with its "no". That is so when neither the file, nor the last commit, nor another file that goes along holds the text, also where a folder now stands in the place of the file or the other way round. A rule file that is left out keeps what is staged of it.
- A printed step that writes over a log, a rule file, a receipt or a piece of evidence, or takes one away, makes a copy of the file below `.git` first when the file holds a line that the step does not bring back. The command names the copy, and it goes on only while the file is still what the copy holds: run twice, or after new lines, `cmp` prints a line that the two files differ and the step changes nothing. The way on is the step that the `bf` command prints when it is run again. Whether a step makes a copy depends on what the file holds when the step is printed. Where a step leaves the name of the file open, its text says to copy the file first.
- A printed step of a sync that puts a log, a receipt or a piece of evidence back in the index too first keeps everything that is staged on a branch `kept-<commit>-staged`, when the staged text of the file is not that of the last commit. The branch takes what is staged when the command runs. Where nothing is staged, or no copy of the file is made, the command changes nothing when that is no longer so, and the text says to run the `bf` command again.
- When a log is shorter than it was, what the commands say of it names the copy that holds the missing lines, if such a step made one. A command that answers in text names it once, unless it names the copy of another log too. A sync goes through with a log that lacks only lines which were never sent. On a machine with the key it names each such log, and the copy if there is one (`short` with `--json`). When the remote's log grew meanwhile, its lines take the place of the missing ones and the log verifies again. The sync that does this says once that the lines are gone, also when it ends with a "no", and no later command does.
- A log that the human took with `bf head accept` goes in the place of the one it replaces and of no other, here and on every other machine with the key. Lines that another machine wrote on the old one meanwhile go after it. When the remote had such lines before the taken log was sent, the sync is a "no", and the human takes the log again with them.
- A log that grew on both sides is joined on a machine with the key. The remote's lines stay as they are, and the lines written here go after them with new numbers and new seals. Numbers and ids that name a moved line follow it, and the sync prints each id that changed.
- An id that a sync gave to the entry of the other machine means that entry from then on. `bf word` and `bf verdict ask` take words on it only after the main session showed the list again. `bf hooks remove` takes such an id only after the session read `bf hooks list` again.
- A moved word of the human covers nothing that first appears in the lines put before it. A moved verification does not count when the other machine started, recorded or gave up one, and a moved opening or approval of a final gate does not count when the other machine wrote anything of the flow. The sync says what to do again.
- When both sides hold messages of the human from different sessions, the checklist names the sessions until a later sync joins nothing.
- It rebases in a working copy of its own below `.git`, so no file here is taken back on the way. While it moves the result in, it holds the lock of every log. A message of the human that comes meanwhile is kept and enters its log afterwards.
- A "no" about something else also names the commits of the state branch that bring product files, because the next sync sends them or, on the main branch of the code, stops over them, and prints the command that keeps them on a branch `kept-<commit>` and takes them back here. It changes no file. The command does nothing when the branch no longer holds the commit that it goes back to. While a merge, a rebase or a pick is unfinished no command is printed: the text names the commits and leads to `bf sync --check`. A "no" whose own steps set such commits aside does not say it, and neither does one before the first fetch of the remote's branch.
- A push sends the branch, so commits on it that the sync did not make are listed first. A push refused because the remote moved is tried once more.
- When the remote refuses the push for another reason, the commits go to the branch `bf-waiting/<state branch>/<machine>`, and the sync says so with git's reason. `bf sync --waiting` goes there directly. When that takes the place of files which this machine had waiting there, as a sync from another branch can, the report names them and says that they stand only in this clone.
- On a machine with the key a sync takes in the waiting branches it finds, the oldest first, and deletes each one after the push while it still stands at the commit that was taken. When a host turns the whole deleting push down, each branch is tried alone, so that one which has to stay does not hold the others: a few refusals end that for one sync, and one that was refused alone is tried alone again after a day. Some hosts let a machine push and not delete: the sync says so once, no later sync takes that branch in again, and the next one on a machine that may delete it does. A machine that may not delete its own waiting branch moves it to the commit that the state branch stands at. One with a conflict, a bad seal or a product file for the main branch of the code is named and left as it is. A machine without the key only names them, and cannot tell which of them were taken in already.
- On a machine that has the key from its environment, the end of each turn of a session runs the sync when the remote lacks something. The end of an agent does not. A "no" is handed to Claude once.
- A rule file whose text is not accepted is left out. Of `factory/policy.md` the section on the way of building goes all the same, with the accepted text around it, and the file here stays as it is. When the file is an update by the installer that no line says yet, the line says that the next session takes it up by itself, and it asks for no words of anybody.
- A receipt or a kept file of evidence is written once. When one was changed or removed since, also in a commit that was not sent, the sync is a "no" that names each, says what it held and gives the git command that puts it back. The files of a run of the earlier flow are left out.
- `bf sync --let-go NAME --quote W` lets one go as it is now, on the human's recorded words. NAME is the one that the "no" gives, with the intent before it, such as `main/rc-00012`. The whole message says only that it goes, such as "main/rc-00012 can go", with one of the `removal_words` of the policy. The same of another file and a short yes or a thank you may stand beside it. The message was written after a sync of this machine told of the change. A sealed line of the intent's log keeps it, and the sync goes on. It counts for the text that goes and for one sync: when the file changes again, when it was put back and goes once more, or when a new receipt has its number, that needs another word.
- It also lets a receipt go that a killed process left unfinished, under the name that `bf log --verify --all` gives. Such a file never said anything, so no sync has to tell of it first: the words have to be younger than the file. The command then ends there and syncs nothing.
- Two machines that each wrote a receipt under one name before they met have a conflict in which one of the two is lost. Whichever is kept, the sync asks for the human's word to let the other one go.
- Every "no" of `bf sync --waiting` names that command again in its steps.
- `bf sync --check` changes nothing and opens no connection. What a sync says "no" to before it reaches the remote is the same "no" there, with the same exit code, but for a factory that git ignores, which is private to this machine. It also says when a sync would use the state branch at the commit that is checked out, and names the waiting branches of the last fetch. When no state branch is named, it says which one a sync would take as of that fetch, or that this clone knows no branch of the remote and a sync asks it. Before a first push it says that the sync asks the human first, and after a no it is the same "no". When the configuration names a branch that this clone does not know, it says that only a sync finds out whether the remote has it, and prints no step for it. It prints what the remote lacks and, as of the last fetch, what only the remote has.
- `bf next` has a line when the remote lacks some of the factory's own files. A project that never ran `bf sync` does not get it. A notice says so before a tool call that starts a session on another machine, and another comes before the first `bf sync` to a remote.
- `remote_session_tools` and `remote_session_commands` in `harness/claude/adapter.toml` name those calls.

### `bf job`

- Anyone. A job is a text file `<I>/jobs/<name>` for another session, and its hand-back is `<I>/handbacks/<name>`. Both have a free shape, and the engine writes only the lines named below.
- A name is lower-case letters, digits, dots, hyphens and underscores, and starts with a letter or a digit.
- The head lines `for:`, `repositories:`, `records:`, `branch:`, `state:` and `at:` are read when they are there. A job is open until it says `state: closed`.
- `bf job list` shows each job, whom it is for, its state and its hand-back. It names a job or a hand-back whose name does not fit, and a hand-back for no job.
- `bf job show NAME` prints the job, the folder of the records, the records it names and the first 40 lines of the policy's advice, with the path of the file that holds the rest. The section on the way of building follows whole, or one sentence that nothing is agreed.
- It also prints the rules that fit the job's `for:` line, and on a machine with the key the duties of its hand-back from their sealed line. A line of the section `## Duties` that differs from it is named.
- When the text of a job changes after a session read it with `bf job show`, the next `bf` command of that session says so in one line on stderr, whatever the command and whether it went through. The line prints the `diff` command that shows the change. It comes once for each new text, and again when the session hands that job back. Reading the job again takes the new text as read, and the line then compares it with the one read before (`changed` in `--json`). It blocks nothing.
- In a session that works on no intent, `bf next` prints the refusing entries that hold there. A session under another reads that it adds `--intent NAME` to its commands, and a lead reads the rules of its workers under a line that says so.
- In a session that works on no intent, as in a fresh clone, `list` and `show` read the jobs of every open intent. A name that several intents hold needs `--space` and `--intent`.
- `bf next` names the open jobs that have a hand-back. It says to close them only while no gate and no open change waits for the human's word, and else names what waits, the gates first. A design gate that was never approved waits for nothing once the human approved a later design gate of the same series, as design-2 after design-1, whose page held every promise of it: `bf next`, `bf status`, `bf waiting` and `bf intent list` do not name it any more, and `bf gate list` says what it is. A gate with another name, of another kind or with no promise still waits. For a lead it also names those whose hand-back gives a reason in place of a firm proof, lists no duties although some apply, has duties with no sealed line behind them, or was handed back by someone the engine could not tell.

**`bf job handback NAME [--reason DUTY=".."]... [--state WORD]`** hands a job back.

- It takes the duties for everyone, for the caller's session, for its agent type and for the `for:` line of the job.
- It prints one line for each: the duty with its proof, or the word "missing".
- It writes the same lines into the section `## Duties` of the hand-back, the time into the head line `at:`, the version of the job into `answers:`, and `--state` into `state:`. It makes the file when there is none and leaves every other line as it is.
- A firm duty with neither a proof nor a reason is a "no", and nothing is written. With `--reason` for each such duty it goes through and shows the reason, and the lead decides.
- When the job names a branch, a check counts only for the files of the commit that branch stands at: the local branch or the one the last fetch left, whichever holds the other. Where each has commits of its own and other files, the engine cannot tell which is the work and the duty is not met until the two are brought together. The factory's own files are left out. So a run on changes that were committed unchanged afterwards counts, and one on changes that the branch lacks does not.
  - Else the receipt does not meet the duty. The answer names both commits and the command that runs the check in a checkout of the right one.
  - When the files of that commit cannot be read here, no run meets the duty, one on the same commit neither, and the answer says why they could not be read.
  - The first word of the line `branch:` is a branch, and so is each word that stands alone after a comma. Every other word is a remark: in `door, main is the base` the branch is `door`. Of several branches in one repository the first counts.
  - A branch that is not known here meets no duty, also when only another repository of the project has it, or when another branch of the line is known. The answer gives the command that fetches it.
  - A repository that the line `repositories:` of the job leaves out is not compared, and the line of the duty says so.
  - With no branch in the job there is nothing to compare, and the line still says which commit it was.
- The head line `answers:` and the sealed line name the version of the job that the hand-back is about, as the SHA-256 of its text. An edit of the job, also one that closes it, makes another version.
- A reminder holds nothing. A hand-back written by hand works too.
- The text of the hand-back is the worker's to write. While the file holds nothing but head lines, headings and the lines of the duties, the command says so in one line, with what the job asks for: the section of the job whose heading names the report or the hand-back, or a line such as `Hand back: ..`. Any words of the worker's own end that, because the engine does not judge a text.
- When the engine cannot tell the caller, as inside a script, the hand-back says so, asks for the duties of every role and session, because it cannot tell which hold, and counts a file that any agent of the session attached as the caller's own.
- When an agent hands back, a file its own session attached counts as its own only if that session is itself under another. A lead's record on the work of its agent counts.
- On a machine without the key a proof without a seal holds nothing, and its line says "not sealed".

### `bf rule`

- `bf rule propose --level factory|space --text "<the rule>" --why ".." [--space NAME] [--file PATH]` puts a rule worth keeping on the list for the human. It writes one line `rulefile.proposed` and leaves the rule file alone. Any session, at any time.
  - `--level factory` is every space and intent of this factory. The rule is proposed for the repository's `CLAUDE.md`, or for the rule file that `--file` names. `--level space` is the intents of one space: the one the session works in, or the one that `--space` names. Its rules stand in one file, `rules.md` in the folder of the space, so `--file` is refused there. A proposal for an unknown or an archived space is refused.
  - The rule goes to the end of the file, under a heading `Added rules` of the highest rank in the file, so that no line or heading before it can turn it around. `--text -` reads it from stdin, where no shell reads the words. A file that is a link the engine does not write through is refused.
  - `--change "<the rule as it stands>" --text "<the new words>"` proposes a rule in other words, and `--remove "<the rule as it stands>"` proposes to take it out. The rule is a whole paragraph or list item of the accepted text, white space aside, and `-` reads it from stdin. The command refuses words that stand there as no such piece or more than once, and a change that would give another meaning to what stands around the rule. `--new FILE` proposes a new text of the whole file for every other change, and `--new -` reads it from stdin.
  - The list shows the rule, where it would hold (the factory, or the space by its name), its file, the reason, and for a change the words before and after with the headings above them. A line of an older engine that names the level project, team or workspace shows as the factory. It comes into force only when the human asks for it and the judge answers `asked` (`bf verdict ask --proposal <id> --quote <words>`). A plain no with its id (`--decline`) closes it without effect, and so does a message that says only that the list was seen. A yes to a gate leaves it on the list. No verdict counts when the human turned the change down in the quoted words, or said something later that names it and is no plain yes. For an ask with `--rule` that holds for every proposal of the file and for those that the quoted message names, because the rule can stand there in any words. An ask with `--proposal` is about that one only, unless the quoted message names others and not that one: then those count.
  - The rule is added, changed or taken out in the accepted text of the moment it is asked for, so several proposals for one file do not undo each other. When the rule to change or to take out went another way meanwhile, the entry says that the proposal can no longer be made and why, until the human closes it. One from a machine without the key, which has no seal, leaves the list then. An edit of the file that brings several proposed rules and is asked for with `--rule` answers all of them.
  - A rule that waits already, or that the human closed, is not written twice: the answer gives its id. A rule is refused as in force when a rule file of the factory holds the same words, or the rule file of the space it is meant for. The rules of another space do not count.
  - The rule file of an archived space takes no Keep and no judge. Its open proposals leave the list, and so does an edit by hand, which stays in the file and is not accepted. They are back when the space is.
  - A rule that an engine up to v0.1.5 carried over from a run of the earlier flow has a line of the engine under it, which names the layer the rule stood in and for whom that was. Every comparison of rules passes over that line. It stays when the rule is changed and goes when the rule is taken out.
  - On a machine without the key the proposal goes into the session's own file, and the list says that it is not sealed.
- `bf rule propose --level intent --text "<the rule>" --why ".."` sets a rule for the intent in hand, because such a rule needs no proposal. It adds an item of kind `rule` with the next free id to the record `rules.md` of the intent, and the rule holds at once. Only a session that counts as lead may do it. A record that asks for the approval of its rules is refused. A rule in the same words that was proposed for the space or the factory is not set: the command writes nothing and names the proposal, whether it still waits or the human closed it, as it does with `--level space`. To change such a rule, edit the item.
- The section on the way of building is no proposal either: the lead writes it, and it holds at once.

**A rule for one intent** that binds the lead is an item of kind `rule` in a record of the intent. It holds from the moment it is written, and no judge is asked. It shows on the list for the human by its id, its words and the part `why:`, until their word covers it, and shows again when its words change. To change it or take it out they say so, and the lead edits the record. An item with a part `from:` is history of an earlier run and is not listed. Where the head line `approve:` names the kind `rule`, its items are promises instead.

### `bf duty`

A duty is something a worker shows before it hands work back. It belongs to one intent. The engine sets none.

- `bf duty add NAME --for everyone|session:ID|role:NAME --proof check|record|evidence --why ".." [--firm] [--check CHECK]` sets one. Without `--firm` it is a reminder.
- `bf duty drop NAME --why ".."` takes it off. To change a duty, drop it and add it again: what the old one was shown with does not count for the new one.
- Who sets and drops one is as for a refusing entry of `bf hooks`: the main session, a session it named, or any session with `--quote` of the human's words. Another caller gets a "no" that says how to ask.
- When the engine could not tell who took a duty off, the lead's `bf next` names it until somebody known sets it again.
- `bf duty list [--json]` shows each duty with whom it is for, how firm it is, why, who set it and its proofs. Anyone.
- `bf duty run NAME [--repo R] [-- COMMAND]` runs a check with the runner of the final verification and writes its receipt.
  - It runs the check that `--check` named, in the repository of that check, and takes no other command. A firm duty with the proof `check` always names one.
  - A reminder without `--check` takes the worker's command after `--`. The engine judges it first.
  - When the check was taken off on another machine, or two machines gave its name to different commands, the duty is open and says so.
  - A duty that an older engine set with a command of its own holds until it is dropped. Its command is a line for the shell. On a machine without the key a run counts for it as `sh -c 'COMMAND'`, which the step prints, or as the plain words when they mean the same.
  - The receipt counts while its seal holds, the command ended well and the checkout it ran in holds the same content. Else the line says "for older files" or "could not be compared", and the duty is open again.
  - Its line names the repository, the branch and the commit, changes that this commit does not hold with the commit that holds them now, and a newer run of the same worker that failed. `bf duty run` prints the same with the folder and who ran it. When the guard did not name the caller, the session of the environment is named, which may stand for an agent of it.
  - Runs are ordered by the time in their receipts. When runs on the same files ended both ways, the line and `bf duty list` name both and never leave out one that failed, whoever ran it and whatever the clocks of the machines say.
  - "The same" is decided by the hash of the files. An older failed run on other uncommitted changes of the same commit is not named in the hand-back.
  - A failed run that is made or arrives after the hand-back, on the files of the passed run that the hand-back names, is told in one line by `bf job show`, and by `bf status` and `bf next` while the job is open. A receipt of another machine is known here once a sync brought it.
  - A failed run on other files, such as a later commit of the branch, is told by `bf duty list` alone.
  - It counts for the session that ran it or whose agent did. An agent answers for itself.
  - It proves nothing for the final verification, which refuses it.
- `bf duty prove NAME --file PATH [--job JOB]` attaches a record or a piece of evidence of at most 10 MB. It copies the file to `<I>/evidence/` and keeps its fingerprint and who attached it.
  - When the code changed after it, the line says "given before the last change". When the caller works in another checkout with other files, it says that this is not known. It still counts, and the lead judges it.
  - Without `--job` it counts only in the session it was attached in, and not for another agent of the same type. With `--job` it counts for the hand-back of that job only. So one worker's record never meets another worker's duty.
  - One attached by the one who owes the duty, or by someone the engine could not tell, meets no firm duty. For a reminder it counts.
- An archived or finished intent names no duty at the end of a turn.
- At the end of a turn the engine names the open duties of a worker once, together with the reminders of the hook table. It names them again when the list changed. This look compares no files. An agent hears of no duty that its session has met, and of none that it attached a file for itself.

### `bf pulse`

`bf pulse [--json]` says in numbers how the build of the intent in hand is doing. Anyone. It writes nothing, opens no connection and judges nothing. An empty group says `nothing`.

- **Landed**: the commits on the trunk since the intent began, with their count and the ten newest. The trunk is the one the section on the way of building names, or the main branch.
  - For each of the last four hours, the newest first, it counts the commits on the trunk that were made in that hour, and the merges among them. A commit counts at its own time and not at the time it landed, because the history does not say when that was. So work that has not landed yet is missing, and the count of an earlier hour grows when older work lands.
  - The busiest hour since the intent began is the 60 minutes in which the most commits of the trunk were made, whenever they began. With several repositories it is taken over all of them, and so is one more line of the four counts.
- **Finished and not landed**: each open job with a hand-back whose `branch:` holds commits that the trunk lacks, and for how long. The time is the head line `at:` of the hand-back, or the time of its file. One more line counts the other branches with such commits.
  - What it waits for is the head line `waits:` of the hand-back, in free words such as `waits: a reader`, or else the same line in the head of the job. Without one the line says that it is not said.
- **Waits**: what `bf waiting` shows and each open job with a hand-back, with for whom and since when. A wait with no known start says so.
- **Checks**: for each command how many runs, how long they took and how many failed. It counts every receipt here, whether or not its seal holds, and proves nothing.
- **Nothing moved**: the time since the newest commit on any branch or the newest line of the log, whichever is later.
- **Longest wait**: one line with the oldest thing that is finished and not landed, or asked and not answered. A wait with no known start and a job whose work landed do not count.
- **Slow and still open**: the open lines of `factory/slowness.md`, and only when that file exists. The lead keeps it: each line that starts with `- ` is one thing, `- what | the measured time | the cause | what was done | the time after`, and it is open until the time after is written. The engine reads nothing else in it and refuses nothing because of it. `bf sync` carries it.
- A branch counts as it is here or as the last fetch left it, whichever is newer. With several repositories each line names its own.
- On a machine without the key the lines of the log are marked as not checked, and what that machine cannot know says `not known here`.
- `bf pulse record NAME passed|failed [--minutes N] [--repo R]` writes one sealed line for a check that ran on a remote machine. It counts in the pulse and proves nothing for a verification. It needs the key.

### `bf watch`

`bf watch --wake time|slow [--every N] [--minutes N] [--slow-after N] [--remote] [--json]` is the pulse, waiting. Start it in the background. It prints why it ended in one line and then the pulse. Anyone. It never fails because of what it finds.

- `--wake` says what ends it, and has no default, because only the session knows what else wakes it. Without it the command fails and says how to choose.
  - `--wake time`: a slow place, or the end of its `--minutes`, 15 unless you name others. For a session that nothing else wakes by the clock.
  - `--wake slow --every N`: a slow place alone. `N` is the interval in minutes of the scheduled task of the harness that wakes this session. `--minutes` is then how long the watch lives, 100 unless named. That is just under a limit of two hours for background commands: give another number, just under the limit, where the harness has another one. A watch that reaches that end says that the scheduled wake is the one to act on.
- It looks every 30 seconds.
- A slow place is one of five: finished work has not landed for 20 minutes, a wait is older than 20 minutes, the last two runs of one check in one repository failed, nothing moved for 20 minutes while a job is open and has no hand-back, or the work fell off while such a job is open. `--slow-after N` sets another number of minutes for the first, the second and the fourth.
- The work fell off when fewer commits of the trunks were made in the last hour than half of the hour before it, or than a quarter of the busiest hour. It takes at least four commits in the hour before, or eight in the busiest one, so that a small number is no fall. The reason names both numbers. It is told again only after the time has passed, also when it went away and came back in between, because the hours move on with the clock.
- A slow place that this session was told of does not end its next watch. It is told again after the same time once more, or when it went away and came back.
- Each session has its own watch. A new one of the same session for the same intent ends the older one, and never the watch of another session.
- `--remote` fetches the branches of every repository at the first look and at every fifth one after it, and counts the hand-backs and branches there. A hand-back that only the remote has counts as handed back. It never merges, pushes or runs the sync, and a failed fetch is one line of the report. Without the flag it opens no connection.
- A project's own rules stand in the hook table on the event `watch`. `bf hooks add watch --command CMD` runs a command at each look, and each line it prints is a slow place. A command that fails or runs longer than 20 seconds is named in the report and ends nothing. `bf hooks add watch --reminder T` puts a text under every report.
- `bf hooks add stop --engine pulse` hands one line to the session at the end of its turn when a slow place shows that it was not told of. It looks for the five slow places alone and never waits.
- While a job is open and has no hand-back and no lead's watch runs, `bf next` says `a build runs with no watch`. A session under another does not get the line, and its watch does not take it off.
- Every report ends with the same things to do: look at the rate now against the hours before, at what is finished and waits and for what, and at who has been silent or got no answer; then look whether something seen since the last wake is worth keeping as a rule, which is then proposed at once.
- **A watch that is gone.** A harness that limits background commands, or a machine that restarts, ends a watch and wakes nobody. A session whose last watch for this intent was stopped from outside, or ended more than five minutes ago with no new one, gets one line while a job is open with no hand-back: that no watch runs, since when, how many jobs are open and the command to start it. It comes at the start of a prompt, in `bf next`, `bf pulse` and `bf job show`, once, and again after 15 minutes. `--json` gives it as `wake` and counts as telling nobody. It refuses nothing, and a session that never started a watch does not get it.
- **A scheduled task.** The engine cannot make one, because it is a tool of the harness. It keeps the interval that `--every` names.
  - A watch that reached the end of its life is then not reported as gone, because the task wakes the session.
  - When no prompt reached the session for that interval and 15 minutes more, the next prompt says once that the scheduled wake did not come.
  - Once every job of the intent is closed, the cleanup list gets one entry to end the task. A job is closed by an edit of its file, so the engine puts the entry there at the next prompt, `bf next`, `bf job show`, `bf cleanup list` or opening of a gate.
  - `bf watch --wake time`, or closing that entry, makes the engine forget the task.
- On a machine without the key the mark of the watch stays in the project's `.bf` folder, the report shows the reminders of the table and no command of it runs.

### `bf cloud`

`bf cloud setup` prints a shell script for the setup step of a cloud environment, and does nothing else. It needs no project.

- The script downloads the Linux x86-64 program of this engine's version from its release, checks its SHA-256 against the release's checksum file, asks it for its version in a temporary folder, installs it and runs `bf --version`.
- The release holds a file with the commit its program was built from, and the script compares it with what the program says. A release without that file is accepted, with one line that says the commit could not be checked.
- A program that says "changed files", or more than one line, is refused. A program that says another version or commit is refused too.
- A run that is refused leaves the `bf` that was installed before as it was. That holds for the script of `--from-source` too.
- The engine cannot know whether that release exists. When the download fails, the script says so and names the other way.
- When the program downloads and a later file of the release does not, the refusal names that file.
- Another `bf` earlier on the `PATH`, with another version line, is a refusal. A link there that leads to the installed `bf` is not another one.
- A temporary folder that cannot run programs, as one mounted noexec, is a refusal that says to set `TMPDIR`.
- `bf cloud setup --from-source` prints a script that builds the source at the commit this program was built from.
- `BF_INSTALL_DIR` names the folder of the program, `/usr/local/bin` without it.
- The script installs the program only. The instructions and hooks arrive with the repository when `.claude/` is committed. Where git ignores that folder they do not arrive, and the setup step has to run the harness's installer too. The steps are in [using.md](using.md), "A cloud machine with the key".

## Cleanup, readers and the ledger

### `bf cleanup`

- `bf cleanup add KIND TARGET [TARGET ..] --why T [--key K] [--remote]` puts a thing on the list. Anyone. Several targets get an entry each, with the same reason and no `--key`.
- `--remote` says that the thing lives on the remote, such as a pushed branch or a pull request. No path is looked at for it.
- Each entry keeps the machine that added it. Another machine shows it as on another machine and does not look for its path.
- `KIND` is `worktree`, `build`, `copy`, `clone`, `session`, `process` or `other`.
- `bf cleanup add KIND PATH [PATH ..] --settle --why T` lists each path in one step: as staying when it is still on the disk, as gone when it is not. It closes every open entry that names the path already, or makes one. It takes a worktree, a build, a copy or a clone of this machine, without `--key` and `--remote`.
- `bf cleanup done KEY [KEY ..]` takes it off, and says so when its path is still there.
- A machine with the key needs `--why T` for `done` on an entry of another machine, and on a `from-` entry, which a reader added.
- `bf cleanup stays KEY [KEY ..] --why T` marks that it stays.
- A call that names several things writes nothing when one of them is refused.
- When two machines chose the same key with `--key`, a sync gives the later entry a free one, such as `tree-2`, and says so.
- After a sync gave an entry a new key, `done` and `stays` refuse its old key and name the new one, until `bf cleanup list` was read in the session. The data form of the list does not count.
- `bf cleanup list [--no-size]` shows the entries, their sizes and the git worktrees that no entry names. A worktree of an old run is named with its run, here and in `bf next`. One whose run was not moved to the end is to be left where it is, because v0.1.5 can still move that run. A run that its own engine closed is over. In a project that holds an old run, or whose log says that one was moved or set aside, the list begins with a sentence that approved files of such runs are not looked for (`outside_git` in the data).
- It refuses an unknown kind or key, an empty target or reason and a key used twice.
- An intent is finished when the final gate opened last is approved and nothing on the cleanup list is left without "stays". A final gate that is opened again, under any name, or a new entry on the cleanup list makes it unfinished until that is settled. The human's yes ends it also when it had no promises: `bf status` and `bf progress` then say `finished on your yes; it had no promises, so nothing was checked`, `bf intent list` says it beside the state, and `--json` has `nothing_checked`.
- A worktree of the project's repositories that stands on no cleanup list and was made after the intent began counts as left. Once the final gate is approved, `bf status` and `bf next` say that the work is approved and how many such worktrees are still on the disk, with the one command that lists each as gone or as staying. `bf progress`, `bf intent list`, `bf space list`, `bf doctor` and the list for a session that works on no intent do not call the intent finished either, and `bf status --json` names the worktrees in `worktrees_left`.
  - It refuses nothing and takes no yes back. Words that mean such an intent can tie a session to it without its name, as for an open one, and it makes no other message unclear.
  - One that was there before the intent is only shown, as before. So is one of an old run that can still be moved, one whose folder is gone, and one made after the yes when a later intent had begun, because that one is taken for the work of the later intent.
  - The time is when git wrote the file `commondir` of the worktree. Where it cannot be read, the worktree is only shown.

### `bf next`

Prints what may have been forgotten: missing verdicts, open changes, the verification, the open list, gates, cleanup, jobs with a hand-back and what the remote lacks. Then it prints the start of the policy text. Anyone. It gives no directive.

- What the list holds counts as shown to the human only when the main session runs the command from Claude Code, or a session under another in which the human typed a message before. The same holds for `bf status`, `bf waiting`, `bf ledger` and `bf decision list`. An agent, any other session under another and a plain terminal read the same list, and nothing counts as shown.
- Such a message is one that the log holds and that the transcript of the session marks as typed by the human (`origin.kind = human`). A pick, a press and what Done sent are none. When the first message of the session reads as the human's and the cleanup list names its maker, that first one is none either, because a script can have sent it. The message changes nothing else: the session stays under the other one.
- The data form (`--json`) never counts.
- `bf waiting` shows the open changes only, because it names the other entries by id and a short title, without their whole words. An edit of the policy's text is shown by `bf next` alone, which prints the whole text then.
- A list that holds something new and does not count says so in a line, with the reason and what to do before the human is asked. That is so while somebody else runs the same command, where the engine cannot tell the caller, as in a script, and in a session under another in which the human typed nothing. An agent reads no such line.
- The section `## The way of building` of `factory/policy.md` says in free words how work gets built and lands. It ends at the next line that starts with `## `.
- `bf next` and `bf job show` print that section whole and once, wherever it stands in the file. `--json` gives it as `way`.
- After it both print the accepted rules of the space, `factory/spaces/<space>/rules.md`, whole and under a heading of their own, with one line that says which rule holds where two contradict. `--json` gives them as `space_rules`. `bf next` goes by the intent in hand, `bf job show` by the intent of the job. An edit that nobody accepted is not printed, and an archived space gives none. A machine without the key prints the rules as its log holds them and says that nothing was checked there. The engine does not look for contradictions.
- From the opening of a final gate until it is approved, the checklist of a lead carries `rules worth keeping: look for them now and propose them`, with the number of rules proposed or set in the intent. The opening prints the line too. It stands whatever the number is, and nothing is refused because of it. A limit that names no intent counts when it was set since the intent began.
- For a lead it ends with a few sentences: propose a rule the moment you see one, read the rules of the factory and of the space and the way of building again while the intent begins, that the way of building is the lead's to decide and the human's remarks on it are ideas to weigh, what to decide about how heavy the checks are (until the design is approved and while no way of building is written), how checks fit the change once the build runs, what to look at first at every wake, the loop to run when something is slow, how checkers are started and reused, and what wakes you while a job is open. An agent and a session under another get none of this, and no line about a watch or a scheduled wake, also with `--json`.
- While an intent is open and the section is empty, the checklist says `how this gets built: not decided`. Any text takes the line off. Nothing is refused because of it.
- A line `trunk: <branch>` in the section names the branch that work lands on. Without it, that is the main branch of each repository.

### `bf status`

Prints the progress line, what waits for the human and the checklist. When the workspace log does not verify, one line says so and why. Anyone. `--json` adds the gates and whether the design and final gates are approved, the absent flag and whether the intent is finished. `progress_plain` is the progress line in plain words, and a gate with a linked page has its address in `page`. The field `texts` is a mark that changes when the ledger, a job, a hand-back or a state file does, because an edit of them writes no line into the log.

Once the final gate is approved, it gives the approved commit of each repository, also when the intent is finished. When the fetched trunk holds other code that the local one lacks, one line says so with both commits, and whether the approved commit has all of it. Where the clone has no local branch of the trunk's name, the line comes when the fetched one holds other code that the approved commit lacks. Where git cannot compare two of these commits, because the clone is shallow or damaged, the line says which two. `--json` gives these lines as `trunk`. The status fetches nothing, so it knows the trunk as it was fetched last. The jobs whose branch the commit lacks are named until the intent is finished, as `bf gate` says.

### `bf waiting`

Lists what waits for the human. Anyone.

### `bf progress`

Prints one line for the status bar, or nothing, and never fails. A finished intent says `finished`, with the number of entries and changes that are still open, as in `finished · 1 open`. An approved one that left worktrees behind says `approved, 2 worktrees still on the disk` instead. In a session that works on no intent it names up to three open intents, first those in which something waits for the human, with what waits in each. `--json` gives them all under `intents`, and `bf status --json` gives the line there as `progress` and what waits as `waiting`. Anyone.

### `bf ledger`

Reads `<I>/ledger.md`, writes it as `data/ledger.json` and prints what waits for the human and the checklist. Anyone. With no ledger file it prints those two alone.

- **Nothing in it is refused.** The ledger and the state files are read softly. A line with no known form stands in the data as it was written, in its place (`as_written`). `- One sentence.` is an item too, with no id and no kind. The records keep the strict form, because a line that drops out there would hide a promise.
- Only a file that is no text at all is a fault. It is then said, what waits for the human comes from the last version that did read, and `ledger.json` stays as it was.
- `--json` gives the title, the head lines in `head`, the sections with their items and, under `engine`, what the engine knows. `draw: WORD` as the first line of a section is given as `draw`.
- `jobs` holds every job: its title, whom it is for, its branch, whether it is open, when a session of this machine read it last, the head lines of its hand-back, and its state file. `states_without_job` holds the state files that no job has.
- **A state file** is `<I>/states/<job>`. The session of the job says there what it does now, in the form of the ledger, for example `now: Drawing the second floor`. A job belongs to the session that gave it, and a hand-back means that the work is over, so neither can hold it. The engine writes none. An engine from before 0.1.9 does not send these files and says nothing. On such a machine the hook `no-engine.sh` of a harness from 0.1.10 on tells the session once. Where the harness is older too, nothing says it.
- `ledger.written` and `written` of each state give the time of the text: that of its commit while the file is as it was committed, and else that of the file.
- `checks` holds the newest run of each registered check, and of each that `bf pulse record` wrote, with whether it passed and when.
- `worked_after` says that the session which wrote the text with a file tool ended a later turn with work in it. It is not known of a session on another machine, nor of one that wrote the text with a shell command.

**The tie for reading.** A conductor or a worker is usually tied to no intent and names it with `--intent`. The engine notes the intent of the newest such command that went through, and that of a job that `bf job show` printed, for that session in `.bf/reading/`.

- To look at a job is no work on it. A session works on a job once it wrote its state file with a file tool, and `bf job show` names that file. When it wrote the states of several jobs, the one that is still open counts, and with several open nobody can tell which, so none does. A file that an agent or a shell command writes does not.
- Only the reads of the panel use it: `bf status`, `bf progress`, `bf waiting`, `bf ledger` and `bf cleanup list`, each with `--json --panel`. They then answer as if the call had named the intent, and `bf ledger` adds under `session` the job, and whether the session has a tie of its own (`own`). The reminder below uses it too. Such a read says nothing on the side, so it uses up no news of a changed job.
- It grants nothing. Every other command answers as if it were not there, so the session still passes `--intent`.
- The session's own tie, which the human's words made, always wins. The note names no intent of another workspace.
- A call of an agent ties nobody where the guard named the agent, which it does for `bf job`. Another command of an agent with `--intent` counts as one of its session.

**The reminder.** When two turns in which the session worked have ended and its ledger or its state file stayed the same, it hears that once, as one line of context at the start of its next turn. It hears it again only after that text changed. It turns no turn back.

- Work is a file of the project that a file tool wrote, or a `git` command that commits, merges, rebases, picks, reverts or applies. A file that a shell command writes is not seen, and what an agent does is no work of the session that leads it.
- A lead with no ledger hears nothing, and neither does a session whose job is handed back or closed.
- The line for a job is for the one who works on it, and says so. A session that wrote no state file hears nothing of a job, whatever jobs it looked at, and neither does one that is tied to an intent of its own.

### `bf glossary`

Prints every id of the intent with its kind and its title, such as `Decision D-64: Bookings are kept for a year`. Anyone.

- It knows the gates, the entries of the list, the items and groups of the records, promises that are gone, open changes and fixes, verifications, security passes and what they found, runs of checks, cleanup entries, hook entries and the items of the ledger. It does not know the ids of an earlier run.
- `--json` gives the form `glossary/1`: under `ids` each id with `kind`, `label` and `title`.
- A title is one line of at most 120 characters. An id that is a plain word or a small number, such as the name of a gate, is found in a text only behind its label: "gate design".
- `bf gate open` writes the entries that the page names into its data, so every id on the page of a gate has a tooltip. An item of that page is told by what the page shows of it now.
- The page tool's `ids.py` puts these as tooltips on a page that a session wrote itself, and refuses such a page with `--check` when a known id has none. It does not see an id that markup splits, one written with a non-breaking hyphen or one that only a script of the page writes, and it only notes one in a drawing, an input or an attribute such as `alt` or `title`. The engine never sees that page, so nothing holds a session to it but the instructions of the harness.
- A promise has the title that the human approved, also while the records say something else: a new text comes before them only where a list shows it and counts it.
- A promise can have the id of an entry of the engine, such as `P-1`. The id then stands for the promise, also when it is gone, and the entry stands under `list.P-1`, as on a page. A refusal says what an entry is beside its id.
- An entry with such an id is closed by `--keep` or `--decline` only when a list or the page of a gate had shown it before the message. A list of another session counts when the human had typed there before it. Otherwise the refusal names both in words and asks for `bf next`. A word never goes to another thing than the option names.
- `bf waiting` and the checklist name an entry in words and with its title, such as "the decision D-64 (Bookings are kept for a year)". An edit of the policy is "the change of the policy, P-1". `bf ledger --json` holds the glossary under `engine`.

### `bf record`

`bf record list` answers with an empty list, for a factory panel of an earlier version that still asks for it. The records of an intent are text files, and every other form is a command of the earlier flow.

### `bf policy`

Prints the start of `factory/policy.md`, or all of it with `--all`. Anyone. Reading a changed file records that it was seen.

### `bf audit`

Lists each decision made from the human's words, with the quote and the whole message. Anyone. `--space S` alone lists those of a space. It refuses an unknown space or intent.

## The project

### `bf init`

- `bf init [--name N]` sets up the folder, which must be a git repository. Anyone.
- In a project folder the checked-out branch becomes `main_branch` in `factory/config.toml`. When the clone knows another default branch of the remote, that one does, and the command says so. In a workspace it is always `main`, because nothing is built on the workspace's own branch.
- On a detached head a project folder gets a branch that points at this commit: `main` first, here or on the remote, then another local branch, then another one of the remote. Without any it gets `main`, and also where several remotes have branches there and none is named `origin`.
- On a detached head `bf init` says in one line which name it wrote, why, whether a local branch of that name is missing, that it wrote no `state_branch` because the first `bf sync` finds it, and how to change both.
- It makes no intent. The first one comes from `bf intent new` on the human's words.
- `bf init --workspace` sets up a folder that holds only the factory and points at code repositories.
- It creates `factory/`, `.bf/` and the key, and adds `.bf/` to `.gitignore`. In `factory/` it writes the settings, and `policy.md` with its title alone. A file that is there already stays as it is. A second run keeps what is there.
- In a repository of its own and in a workspace it writes `factory/config.toml` last, because that file says that the folder is a project. When the command is stopped before that, there is no project yet, and the next `bf init` finishes what the first one began, with the same key. Until then the id of the project lies in `.bf/config.toml.new`.
- In a linked worktree, a submodule or a repository inside a workspace the commands act on the project of the main checkout or around it. The file there names a project of its own, and `bf init` makes the key of that one first, so a stopped command leaves no file without its key. The policy comes after the file, and a command that is stopped between them leaves it out. Where a linked worktree or a submodule has no such project, `bf init` refuses and makes nothing. It does the same where this machine only reads the other project, or where the workspace log of that one does not verify.
- A folder that holds the log of a project but no `factory/config.toml` has lost the file. `bf init` refuses there and makes nothing: bring the file back, or move `factory/` away for a new project. Only a log that a stopped `bf init` began on this machine is gone on with.

### `bf repo`

- `bf repo add NAME PATH [--branch B] [--public true|false]` adds a code repository to a workspace. Anyone.
- `--public` writes `public` for the repository into `factory/workspace.toml`. The notice before a push goes by it, and without it the notice says that the repository may be public.
- The path must be the top of its own git repository, and not the workspace or its `factory`, `.bf`, `.claude` or `.git` folder.
- `bf repo list` shows the repositories and where their main branches stand. It names one whose folder is not on this machine, with the command that brings it back, and `bf repo sync` says the same (`missing` with `--json`).
- `bf repo sync [NAME] [--quote W]` fetches the repository's remote and moves the main branch only fast-forward. Where a linked worktree has the branch checked out, its files move along, and changes there that are not committed are a "no". Without a name it tries every repository, and one "no" names each that could not be brought in, with its reason and its steps, what was done for the others, and that the human's word was taken. It needs an intent in hand.
- When the policy asks for it, the first sync in a space needs the human's word.
- `sync` refuses a repository with no such branch or remote, or with uncommitted changes.

### `bf intent`

- `bf intent new NAME --quote W [--space S] [--do-not-make-current]` creates an intent. Human's word.
- `bf intent use NAME --quote W` ties the session to it. Human's word. The first message of a session counts when a clause of it says to work on the intent by its exact name, such as `Work on NAME: ...`, `In NAME, ...`, `Add to NAME: ...` or `Go back to NAME.` The main session is also tied on words without the name, and so is a session under another once the human typed there. See "A tie by meaning".
- `bf intent archive NAME --quote W` and `bf intent unarchive NAME --quote W` close and reopen one. Human's word.
- `bf intent list [--all] [--all-spaces]` lists them with their state and what each waits for, from the same facts as `bf status`. An intent with a record that does not read is listed as waiting for that record. Anyone.
- A name starts with a lowercase letter, holds lowercase letters, digits and dashes and has at most 40 characters.
- An archived intent takes no new gate, word, verdict, decision or change.

**A tie by meaning.** The human never has to type the name of an intent. `bf intent use NAME --quote W` also takes words that do not name it, or only mention it, such as "The buyers cannot pay by card." The session reads which work is meant and gives the name, and the engine holds the words against that choice.

- It counts in a session that works on no intent, on a machine with the key, and only when the guard named the caller and it is no agent. A session under another counts once the human typed a message there, by the same rule as for a list that counts as shown (`bf next`), and it is tied as far as the main session is. Any other caller needs the name in the words.
- The message is typed and holds more than questions. A pick, a press and what Done sent tie only by the name.
- Only an unfinished intent is tied this way. One that is finished needs its name or a pick.
- The engine refuses when the words name another intent, speak of new or other work, or say no. With several unfinished intents it also refuses when the words say nothing of which one is meant ("go on"), or share words with what another one is about and none with the choice. The refusal gives the choices for a question box, each with the words that started that intent. The word lists stand under `decisions.meaning` in `strings/en/decisions.toml` and are English: in another language only the names and the shared words speak against a choice.
- Such a tie approves, moves and archives nothing, and the message is not used up. After it, an archiving has to name the intent, in the words or in the question that a pick answers. Words from before a tie decide nothing in the intent, and the session asks for a yes in a question box.
- One exception: a yes in the very message that ties the main session counts in one form alone: a whole sentence says nothing but the yes, and names the gate, or names the intent while no other gate waits there. The words that such a sentence can hold stand under `flowcmd.word.carried` in `strings/en/flowcmd_word.toml`. "Go on with shop. Yes, I approve the plan." counts. "Yes, work on shop.", "Yes to shop." and "Yes, the plan was to print the date." do not, and neither does a sentence with a part that begins with "is" or "are". The message approves gates and settles nothing else, and it does not count when it names another open intent. Where the message neither says to work on the intent nor names it in the sentence of the yes, it does not count while a gate of the same name or kind waits in another intent. Where another open intent has the same name in another space, the message has to name the space, as in "the space docs", and so has one that ties by meaning. The yes does not count either when the human wrote again before the tie, or when the log of the intent has a line from the same time or later, such as the opening of the gate. This holds for a tie by the name too, and not for a move from one intent to another. It holds in a session under another too, once the human typed there.
- The hook after the call, or the end of the turn, shows the human one line: where the session works now, the words that it rests on, and how to change it.
- Only the newest message of the session makes such a tie or move. An older message that names the intent can still tie by the name, and then the human is shown no line.
- When the tie was wrong, a newer typed message moves the session once without a name ("No, I meant the other one."), while the human decided nothing in that intent in this session. A message that holds a word of approval does not, and neither does one that names or fits the intent in hand, unless a no stands right before that name ("Not blog, the tickets.") or the words fit the other intent too. After that a move takes the name or a pick.
- After such a tie, while the same step waits in another intent too (a gate of the same kind, an open change, or records that do not read), a yes counts only when it names the intent and the gate: in its text, or in the question that a pick answers.
- A press on the page of a gate names the intent, the gate, the round and the content. In the main session, and in no session under another, while it works on no intent, `bf intent use NAME --quote "THE SENTENCE"` ties it to that intent, and the press then counts there with `bf word`, unless the human said something newer. A press on a page that is not open now ties nothing.
- Known limits: a no that names another intent is recorded for neither, and a pick after it records none, so the page keeps no mark of it.
- Known limits: whether the words mean this intent is the session's reading, and the engine finds only the signs above. With one unfinished intent a message about other work that holds none of them ties the session all the same. That is why the human is shown the line and why nothing counts from before the tie.
- In a factory with a remote, the line and the refusal say that the list of open intents is as of the last sync, or that this machine never synced.

### `bf space`

- `bf space new|use|archive|unarchive NAME --quote W` manage spaces. Human's word.
- The `default` space is never archived, and a space with open intents is not archived.
- `bf space list [--all]` and `bf space show` read them. Anyone.
- `bf space show`, `bf space edit` and `bf doctor` put back each accepted file of a space that something else changed, and name what was put back. A folder in the place of such a file gives way too: the text of each file in it is kept as that of any other write. A file whose text cannot be read, or cannot be kept whole, stays as it is: the engine keeps up to 1 MiB of one text and 100 MiB for a space, and gives up no kept text for a new one. Nothing behind a link is touched. What cannot be put back is a "no" that says why and what to do; it is not named as put back, and the log holds no line of it.
- `bf space edit [diff|accept|drop]` changes a space's files through a copy. An `accept` that would write over or remove a file that could not be put back is refused before anything is written. A copy with a folder that cannot be listed, or that lies more than 64 folders deep, is neither listed nor accepted until the folder is moved.
- `bf space new` is refused while the folder of the new space holds files.
- `edit` runs only in a session tied to the space and to no intent, and `accept` takes the human's word.

### `bf log`

- `bf log [--tail N]` prints the events, and `bf log --whole N` one event in full. Anyone.
- `bf log --verify [--all]` checks the seal, the chain and the head, of the intent's log and of the workspace log. In a session that works on no intent it checks the workspace log alone and says so. With `--all` it also names the receipts and the evidence of each intent that are missing, changed or unreadable, and what the human let go. A missing or changed one ends it with `2`.
- `bf log --bring-back` puts back what no commit held and git took away: the last lines of every log of the project, and the receipts. Anyone on a machine with the key.
  - The engine copies each line and each receipt that it writes into git's own folder, which `git reset --hard`, a forced checkout, a stash and `git clean` leave alone. The names begin with `bf-open-`. Each working copy with a factory of its own has them in its own git folder. In a folder without git there are none.
  - Nothing comes back by itself. While a log is shorter than its head, every command that says so also says how many lines this command puts back. When the newest stash holds them, it names `git stash pop` first. Receipts that are not here are named in one line on standard error.
  - It adds only lines that go on from the last line here, each with a good seal, number and place, and only when they bring the log to the very line that the head in the state folder stands on. So lines from before a taking or a join never come back. A receipt comes back only with a good seal and where no file lies. What does not fit is named, not written, and the command ends with `2`.
  - While a message of the human takes the log and no taking used it yet, whichever log of the project it lies in, it is a "no": the human decided. What was told of the log before is over once the lines are back, and no message from before then takes a log.
  - After each command that wrote, and after a sync, the engine throws away what the state branch here holds byte for byte, or the commit that is checked out before a state branch is named. The last line that a commit holds stays in the copy, so the next one follows it. So the copies hold at most what was written since the last commit, and for a log that is never committed one more copy of it.
  - A copy with lines that the log lacks is never written over: it is kept under a name of its own, as below, and the command names it.
  - A copy that cannot be written stops no command, and `bf doctor` names why.
- No command writes behind a broken line of the log it writes to, and a command that counts the human's word says no while the workspace log or the intent's log does not verify.
- The hooks still record what the human said and the away flag on a broken intent log, and any command writes the messages that wait there, so no word of theirs is lost and the flag comes off; nothing counts as approved on that log until it verifies again.

### `bf head`

`bf head accept --quote W` takes a log that does not verify or match its head, and chains it again under the current key. Human's word: the whole message is one of the sentences of `taking_words` in the policy, such as "take the log", alone or with the log's name behind it, the human wrote it in a session that was told everything that is wrong with the log as it lies there, and after that, and no newer message of theirs speaks of the log, refuses or puts off. In a question box the answer itself has to say it, and a plain yes takes nothing. A sentence added to the list counts once the human asked for that change, and until then an English one takes the log. On a new machine that is not made from the log yet, the default sentences count alone.

A taking throws away the copies for `bf log --bring-back` of the logs it takes, and of their receipts that are not here. When such a copy holds lines that the taken log lacks, they are kept under a `bf-kept-` name first, and the command names it. After `bf init --new-key` no line from before fits any more.

A taking gives no line a right that it did not have. A line that had no good seal, is a copy, or stands behind a line that was written after it is taken out, whatever it says, and counts for nothing. The text before the taking gives the numbers and the kinds of these lines, and the line `head.accept` keeps what they said. Only the lines that begin a log or make a space or an intent stay, each with its names alone: a text that such a line accepts is not accepted by it. The text before the taking names these lines and their kinds too. Every other line keeps its number, because lines name each other by it, and an empty line `log.taken_out` stands where a number would be missing. So a decision whose own line or message was damaged is gone, and the human decides again. After `bf init --new-key` the lines from before stay, and nothing new can rest on the human's words among them.

In the workspace log the taking looks at two more things, both as the log lay and as the taking leaves it.

- An entry of the hook table that runs a command or an action of the engine goes on only when this machine's key had sealed its line and the quick copy in the state folder holds it. Every other one is ended and named. An entry that only reminds or refuses goes on.
- A rule file or a policy file is named, and `bf next` lists it for the human at once, when this machine's key had not sealed the newest accepted line for it, or when its text is not the one this machine knew. That holds also when the line says that the file is deleted, and the list says so then. Its accepted text is the newest one in the log as the taking leaves it. A line that is taken out neither replaces a text nor deletes a file. Only a file that would have no accepted line left keeps the text it had, or else the one on the disk. While another branch than the state branch is checked out, such a file is only named, and the next turn on the state branch brings it on the list.

### `bf doctor`

Checks the engine's own health, says whether this machine holds the key, and names each problem. Anyone. `--perf` measures the speed of commands.

- An earlier version could be stopped in `bf init` after it wrote `factory/config.toml` and before it made the key. Such a project stays a reader, and one line says so and what to do. It comes only on the machine where that happened, which the empty folder `factory/spaces` shows: git brings no empty folder, so a clone has none. Where that folder is gone, the line is left out. A file of that kind in a linked worktree, a submodule or a repository inside a workspace is not named, because the commands there act on another project.
- An earlier version made a new key for a project that this machine only read, when `bf init` ran in a repository inside it. A key file that sealed no line of any log here is a problem, and the line names the file. The key may also be newer than the log here, after a change of the key on another machine, so the line says first to bring the log up to date, and what to do with the file only for when it still comes after that. Nothing removes the file. After `bf init --new-key` the doctor refuses until the human takes the logs, and does not say this.

### `bf harness`

`bf harness check` compares the project's `.claude` folder with what the engine ships, and changes nothing. In a linked git worktree of the project it reads the worktree's own `.claude`, because a session there runs that one, and it names the folder and the settings file it read. Anyone. It refuses any other sub-command. It names an old copy of the panel that an update leaves, because somebody changed a file in it, and is not current while that copy is there. It says which of the files somebody changed by hand, which means that they hold a text of no release or that an install put them there and they are gone, and which ones, `settings.json` too, the human keeps in place of the shipped file. `--json --files` adds the hash of each shipped file. When the folder is out of date, the check and the start of a session tell Claude to bring it up to date by itself with `install.sh --update`, to say so in one line, and to ask only about a file changed by hand or while a verification or a final gate is open.

### `bf version` and `bf help`

`bf version` prints the version and `bf help` the usage. Anyone.

### `bf absent`

- The human sets the flag with `bf word --absent` or by typing `/human-absent`, and `bf status` shows it for both.
- The flag ends with `bf word --back`, or when the human's whole message is `I'm here`, `I am here` or `im here`. Sent with Done from a page, such words do not end it by themselves: the session hears that the human wrote while away, as for any typed message, and records it with `--back`.
- A message in other words leaves the flag on, and the hook tells Claude to record it with `bf word --back` when it says that the human is back.
- In a session whose first message in the intent begins as the brief of another session does, `Task (from the session that started this one):` or `Background (from ..`, the hook moves nothing, because the transcript does not show yet whether the human typed the words. It tells that session to record them with `bf word --absent` or `--back`, which asks the transcript. So `/human-absent` and `I'm here` typed there count as in the main session, one command later.
- Known limit: a session that another one started with a brief in any other form counts as an ordinary one for the hook, so a message there that is nothing but `/human-absent` or `I'm here` moves the flag at once.
- `bf absent status` reports the flag, whichever way it was set. Anyone.
- With `enabled = false` under `[absent]` in `factory/policy.toml`, `/human-absent` sets nothing and says so. The default is `true`.
- It refuses any other sub-command.
- While the flag is on, the hooks answer a permission prompt with no and decline a tool server's request.

## Hooks

The harness calls `bf human-turn`, `bf guard` and `bf hook <event>`. Do not run them by hand.

### `bf human-turn`

- Records the human's message as the prompt hook gives it. An answer in a question box is recorded the same way, by `bf hook ask-answer`, one message for each question.
- A message that two hooks deliver is recorded once: the same prompt id, the same words, and hooks that began at most 3 seconds apart. Claude Code gives a message typed while it works the id of the prompt that runs, so that id alone says nothing. Other words are a message of their own, and so are the same words after other words or after more than 3 seconds. The same words sent twice in a row that Claude takes up at one moment are recorded once, because nothing tells them from a second hook then.
- An engine up to 0.1.1 recorded only the first message with an id and dropped what was typed while that prompt ran. Those words are not brought back from Claude Code's transcript. The engine takes the human's words only from its own sealed record, and a late line of an old yes could approve what was shown after it. After the upgrade a session looks once through its own talk since the last gate for a no or a wait of the human that came while it was working, and asks if there is one. The way out is to say it again.
- `bf hook prompt` helps with that look. With the first prompt of a session that has a transcript, it shows the session the human's messages that no log holds, with their time, and never again. It records nothing, and nothing shown there approves anything. In doubt it shows a message.
  - It shows the newest 20, the first 700 and the last 300 characters of each, and 8,000 characters together. It says how much it left out.
  - Only rows with `origin.kind = human` in the session's own transcript count, which Claude Code writes from version 2.1.181 on.
  - A message that the engine turned away as not the human's is shown when its row says that the human sent it.
  - It asks nothing of the intents: what was typed for one that is complete or archived by now is shown too, and so is what was typed before the hooks were installed.
  - A record stands for a row with the same words at most 15 minutes away. So a recorded message that waited longer is shown too.
  - The same words sent twice in a row and recorded once are shown once.
  - A command for the shell is left out, and so is a slash command with no words behind its name. So a dropped command of the absent flag is not shown. A slash command with words is shown, also one that was not meant for the engine, such as `/model NAME`.
  - Of what Done sent from a question page the answers are shown. When anything stands beside a press of Done, or two presses are in one row, the row is shown whole with the app's words, unless the whole of it is recorded: up to its first 5,000 and last 2,000 characters. Another comment on a page is left out in the middle of a turn, because its row does not say that the human typed it.
  - While a log or the transcript cannot be read, or the last line of the transcript is half written, the look waits for the next prompt. A damaged line further up in the transcript is passed over.
- An answer in a question box counts only for what its question or the answer names: the gate, the ids, the intent. For the acts with no name it holds a phrase such as "seen the list", "judge be less strict", "are you away" or "are you back". Ids in the question count as named by nobody, and a "no" is never read as a yes. The approval and `bf audit` show the question beside the words.
- Text from another session, an agent or a task notification is no word of the human.
- `transcript_match` under `[human]` in `factory/policy.toml` says how the message is compared with Claude Code's transcript. `"soft"`, the default, records the message and notes what the transcript says. `"strict"` refuses a message unless the transcript already ends with it, so a message can be refused only because the transcript was written later.

#### A press in the thread of a page

A press of Approve, Reject or Done is also taken when the session reads the comment thread of the page. `bf hook post-tool` is given the whole answer of the tool `read_comments`, records the press in the log and says in one line what it took.

- It is taken only when all of this holds, and a field that is missing or unknown means that it is not:
  - The answer comes from the server `claude-artifacts` that the platform set up (`mcp_server.source` is `dynamic`), to the session itself and not to an agent. A server of the same name that a project or a person set up does not count.
  - The page is recorded in this intent (`bf page list`), by its long link or by the short one that the platform prints, whose last part is the same id in base 58: as the page of a gate that is open, since it was opened last, or as a page with another name, such as `questions`. A yes counts only from the page of the gate that it names.
  - The session works on that intent, or on none. A session that another one started works on none, because its brief is no word of the human. Then the engine looks for the one open intent that has this page as its own, whose gate the press names, and writes the press into the log of that one, and the session adds `--intent` to its commands. When none or more than one has it, nothing is taken, and the hook says so. A session that works on another intent takes nothing and leaves the press for a session of the right one.
  - The app started this session, or somebody typed in it before. The first message in its transcript says the first: the app writes an `origin.kind` that the engine knows into it, also when another session started this one. A session that a script starts has none, only `promptSource = sdk`. It could bring a server of its own that makes up the answer, so it takes no press, and the hook says to let the main session read the thread. When no first message says who started the session, one typed word is enough, and the hook says so. In both cases the press is not used up.
  - The comment has `source` `page`, `author_access` `owner`, no `author_role`, and a time in `created_at` and `to_claude_at`, and its text is the whole of what a button sends. `by_user` may be missing, as on the real press, and is not false. It is not deleted. One with `edited_at` is not taken, because its text may not be the one that was sent. The thread has as many comments as it says.
  - No log of the workspace has the id of the comment yet.
- For anything else the session is told in one line why, and to ask for the typed word. It is told nothing of the replies of a session and of a press that was taken before, because old comments come with every reading. One exception: when another session took a yes and has not recorded it, and its page is still open, the hook says that only that session can record it.
- Without the id of a thread only its first comment is given. Then a press is taken only when it is the only comment. Else the session is told to read that thread.
- The time of the comment counts, and not that of the reading. A page, a list, an entry, a setting of the absent flag or of the judge that came after the press is not answered by it.
- Which word is the last one, for a yes that no command has recorded:
  - Between two presses their times decide, on whichever machine each was read, and whether it was read in its thread or came as a message: the app says when it was sent, and it can have waited. In one second a Reject that was read in its thread wins. What Done sent in the same second does not, because the page sends the open answers right before the press. A Reject from before a younger Approve is not recorded. A message with a line beside the text of the page counts as a no by the time at which it came, because the human can have written that line after the press.
  - A typed no, stop or wait takes a press back when it is as young or younger, also one that was typed in another session of the intent. A press after an older typed no is a new word.
  - A Reject, or a no that Done sent, takes a typed yes back whenever it came after that yes, also when it is older. A typed message has the time at which Claude took it up, so nothing says which came last. `bf word` says so, and the human gives the yes once more.
- From there on it is read as the message that the app hands over: the same gate, round, data and built page, and Done approves no gate. The same press that comes both ways is recorded once: the same thread, the same words, sent at most 5 seconds apart. When two machines read one press, both lines stay after a sync, and a word on either counts as one on the first.
- The line of the log says `from_page_thread` with the id of the comment, so it can be told from typed words. It never says that a human started the session that read it.
- With `transcript_match = "strict"` no press is taken this way.
- A press on a page that is not recorded is not used up. The hook names `bf page set`, and once the page is recorded the next reading takes the press. A yes to a gate needs a link from before the press that shows the same round, data and built page. When only the address of that link was wrong, the yes counts.
- One link that is younger than the press counts too: the first one since the gate was opened last, when the press is younger than that opening, was read in the thread of that very page, and has the sentence that this page sends, with its round, its data and for an article its built page. The line of the press then says `link_recorded_later`. A second link never brings back an older press, a younger typed no wins as ever, and a press that the app hands over as a message has no such exception.
- One notice can stand for several presses. Each counts by its own time, in whatever order their threads are read.
- When the human sent an answer in their own words and then a yes to a gate, the hook names the line of that answer once both were read: the yes does not make it a promise. The yes counts all the same, and the session has to read the answer and open the gate again when it changes the design.
- `bf hook prompt` knows the notice by its `task-type`, which a timer and a message of a session have too, and tells the session to read each thread with its id first. It says so only while a page is recorded that can send a press, in the intent of the session, or in any open one for a session that works on none.

What it does not do:

- A comment that a person types on the page by hand is not taken, because nobody has seen yet how such a one looks. The session is told so and asks in the chat.
- Whoever writes the code of a page can have it send the sentence, as before.
- A session that starts a second Claude with a server of its own, and hides that from the guard, can forge a press. The guard refuses a `claude` call with `--mcp-config` that it can read. These checks are against forgetting and carelessness, and not against a session that cheats on purpose.
- The time of a typed message is that of this machine, and the time of a comment that of the platform. When the two clocks differ, words that are closer together than that can be taken in the wrong order.
- A message that waited while Claude worked has the time at which Claude took it up. So an older no can count as younger than a press, and a yes that waited can be asked for once more. When a Reject was read before such a yes was taken up, the yes counts.
- When a session reads the thread of the yes and leaves out that of an answer before it, the engine cannot know of the answer.

### `bf guard`

- Checks a tool call before it runs, with `--root DIR` naming the project.
- It refuses access to the state folder, also through a folder above it that a command takes whole and through a pattern that can match it.
- A search, a copy or an archive of a folder above the state folder runs when its exclude leaves the state folder out by its plain name: the program's own option for it, in the folder's own letters, with no variable, class or backslash, and before the folder that `tar` packs. Another exclude may leave it out too, and the refusal then names the form that the guard reads.
- Of a filter with a variable that the line does not set, as in `-name "$X.md"`, the guard reads the rest, and the variable as any text. It refuses only when the rest has a letter or a digit and can fit a file of the engine.
- What opens a place is compared by its exact letters, and what closes a path that the guard knows without regard to case.
- It refuses writes to the engine's own `log`, `receipts` and `evidence` folders and to `.bf/`, but for its `work`, `drafts`, `pages` and `briefs` folders. Another folder that only shares such a name is free.
- It lets a line set `BF_STATE_HOME` for another program, and for a `bf` that works outside the project. It refuses it for a `bf` in the project, in a folder it cannot work out, or behind a program that may run `bf`. A line may print the variable, test it and speak of it, and not open what it names.
- A pattern that could reach a closed place is refused. For `sed`, `perl` and `rm` it is judged by the files it matches now, and refused when it matches a closed one or a folder above one. Where the line brings files first (`bf`, most commands of git, an unpacker) the guard cannot tell and refuses.
- `git checkout` and `git restore` of a folder that holds the log are refused, unless the call leaves out every closed place by name: `git checkout -- . ':!factory'`.
- It refuses writes to the harness's transcripts and session folders. Reading them is open.
- It refuses a call of `bf human-turn`, `bf hook` or `bf guard`, a `bf` call that names a session, a `claude` call that takes up a session or brings a server of its own (`--mcp-config`), and a question box that brings its own answer. A call that the engine reads as a request for its help is open: `bf hook --help`, also with the subcommand in a variable whose every value stands on the line.
- It refuses a tool that types the command of the absent flag into an app or sends it to a session.
- What it does not see stands under "Known limits" at the end of this page.
- What it closes is a fixed list, so a missing table opens none of it. Only the settings that the table takes from the policy are lost until the next command writes it again. A table that somebody changed refuses every call.
- Every session and every agent is held to the same rules, in a linked checkout and outside every project too.
- It has no other rule. It reads a command line as text, and where it cannot tell what a command touches, the command runs.

### `bf hook`

- `bf guard` leaves a mark for the session at each call, in `.bf/guard-calls/` of the project the call is made in, with and without the project's key. When the session's transcript shows a finished tool call and no mark after it, `bf next`, `bf status`, `bf doctor` and `bf harness check` say that this session runs without the guard and where to start it. `bf doctor` counts that as a problem. At the start of a session, with no session id, with no transcript and for calls made outside every project they say nothing, because nothing shows it. A guarded session that asks about another project is not told so.
- `bf hook <event>` answers one event of the harness. It never fails, and an unknown event gets no answer.
- It writes nothing to the log of an old run.

### `bf hooks`

Your own entries. Each is a sealed line of the workspace log with a quick copy in the state folder, and a command runs only on a machine whose key sealed it. Anyone.

- `bf hooks add EVENT` takes one of `--reminder T`, `--notice T`, `--refuse T`, `--engine NAME` or `--command CMD`.
- The engine refuses a `--command` that the guard refuses as a line of the shell in the folder of the project, where a hook runs it. It looks once, when the entry is added.
- `--tool NAME` and `--match PATTERN` narrow an entry on a tool event.
- A `--match` pattern is compared word by word with each command of a line, from the name of the program on. `*` stands for any text inside one word, and at the end of the pattern it takes the rest of the command. Without it there, the command has exactly as many words as the pattern. So `touch frozen*` fits `touch frozen-a.txt` and not `touch b.txt frozen-a.txt` or `cat frozen-a.txt`.
- `add` refuses a `--match` pattern that begins with `*`, because it would not find a text further on in the command.
- A command is compared without the folder of its program, what stands before the program (`FOO=1`), the options of `git` before its subcommand and any redirect. `add` refuses a pattern that holds one of these or more than one command, and names the form that works, such as `git push*` for `git -C src push*`.
- `--scope everyone|session:ID|role:NAME` says who it is for. A role is the type of an agent, such as `verifier`, and a session has none.
- `--end always|once|gate:NAME` says when it ends, and `--intent I` ties it to one intent.
- `--path GLOB` narrows an entry to the file that a tool writes, relative to the repository or the workspace. A folder names everything in it, `*` stays in one name and `**` crosses folders. What a shell command writes is not seen.
- `bf hooks remove H-n` removes an entry, and `bf hooks list` shows all of them.
- `add` refuses an unknown event or engine name, two actions, an empty or long text and a table of 200 entries.
- `--notice` works only on `pre-tool`, and a reminder needs an event whose answer carries text to Claude (see the table).
- A command runs in the project folder with `BF_HOOK_EVENT`, `BF_SESSION` and `BF_INTENT`, and what it prints is the text.
- The engine actions are `ledger`, `checklist`, `cleanup-list` and, on `stop` alone, `pulse`.

| Event | When | Note |
|---|---|---|
| `pre-tool` | Before a tool call, through `bf guard` | Takes a reminder or a notice, which never block, and a refusal |
| `post-tool`, `ask-answer` | After a tool call, after an answer in a question box | Takes a reminder. The engine itself records the answer, and a press in the thread of a page |
| `prompt`, `start` | When the human sends a message, when a session starts | Takes a reminder |
| `stop`, `subagent-stop` | When a turn or an agent ends | A reminder holds the turn once |
| `permission`, `elicitation`, `idle`, `pre-compact`, `session-end` | A permission prompt, a tool server's request, a session that waits, before a compaction, the end of a session | Takes only `--engine` and `--command` |
| `watch` | At each look of `bf watch`, and no hook of the harness | Takes only `--command` and `--reminder` |

`--tool`, `--match` and `--path` work on `pre-tool`, `post-tool`, `permission` and `ask-answer`.

**A refusal stops a call for the workers under a lead.** The engine sets none by itself.

- `bf hooks add pre-tool --refuse "what is off limits and why"` needs at least one of `--tool`, `--match` and `--path`.
- `bf hooks remove H-n --why ".."` takes it off, and the reason is required.
- It stops agents, and sessions that the log records as started by another session or that stand on the cleanup list with a maker. It never stops any other session, the session that set it, or one that may set rules.
- A session counts as started by another one when its first message is that one's: its text or its line in the transcript says so, or the line is a task notification with `clientPlatform = claude_code_mcp_seed`, which is how Claude Code marks the first message of a session that a session started. A notification without that name, such as a scheduled wake, places nobody.
- It never stops a line that is one `bf` call. A command that such a call carries after `--`, as in `bf duty run NAME -- COMMAND`, is matched itself, and so is the command of the check that `bf verify run NAME` or `bf duty run NAME` runs by its name.
- The first entry that matches answers. It says what was stopped, why, who set the rule and when, and how to ask for a change.
- Whatever goes wrong lets the call through: a table that does not parse, a field the engine does not know, a gate that cannot be looked up, too much time.
- It stops what matches, and not a worker that looks for a way around it. The permission modes stay the real limit.
- Only the main session, or a session it names, sets a refusal and takes it off. `bf hooks setter add SESSION` names one more session, `bf hooks setter drop SESSION` takes the name off, and only the main session runs these two.
- `--quote W` with the human's recorded words sets or removes a refusal from any session. The message is not used up by it. To set one, quote a whole sentence. To remove one, the message is newer than the refusal, and the quoted sentence holds a word of taking off right beside its name ("Take H-1 off", "Drop H-1", "H-1 can go"). The words are `removal_words` in the policy, English ones by default: "drop ..." stands before the name and "... off" after it. A project adds those of its own language there; a policy with no such line has the English ones, and a line of its own replaces them once the human asked for it. The engine reads the whole message, whatever is quoted: it takes off no other rule and holds no question mark and no word that can mean no, not yet or only in part. So "H-1 is no longer needed" removes nothing. An answer in a question box takes off only the rule that the answer itself names. A newer message that names the refusal, or answers a question that does, and would not remove it by itself, stops an older one. A duty is named with the word duty or rule beside it.
- When the engine cannot tell the caller, a refusal is set or removed all the same. `bf hooks list` says so, and a removal shows on the checklist of the lead, until a day after a lead saw it. So does what a session under another set or removed with `--quote`, with the words.
- Every refusal set or taken off is a line of the workspace log, and `bf ledger --json` lists them under `engine.rules`.

Two notices are built in and block nothing. A push or a release command gets a reminder to check for leaks. A command that makes a worktree, a clone, a large copy or a build in a new place gets a cleanup reminder. `bf sync` has two more, described there. In a session of an old run only the reminder about leaks is shown.

## Known limits

What the engine cannot see or stop, in one list. The rule file that the installer writes (`.claude/rules/factory.md`) forbids posing as the human, running the hook commands and passing on the key. Claude Code's own permission checks are the guard for that rule.

**Words that pose as the human**

- A script file that takes up a session and passes words to it is not read by the guard, and those words are recorded as the human's.
- A script that types into a false terminal, or a tool that types into the window of an app, cannot be told from a human. Of such typing the guard refuses only the command of the absent flag, and only from the tools it knows.
- The brief with which a script starts a new session counts in that session as a message of the human.
- A payload of the human's message that is sent to `bf human-turn` again counts as a new message when other words came between or more than 3 seconds passed. So an old yes can approve a gate that was opened since, and an old message can set or clear the absent flag. Only the guard stands before it, which refuses a plain call of `bf human-turn`.
- Typed words count only when Claude Code's transcript has a line with `origin.kind = human` for them. `turnOrigin` and `promptSource` alone prove nothing: the summary of a conversation and what Claude Code goes on with by itself can have them. The transcript is read when the words are used, so a line that is written after the prompt hook ran still counts.
- A message is refused as not typed when a line of it is marked as sent by a session, or as written by Claude Code itself. A message in the middle of a turn is refused too when its line has `mayNotBeTyped` or `textNotTyped`, as a comment on an artifact has. On a message of the human that starts a turn these two refuse nothing, because answers that were typed can have them. `mayBeFromLink` and `hostSaysNotTyped` refuse nothing anywhere.
- A comment on an artifact that starts a turn may count as typed, and one that comes in the middle of a turn does not. What the Done button of a question page sends is the exception: it counts at either time, for everything but a gate. What the buttons on the page of a gate send counts at either time for that gate. The main session is told to ask for the yes in the chat when a message says that it came from a comment.
- No line of the transcript says who wrote a comment, but the thread does, and a press that is taken from there has the mark of the owner. Whoever can edit a question page or the page of a gate can press its buttons, or send a comment with the same first line, and the engine takes it for the human's word. Only the session can see in the comment thread who wrote it. A script on the page could send one too. So both pages are kept to the human alone.
- When the human pastes such a message and writes a no below it, the answers in it count all the same. The engine shows the line, and the session has to read it. Only an older yes to a gate is taken back by it.
- A press of Done was seen in the middle of a turn. One that starts a turn is read the same way, and no line of one has been seen yet. The buttons of a gate send in the same way, and no line of a press on them has been seen yet.
- A message is refused as well when the transcript has no line of it, or only lines without a mark or with an `origin.kind` that the engine does not know. The way out is to ask the human to say it again in the chat.
- Claude Code marks typed messages from version 2.1.181 on, by a measurement in a terminal: 2.1.179 does not, and 2.1.180 was never published. In an older version the engine cannot tell a typed message from others, so there only a mark that says "not typed" refuses one, and `bf doctor` says to update. A version that no line names counts as one that marks.
- The transcripts are looked for below `transcript_root` under `[human]` in `factory/policy.toml`, and in each other folder that the prompt hook was told of on this machine. The guard does not protect such another folder against writing. When no transcript of the session is found, no typed word counts, and the refusal says so.
- A message that was recorded without a session id has no transcript, so its words do not count. Claude Code always sends one.
- An answer in a question box has no line of its own and counts as recorded, unless a line with its id says otherwise.
- Every line of the transcript with the id of the message and its words is asked, and one that says "not typed" wins over one that says "typed". A line with the same id and other words says nothing. The summary of a conversation and a line of an agent can refuse a message, and never show that it was typed.
- A message that waited while Claude worked has a line without an id, or with another id than the prompt hook was given. It is known by exactly its words, when no line with its id and exactly its words decides. A line that only has the words among others does not outweigh it. When several lines have exactly the words, the last one decides. Several that arrived as one are known by their whole lines.
- When Claude Code writes several waiting messages as one line, in another form than one below the other, they have no line of their own and are refused. The way out is to say it again.
- No line is found for a message that the transcript holds with other forms of its letters, and where the line cannot be read. Other line ends and spaces make no difference.
- Words that the human typed can be refused, and the way out is to answer in other words, or with the name of what they approve:
  - when the summary of the conversation or a line of an agent has the same words and a mark that says "not typed".
  - when a message of a session or a comment has the same words and came after the human's own, which waited.
  - when Claude Code marks the human's own line with `promptSource = system` beside the marks of the human.
  - when the prompt that runs is a message of a session with exactly the words, and the human types them in the middle of that turn.
  - when two typed messages arrive as one line, and one of them is a whole line of the prompt that runs, which the human did not type.
- Words of a session can count as the human's:
  - when their own line is not there, and the human once typed the same words, or a message with them as whole lines.
- The engine does not judge what a sentence means. A "no" that holds none of the policy's `refusal_words` can be taken as a yes, so add the missing word to that list. No word of approval is asked for, so the engine does not catch "What a nice day.": Claude must not quote them as a yes.
- A message that holds both an approval in a sentence of its own and a refusal in one of the phrases under `flowcmd.word.refuses` approves, as "OK. I approve nothing." does. A future approval approves already beside an approval in the same sentence: "OK, I will approve it tomorrow."
- A refusal in other words than those is not caught, such as "The plan is denied, sorry.", "I would have approved it a week ago." or "Good grief."
- Where a message is read line by line, a no is missed that stands in the line of another point and speaks of the entries in words the engine does not know, such as "3: B. I am not convinced by this page." So is one that names an entry by its subject, as in "The footer: not now."
- The answers to a numbered question are not looked into further: "3: not before Monday" is about point 3, also where the human meant all of it. A no that names a subject is about that subject: "3. The launch is not ready" holds no entry back. The output prints such lines under "These lines were not counted for any entry. If one of them takes an answer back or asks to wait, undo it now and ask." If no line does that, the session goes on without a question.
- An answer without a word of refusal is taken as a yes, as in a message of one line, such as "D-1: ask the finance team."
- "The list was seen" with `--seen` alone is not held back by a no in the line of another point, unless that line speaks of the list or of all of it.
- The other way round, a plain yes in such a message can be left open or refused, and the human has to say it again:
  - a harmless word of refusal in its own line, such as "D-1: B, no backup needed" or "D-1: no idea what that is".
  - a loose last line that holds such a word, unless it is indented or a note with a condition, such as "Note: if it gets slow later, tell me".
  - a numbered line about something else that holds such a word and names no subject near its start, such as "3. Lunch on Friday, not Thursday".
  - a line above the answers that holds such a word and also "first", "later" or "these", such as "The mail can wait."
  - a line about another point that holds such a word and also "everything", "the list" or "all of them".
  - "5: later" for a point 5 of its own, when the command keeps a range with D-5 in it and no other point has a number.
  - an answer that ends with a question, such as "D-1: keep, right?", and a message whose last line of its own is a question.
- A picked answer is read without its question: "Drop RP-1", picked under "What should I not do with the rules?", closes the proposal RP-1 with `--decline`. Claude writes both the question and the answers. The line of the message in the log keeps the question beside the pick, and the output of `bf word` shows both.
- At a gate a picked "Yes" still covers a removal when its question keeps the promise in any but the plainest form: "Approve the plan with the printing?", "Approve the plan, and keep the printing as it was?", "I keep the printing. Approve the plan?", "Should I keep what the page shows as gone?", or in another language. The answer of `bf word` names what went, so that the human can take it back. A question that asks for another change beside the gate, such as "Approve the plan, and rename the button?", approves the page as it is.
- When the quoted words name no id ("Keep the Friday rule.") and the rule was written in other words into another file than its proposal is for, a later "I do not want RP-1." does not stop the verdict on that file. Nothing says that the two are the same rule.
- A later message that speaks of a proposed rule without its id, such as "Drop that one after all.", does not stop a verdict that was asked for before it. Only an id with a dash, one space or nothing between its two parts counts as one: "RP-1", "RP 1" and "RP1" do, and "RP-2 and 1", "RP #1", "RP-01" or a range such as "RP-0 to RP-4" do not name RP-1.
- `--change` and `--keep` count every list of an engine up to 0.1.11, also one of a session without the human. Such an engine writes no line when the human's own session prints the same after it, so a refusal would take away a yes that is right. In one order such a yes is refused all the same: a newer engine listed it first for a session without the human, and the older one printed it after that in their own session. `bf next` and a new message settle it.
- `--seen` does not check that the quoted words say the list was seen, except for a proposed change of a rule file, which closes only on words that say so and nothing else about it. "What a nice day." closes the other entries that the list had shown. Another message since the list holds back only a rule (`RP-...` or `RC-...`) that it names by its id, written "RP-1", "RP 1" or "RP1". The name of a file that was changed by hand counts too, but only in a message newer than the quoted one. A looser spelling does not count.
- A proposed rule (`RP-...`) that a newer message names only by the name of its file is still closed by "the list was seen". Only a change by hand (`RC-...`) stays open then.
- A yes to a gate that asks for a change in words the table does not know still approves it. Claude must not quote such a yes. The rows marked `l` in `crates/bf/tests/fixtures/gate_change.txt` are known. The kinds are:
  - "but" or "please" with a verb that is not in the table: "Yes, but use euros.", "Yes, make it blue."
  - "but" with a remark: "Yes, but the chart first.", "Good, but the footer looks odd."
  - a yes that waits for something, with "when", "after" or a condition in other words: "Good to go after the wording is cleaned up.", "OK if show says 2."
  - a wish with no part of a page such as "title" or "section" in it: "Yes, and I need a search box.", "Approved. Blue would be nicer."
  - a complaint: "Yes. The third section is hard to read."
  - a yes to some parts only that names none by its id: "I approve sections 1 and 2."
  - a question behind a yes of its own: of "Yes. Can we call it Orders?" the "Yes" alone approves.
  - other languages, but for a few verbs of German, French and Spanish.
- A plain yes that holds a verb of change or a condition is refused, although it may only restate the page: "Yes, add the login page.", "Yes, remove the old code." and "Yes, if the price stays the same." By its words nobody can tell it from a request. The refusal names the words, and "Approve it as it is." approves. The rows marked `r` in the same table are the known ones.
- A sentence that the words do not read as a no takes no yes back, such as "This is wrong." The other way round, a harmless sentence with a word of refusal takes a yes back that is not recorded yet, such as "I will not be here tomorrow." or "Don't forget to update the changelog." The human has to say yes again.
- An engine from before this rule passes over a no that is recorded in the log, so an older yes still approves on a machine that has one.
- A no to a page that reaches this machine by a sync after a yes was recorded here does not take that approval back.
- Any message without a word of refusal and without a change approves what the command names: "What a nice day.", "Yes, drop RP-1." and "OK, decline RP-1." with `--gate` approve the gate. The engine shows the message with the approval, and Claude has to quote words that are about the gate.
- The words that `bf check security aside --quote` takes share one word with the finding or stand behind a text of the session that does, so words on something else can pass. The engine keeps the message with the decision, and Claude has to quote words that answer this finding. In another language, or where the session described the finding in other words, the id has to stand in the question or the answer.
- The same command reads the words of a finding by lists, no grammar. An answer that the lists do not know, such as "It is a test token.", sets the finding aside when it is quoted for that, unless it holds a word of refusal and no yes, or was picked and holds such a word. "Later is not ok." says that it may not wait. Claude has to quote only words that let the finding wait.
- Except for a finding, a bare yes is held against the way its question was put only when it was picked and the whole question asks for the opposite in the words of the lists. A typed "Yes." to such a question is taken when Claude quotes it, and so is a picked one after "May agents push?" for a rule that refuses the push. Claude has to ask so that a yes means the command.
- A no that the lists do not know is taken as a yes, or as the order, when Claude quotes it, such as "Det går inte" or "Good grief.": Claude reads the whole message first, and asks in a question box when a short answer could be a no.
- An order that begins with a yes and is a known no without it, such as "Yes, never." for a rule or "Yes, stop it." for archiving an intent, is taken as a no and has to be said without the yes and in full, such as "Never push." or "Archive shop." The refusal gives such a sentence for archiving, unless the name itself reads as a no. Where another intent or space has the same name, it names the kind and the space.
- "No, use two tables." still counts for `--redo` and "No, a new one." for making an intent when Claude quotes them, because they can be the order.
- A no takes a yes back only before the yes is recorded, and only in the session of the yes. Once a gate is approved, "Stop, I do not approve this." changes nothing in the engine: Claude has to open the gate again.

**Commands that the guard does not read**

- The content of a script file, and a command that code puts together.
- A path to the log that program code holds in a variable, a file object or joined parts, as in `p='factory/log/x'; open(p, 'w')`, and a bare name beside the folder that a call is given to work in. The guard refuses a path that stands in the common calls that write, delete, move or copy a file or start a program. A call whose name does not say that it writes, as in `numpy.save('factory/log/x', a)`, is not seen, and in a call that the guard does not know only a full path counts. Any full path to the state folder in code is refused.
- A path to the log that code gets as an argument, although the line writes it out: `python3 -c CODE PATH`, and the files that `find -exec` or `xargs` hands to code.
- A call inside an f-string of Python, as in `f"{open('factory/log/x', 'w')}"`, because a text of Python is read as text.
- A path that stands behind more than 16 KB of text in the same call.
- The other way round, a node script that only quotes a call such as `execSync("rm factory/log/x")` in a text is refused, because the guard cannot tell for sure where a text of JavaScript ends.
- A command line in which the name of the engine itself comes from a variable that the line does not set, or that `eval` takes from one.
- A subcommand in a variable that the line gives one value in plain words and another by `read`, `printf -v`, a wildcard or a changed `IFS`.
- A search from above the state folder whose filter has no letter and no digit beside a variable that the line does not set, as in `find ~ -name "$X" -exec cat {} +` and `grep -rn --include="*.$EXT" x ~`.
- `tar --exclude='$HOME/.local' $HOME` with single quotes, which leaves nothing out: the guard does not see which quotes a word had.
- A path below an open folder, as in `/dev/fd/3/log/x`, when that folder is another one than the folder of the command.
- An exclude that stands as the value of an option the guard does not know to take one, and a filter with a named class, as in `-name '[[:lower:]]ey'`.
- The path of the key when more than its beginning comes from variables or from other commands. The end of a path whose beginning the guard cannot read is compared as it is written, so `$D/blackfactory/*/ke[y]` and `$D/BLACKFACTORY/x/key` run. So does such a path below the home when this project's state folder lies somewhere else. What closes a path that the guard knows compares without regard to case, and such a guess compares as written.
- A copy of the engine under another name that is found through `PATH`.
- A path to the log through a variable that the line does not set, or that was set from `$PWD` before the line changes the folder.
- Paths that only another command prints, as in `find ... | xargs rm`, a `while read` loop behind a pipe or `rm $(...)`, and paths that reach a command through `set --` or through `CDPATH`.
- A command that takes a folder above the state folder whole through a rare option, a pattern of another shell, a function, an array or a link made on the same line.
- A command that a line hands to `bf` for another project than the one of the session, in `--command` or after `--`, when the line names the folder of that project with `?` or `[..]`, calls `bf` through `xargs`, or goes there by a relative path from below the top of a linked checkout.

**What a session can still do**

- The notes on the last watch and on the scheduled task lie in the state folder of one machine. A cloud machine that is rebuilt empty has lost them, so no line says there that the watch is gone. The scheduled task still wakes the session.
- `bf job show` and `bf pulse` tell who the lead is by the session alone. An agent that reads a job after the watch is gone can get the line "No watch runs", and the lead then hears of it late.
- What was read of a job is kept for each session, in the project's `.bf` folder of one machine. So a session that opened the job's file without `bf job show` is not told that its text changed, one that edits a job it had read is told of its own edit, and the agents of one session share what was read.
- On a machine without the project's key the guard names no caller, so an agent there gets the sentences for a lead in `bf next` too.
- A rule that the human declined, or still has to answer, can still hold for one intent when the words are changed, when an item of kind `rule` is written by hand into a record of the intent (such as `rules.md`), when the text is the new one of a proposed `--change`, or when the rule stands in the new text of a whole file proposed with `--new`. It then holds at once and shows on the list for the human, without a word about the proposal.
- The engine does not notice that the lead took a rule out of a record without the human's word. The entry leaves the list with it.
- A session can break `factory/config.toml` or move the logs away. The guard then sees no project whose state folder still has to be made again.
- An agent can move the session it works in with `bf space use NAME --quote W`, when the human's recorded words fit. The session then works on no intent until it is tied again.
- A program that reads its own environment sees `BF_PROJECT_KEY`, and the guard has no rule for it.
- An unrestricted shell under the same account can reach the state folder.
- Claude Code's sandbox is not supported beside this harness yet, so leave it off. The harness's deny rule then hides the state folder from a sandboxed `bf`.
  - Where the key is the file in that folder, the sandboxed `bf` works as on a machine without the key and never writes the guard table.
  - Where the key comes from `BF_PROJECT_KEY`, it builds its state again in an empty folder at each command. It writes a signed guard table that goes on from the number of the last one and still closes the transcript folder that the last signed table closed and the policy still names. It lacks what only the hidden folder holds, such as which session is tied to which intent, and `guard.allow` falls back to its default when nobody was recorded asking for it, until a `bf` outside the sandbox writes the table again.
  - Never run `bf init --new-key` in such a sandbox: it signs with a new key that is gone with the sandbox.

**A command disguised as another's**

- The engine trusts the main session. It does not defend against a main session, its agents or another session that disguises its own commands. The rule of the harness forbids that, and the engine does not detect it.
  - On a machine with the project's key, a command that checks its caller refuses a plain call by another. [architecture.md](architecture.md#2-principles) lists these commands under P10. Other commands do not check which session or agent calls, and those that act on the human's word check the words.
  - An agent can take off a rule of the lead through `xargs` or `find -exec`, as in `echo H-1 | xargs bf hooks remove --why x`. The engine does not know who calls there, so the removal counts, and it shows on the lead's checklist as taken off by someone the engine could not tell.
  - A call that the line does not write out has no pass: one through `xargs`, `find -exec` or `cargo run`, in a script, or with the engine's name or the subcommand in a variable, as in `for a in remove; do bf hooks $a H-1; done`. The same holds for an id or token in a variable, but for `bf hooks`, `bf duty` and `bf rule propose`. It can take the pass that another caller has for the same call at that moment. With no pass there, a command that needs one is refused, and a command of the lead runs with no known caller.
  - A call whose token only the shell knows, as in `T=..; bf verify record --token $T --file F`, gets no pass and can take the one that the guard files while it is under way for another caller of the same session with the same command and token: with `bf verify record` the record then stands under that caller's name, and that caller's own call is refused.
  - A script that hands `bf guard` a made-up payload gets a pass under any name, so it can record as any agent.

**What a record does not prove**

- When a rule file ends in a code fence or a comment that is never closed, a proposed rule that the human asks for is written into it. The engine then does not count it as in force, and the proposal stays on the list. The fence or the comment has to be closed before the heading `Added rules`, which is a change of the rule file like any other.
- Taking a log that does not verify starts many git processes, and on macOS that costs seconds. On a public CI runner one such test took 6.0 s on macOS and 0.67 s on Linux, where 200 starts of `git --version` took 1.43 s and 0.27 s. What makes up the rest of the gap is not known.
- In a clone without old contents, the "no" of a machine without the key on another branch can name lines that the state branch does hold.
- The printed commands that lead to the state branch fail when another working copy has it checked out, when a file that git does not track is in the way, or when git knows no name for the commits. git says which it is, and nothing is lost.
- A sync that is killed while it writes the joined logs here can leave one log joined and another one not. The next sync joins them. When the remote moved in between, a number in one log that names a line of the other can then be wrong.
- What was told of a log ends when the log, its head or its versions in the remote's history change, and then it is told again. Lines that the engine itself writes behind it do not count as a change.
- A clone that lacks older versions of a damaged log gets the command that fetches them, and no taking before that. When the remote itself does not have them, or cannot be reached, the log cannot be taken in that clone. Another clone can take it.
- A yes for the first push is told by the approval words of the policy and a short list of words that may stand beside them. In another language the human picks the answer, or types the word and the address alone.
- A machine without the key takes only typed words for that yes. It finds the key of the project in the usual state folders of the account, and in no other folder.
- Before a first push the sync fetches every branch of the remote once, which can be long in a big repository.
- Moving the state to another remote tells nobody on the one before. The sync says so.
- An engine from before 0.1.5 does not read `state_picked`, so it sends the commits of a picked branch and lists them.
- A new clone that begins on the branch before a move may first print a command that switches to the new one.
- A no to the first push is kept on the machine where it was said, and no other machine knows of it.
- A no follows an address to another spelling of the same host and path. A host alias of the ssh settings, a mirror on another host and a repository that was renamed are other places to it, and where the records lie on the branch already, a sync goes on there without a question.
- Two servers on one host that differ only in their port count as one place, so a no to one holds for the other.
- A no is not seen when the key comes from `BF_PROJECT_KEY` and `BF_STATE_HOME` names another folder than the one it was noted in.
- After a no and a later yes to another branch, the branch before is not told, so machines that work with it need the command that the sync prints.
- Where a push goes to another place than a fetch asks, no new branch can be made for the records.
- An address that a `bf` before 0.1.5 pushed to, and that no fetch asks, is asked about once when the fetched remote does not hold the records on that branch.
- A cloud session that may push only its own branch is asked about the first branch, about `factory-state` and about its own, one after the other.
- On a machine without the key that stands on another branch, a yes to `factory-state` sends the first push, and the same sync then ends in the "no" about the lines that the new branch lacks.
- The question counts only in the words that the engine prints, so a question box in another language gives no yes.
- When a log is damaged, the engine looks for a good version in the newest 50 versions of the remote's state branch. The "no" says so, and `git log` lists the older ones. A log that was sealed under an older key gets a command that brings back a version which this key does not confirm either.
- Somebody who may push to the state branch, and has no key, can still find a form of its history that a new machine takes for whole or that stops it. A machine that already works with the key notices a changed log at its next sync.
- One such form is the factory moved to another folder together with a shortened log: only the history of the folder where it lies now is asked.
- Many pushed versions of a log with lines that the key did not seal make the rebuild of a new machine slow. The hook at the start of a session then leaves it to the next command.
- The message of a rebuild and `bf doctor` name the left-out lines of ten versions and count the rest.
- After a new key nothing tells a real old word from a made-up one that lay in the log already. What was decided on either stays. When the new key was made by an engine that did not note the logs of then, the old lines are taken out with the taking.
- A line that was sealed under an older key looks like one that nobody sealed. When a machine that made a new key did not know it, a new machine names it as left out and does not stop.
- Two damaged versions of a log, pushed with plain git, can each lack good lines of the other. The "no" then prints a command that brings back one and next the other, in turn, and the human sees the same two commands again and again. Somebody has to bring the lines together by hand.
- A plain yes in other words, such as "Yes, I approve the log.", takes no log. The human sees the sentence that does, and writes it.
- A receipt proves what its command ran, and nothing about code that the command did not run.
- A script that a check runs ends as its last command does, so one that pipes a failing command into another can pass.
- The page of a gate shows the command of a check and not what is in its script. The one who built the thing may have written the script. The page says when the script changed after the check was registered.
- The main session asks for a verification and also chooses its checks. What stands against a weak check is the verifier, who may refuse to pass on it, and the page.
- `bf check add` finds only a text that is given to a shell it knows. `python3 -c`, `perl -e`, `awk` and `busybox sh -c` take a text too. The page shows it as part of the command.
- A path outside the repository inside a longer word of a check, such as `--config=/tmp/x` or `a/../../x`, is not found.
- `bf check add` is on no allow list, so Claude Code asks before it runs and shows the command. In auto mode there may be no prompt at all. The page of the final gate shows each registered command with who registered it.
- A duty runs its check in the folder of the worker, who can edit the script that the check starts. The receipt counts for those files only.
- An old commit of a branch that the trunk does not hold is not found: `gate open` compares with the trunk alone, and work on top of the verified commit may be meant for later. The line that names the jobs tells of it where a job names that branch.
- Where the trunk is not in the clone, or the clone is shallow or damaged, a final gate can open on an old commit. The page says that this could not be checked. Fetch the trunk with its history, and open the gate again.
- A trunk that moves between the opening of a final gate and its approval takes nothing back: the approval is about the commit that the page showed. The answer to the approval says so when the trunk of this clone has gone on.
- Whether a job's work is in the verified commit is read from its commits. A squash merge, a rebase merge and work that was dropped read the same as work that was forgotten.
- A hand-back knows the branch of a job as of the last fetch. What was pushed from another clone since is not seen, so read the commit in the line.
- A session that no log places under another counts as a main session, so it can register a check. The page names who registered each one.
- The checkout of a verification is fresh and the machine is not. A check still gets the caller's `CARGO_HOME`, `RUSTUP_HOME` and `TMPDIR`, the policy's `env` list and the home folder, and a cache or a tool there can change a result.
- That checkout has no branches and no remote to fetch from (in a partial clone it shows the name `origin`), and nothing of the project lies beside it, so a check that reads `../` or a branch by its name fails there.
- Of git's settings for files (filters, line ends, ignored files) it knows those of the repository itself. Files behind a filter of the person's settings come as they are committed.
- An older engine calls the receipts of this one badly sealed. A verification under way while the engine is updated needs its runs again, and its checks have to be registered. An older engine takes a duty that names a check for one that any command proves. It still runs a command of the verifier's own and can open a final gate on it, so update every machine first. It stops at a sync that has to move a line about a check, because it does not know the kind.
- The engine cannot know who wrote the code. The record says who verified.
- An edit of a rule file by hand, made after a turn that the human cut off and before their next message, goes back like an edit of the session and is kept as a proposal.
- With two sessions at work: when one gets a new text of a rule file accepted during a turn of the other, and the human puts the old text back by hand before that turn ends, the end of the turn takes this for its own change. The accepted text comes back, the human's edit waits as a proposal, and that session is told that the change was its own.
- A rule file held an edit by hand when a turn began, a new text was accepted in that turn, and the turn then put the edit back. The file keeps the edit, and the end of the turn says nothing. The list shows it from the next turn on.
- A rule file that is a link is read through it, but a sync does not look for a change of the file it leads to.

**The printed way back to a whole log**

- When a log is deleted at the tip of the remote, the printed commands end each time with git's "pathspec did not match", and the machine stays a reader until somebody restores the file by hand.
- When the commands are stopped after their push, their working copy stays below `.git` and nobody is told.
- When that working copy was removed by hand, or its folder is no working copy, the printed command ends with exit code 128 each time, and `git worktree prune` or removing the folder should help.
- When the remote moved, git rejects the push, and the same command is printed until a `bf sync` or a fetch has run.
- When two logs have to come back, the commands are run once for each, and on a machine where git has no name for the commits git says what is missing.
- A commit hook of the repository runs in that working copy, and what it stages is pushed with the log.
- With a slash in the remote's name the printed push names a wrong branch and fails each time.
- A pushed tag named like a short commit id, or like `origin/main`, makes a printed command take the tag, so a shorter log can come back or nothing moves, and the same "no" returns.
- A backtick in a branch name breaks the marks around a printed command, so only half of it may be copied.

**Logs, syncs and rule files**

- When a workspace goes on with a state branch that shares no commit with it, a text that was set back here to an earlier one can be overwritten by the later text of the remote. The text from here stays in the history.
- When it does so, a file that was deleted on one side only comes back, because nothing tells a deleted file from one that the other side never had.
- No sync sends the `.gitignore` of a workspace by itself. When the workspace was never committed before its first sync to a remote that holds only a README, or when the state branch it goes on with has no such file, it stays untracked here and never reaches the remote.
- A machine without the key that cloned the older form of a log is refused by each sync after the way back, which says that the log on the remote no longer begins as before.
- A receipt or a kept file that was changed or removed before any commit held it is not found by a sync. The final gate names it, but for a removed receipt that was the last of its row, that no commit held and that no line of the log names, such as one of `bf duty run`. Neither is one that a sync carries no files for, because another branch is checked out, nor one that a commit made elsewhere changed on the remote.
- `bf log --bring-back` does not bring back records, the ledger, kept evidence, the outputs of runs, receipts of a machine without the key, or a factory that no commit held at all and that `git clean` removed whole.
- After a reset to a commit older than the last one, the lines in between are in no copy, because a commit held them. Nothing fits until that commit is checked out again: `git reflog` names it.
- After a taking that no commit holds yet, a reset brings the log from before back. Where the taking left the committed lines as they were, as with a log that was only shorter, the rest comes back. Where it sealed one of them anew, the new lines do not go on from the old ones, and the human takes the log again.
- A line that is written behind a broken log of an intent, which only messages of the human and the absent flag are, gets no copy until the log verifies again. A reset before that loses it.
- When the last line that the head counts is in no copy, as after an older engine wrote it, no line comes back, also not those before it. What is said of the log names the copy that holds those, and a taking keeps them.
- When a process is killed after it wrote a line and before the head counted it, a reset takes that line away and no command misses it. It lies in the copy alone.
- A receipt comes back by its seal alone, whatever took it away, also one from before a taking, and then it counts as it did before.
- Without the state folder nothing says how long a log was, so no command names missing lines and none come back.
- A line that a process was killed over, between the log and its copy, gets its copy with the next line.
- A copied line that was once pushed stops each new machine, which says that lines stand in another order or more than once, until the human takes the log.
- After the printed `git restore` on a machine without the key, the log is behind its state folder once the key returns, and `bf` says that it does not verify until the kept copy is put back or the log is taken.
- When that log was committed and the remote moved, the sync after the printed step stops with "Both sides changed" on the log and asks for `--solved`.
- A rule file whose name is not UTF-8 is not taken back, and the sync ends with git's own error until the file is renamed.
- The page of a gate shows an edited policy whole, however large it is. One of many megabytes can make the page too large to publish, and the gate is then approved only after the policy is shorter and the gate is opened again.

**Keep**

- A Keep in the same message as another word of refusal, such as "Keep RC-1a2b3c4d, and redo D-1.", is refused, and the human has to say the Keep in a message of its own.
- A change of a rule file by hand is accepted on "Keep RC-1a2b3c4d", on "I approve the change of CLAUDE.md" and, while the new text stands in the file, on a typed message that says "Keep CLAUDE.md." and nothing else. Every other sentence is refused, such as "Yes to CLAUDE.md" or "Keep CLAUDE.md as it was", also where the human plainly means the new text. No judge reads a Keep, so the engine asks once more rather than guess. "Keep CLAUDE.md." is refused too for a file that was deleted by hand and as a picked answer.
- "Keep CLAUDE.md." after an earlier yes does not turn that yes around when the change stands in the file and the list had shown it before those words. Once the change is out of the file, it does.
- When a change by hand was taken out of a rule file and the same text is written back outside a turn, an older "Keep CLAUDE.md." counts for it again, also when a later list no longer held the change, when the human said "Put CLAUDE.md back." before it, or when it stands beside an older yes.
- `bf space show` and `bf doctor` tell of a file in the folder of a space whose name is not UTF-8, or holds a backslash, with a changed name: "?" signs or "/" stand in the place of what cannot be shown.
- Of a file that the engine takes out of the folder of a space it keeps the bytes, and not the permissions and times.
- `bf space edit drop` removes the edit copy with everything in it and keeps no text of it, also of files that no list had named.
