# Black Factory architecture

This is the design of record, for agents and for anyone who wants to know how Black Factory works. It describes the one flow the engine has. Section 12 says what is not built.

## 1. What it is for

Black Factory is a small engine, `bf`, and a set of instructions for Claude Code. The human says what they want. Claude plans and orders the work itself. The engine is Claude's own checklist: it remembers the few things that must stay honest, so that no session, conductor or agent forgets one along the way.

Why this shape: current models plan well on their own. Strict steps and guards slow them down and drift from what the human wants. What the human needs is a result that is reviewed, tested and verified against their own rules. So the engine keeps six things in code, says "no" only to its own acts, and limits nothing else.

There is one flow. No older flow runs beside it.

## 2. Principles

| # | Principle |
|---|---|
| P1 | **The human's word is recorded, never inferred.** Only what the human typed in the chat, or picked in a question box, counts. A message from another session, a note of the app, the text of a hook, the report of an agent and a mark on a page never do. What the human picks or writes on a question page and sends with Done counts as typed, so that they never answer twice. It approves no gate: that is done in the chat, in a question box or with the button Approve on the gate's own page or on an article that was recorded as its page. A press also counts when the session reads it in the comment thread of the page, because in the cloud it reaches an idle session in no other way: the engine takes it from the answer that the platform gives the hook, and never from what a session says of it. The risk: whoever can edit a page can send such a message. |
| P2 | **The engine limits no edit and no command.** Claude may change records, policy, instructions and rules. Claude Code's own permission checks and auto mode are the layer against deceptive behaviour. The one edit the engine takes back is a change of a rule file that the human's words did not ask for (section 3, point 2). The guard closes only the engine's own log, state and keys, and the ways of posing as the human (P10). A lead may put something off limits for the sessions and agents under it (`bf hooks add pre-tool --refuse`). That is a rule of the lead, and the engine sets none. |
| P3 | **The engine says "no" only to its own acts:** opening a gate, recording a verification, calling an intent finished, and a hand-back that lacks a firm duty and gives no reason. The lead sets such a duty, the engine sets none. Everything else it offers is a tool Claude may use or leave. |
| P4 | **What can be data is data.** Records, page data and the ledger share one text format. Claude writes them in any shape and edits them whenever it wants. Every record exists as data for agents and as a page for the human, and both are built from the same data. |
| P5 | **One function decides.** Every rule of the six things lives in one module that reads no file, clock or network. Commands, status, checklist and pages show what it says. The kinds of step the engine asks of the human come from one registry that `bf next`, `bf status`, `bf waiting` and the pages all read. |
| P6 | **A refusal teaches.** Every "no" says what, why, the steps to take and how to check. A plain input error names the place and is no rule. A refusal is never weakened to make a test pass. |
| P7 | **Hooks are cheap.** An event with no entry costs one small file read. Nothing that runs per tool call calls git or touches the network, and only the guard starts a second process: it judges in one of its own, so that a judge that fails or hangs ends in a refusal. A hook waits for a lock only for a part of its own time limit, then answers nothing, so the harness never kills it. The hook that records the human's message writes it first, as one sealed file in the state folder, and only then does anything that can wait. |
| P8 | **Speed is tested, not promised.** Each class of command has a budget. |
| P9 | **Every word a human reads is in the strings files.** There is no copy in code as a fallback. The files are merged at build time, and the build fails for a doubled key, an empty text or a missing key. A missing key gives an empty text, never other words. |
| P10 | **The sessions are trusted, and mistakes are guarded.** The main session, its agents and other sessions are trusted. A command that checks its caller refuses a plain call by another, on a machine that has the project's key. A disguised call is not defended against: the rule file of the harness forbids it, and [engine.md](engine.md#known-limits) names it. What stays guarded is the human's word, the sealed log, the state folder, the keys and plain direct mistakes. Nobody may pass words as the human, and a gate may be approved only by the human's own word on a machine with the key. The guard reads a plain line and refuses a plain mistake in it. What it cannot read plainly runs, with the exceptions below. Section 12 says what of this is not built. |

**Plain.** A line is plain when the program, the subcommand and the paths that it touches are written out in it. A path in full and a path with a simple `*` are written out. A path made by a variable, a command substitution, braces or a bracket class is not. In program code, a path is written out when it stands in the call that reads, writes or deletes, and not in a variable, a file object or joined parts.

**Commands that check their caller** (P10). Each refuses a plain call by the caller named here:

- `bf verify record`: whoever asked for the verification. Anybody with the token may use `bf verify run`: it runs a registered check in a checkout that the engine makes, so who runs it says nothing about the result.
- `bf check add`, `drop` and `decline`: an agent, a session under another, a session that was named to set rules, and a caller that the engine cannot tell.
- `bf verdict give`: anyone but the judge agent, and whoever asked for the verdict.
- `bf oldrun ask` and `bf oldrun clear`: an agent.
- `bf oldrun read`: a session or agent that asked for a reading of the run, and an agent of the type `migrator`.
- `bf hooks add` with `--refuse`, `bf hooks remove` of a refusal, `bf duty add` and `bf duty drop`: an agent, and a session under another that the main session did not name. The human's recorded words with `--quote` let any caller.
- `bf hooks setter add` and `drop`: an agent, a session under another, a session that was named, and a caller that the engine cannot tell.
- `bf rule propose --level intent`: an agent and a session under another.

A call is plain here when the line writes it out with its id or token: after `cd`, in a loop, and behind a program that runs it as it stands, such as `env`, `timeout` or `sh -c`. For `bf hooks`, `bf duty` and `bf rule propose` it is plain also when the id, the token, the level or the text of a refusal is a variable or a pattern. A call is not plain when a program such as `xargs` or `find -exec` may add words to it, when the subcommand is a variable, or when `cargo run` starts the engine.

Other commands do not check which session or agent calls, and those that act on the human's word check the words. That holds also where [engine.md](engine.md#who-may-run-a-command) names the main session. `bf gate open`, `bf verify start`, `bf verify abandon` and `bf page set` are among these other commands.

**Refused although the guard cannot read it plainly, or whatever the line says** (P10):

- A command that needs the guard's pass and has none: `bf verify start` and `record`, `bf verdict ask` and `give`, `bf oldrun ask`, `read` and `clear`, `bf hooks setter` and `bf space edit accept`. Of these `verify start` and `record` and the three of `oldrun` stand alone on their line. While a longer line that writes such a call out is under way, the pass of another caller for the same call serves nobody.
- A line that may pose as the human, such as a call of `bf` through another program whose subcommand is not written out.
- A line that takes more steps or holds more substitutions than the guard's limits.
- A judge of the guard that fails, hangs or is late (P7).
- A guard table that was changed or put back from an older copy, and a hook payload that does not parse.

## 3. What the engine remembers

1. **The human's word.** It is what the human typed in a message or picked in a question box. Five acts count only from it, with the words quoted: approving a gate, approving changes by id, saying that the list was seen, making the judge less strict, and setting or clearing the absent flag. One message may carry several acts. The whole message is read by one rule: when it holds one of the policy's words of refusal or of putting off, it approves only the rest, only when it holds a word of approval too, and only through a command that names each id left out. The engine guesses no more of what a sentence means. The page of a gate has the buttons Approve and Reject. A press counts only for the page of the gate that is open now, which its sentence names. An article that the page tool checked against the data of the gate can be that page, with the same buttons. The engine compares hashes, so an old article, and one that was edited and built again, approves nothing until it is recorded, and it claims no more than that. A message sent with Done from a question page or an article counts like a typed one and is checked like it, but approves no gate. A no in it takes back an older yes to a gate when it is about the gate, about all of it, or asks to wait. A no to one question, entry or promise leaves the yes only in a known short form, typed or sent with Done. A press that comes as a notice without its words is taken from the page's comment thread when the session reads it, once and by the time of the comment: it knows no page and no list that came after it, but for the first link of its own page in that round, which its sentence proves, and a younger typed no beats it. A no on the page that is read after a typed yes takes that yes back. It is taken only in a session in which somebody has typed. It is recorded once, by one command (`bf word`), and the human is never asked twice. The engine checks every approval again when it replays its log, so a line forged into the log counts for nothing. What the human picks or types in a question box is a human turn too: the hook for an answered box records the answer, with the question in a field of its own, and nobody has to type it again. A message is not a human turn when the hook's payload is not a user prompt, has no session id, carries an agent mark, is a host message (a task notification, or a message from an agent or another session) or has an empty prompt. A rejected payload is logged with its reason. A quote check reads only the messages of the session that runs the command.
2. **Promises.** A promise is an item of a record marked `promise`. A gate keeps a snapshot of the promises and their fingerprints, and the human's word approves it as a whole. A yes that comes with a change, a named promise to redo included, is a no: the change is made, the page is shown again, and a new yes is needed. No yes from before that no counts. A newer message that says no, not yet or asks for a change takes back a yes that is not recorded yet, and nothing that is approved. (Until December 2026 "yes, except N-7" approved the rest. That let a change through that the human never saw on a page, so partial approval at a gate is gone.) A later edit to a promise is a difference. An edited promise needs a verdict from a one-shot judge agent: `fix` (a note) or `change` (open until the human's word covers it, with how to take it back and what a redo costs). An added or removed promise is a change at once. Work goes on while a change is open, as a marked guess. The engine says no to `gate open` and `verify start` while an edited promise has no verdict, and names the items. The **rule files** (the policy, the factory repository's instruction file, its rules folder and the paths the policy names) have an accepted text too, kept in the log. A judge says whether the human's words ask for a change. A change nobody asked for goes back at the end of the turn and waits as a proposal, and a sync carries none without a verdict. The section of the policy on the way of building is left out.
3. **The final verification.** A verification is made by an identity other than the one that asked, on the content named at the start, with one result and one proof for each promise. The engine makes the checkout that the checks run in, from the commit and from what is on this machine, so a file that lies uncommitted in somebody's folder decides a result only when the command names it. The runs of one verification share it, so that build output is made once, and spoiling it on purpose is a disguise that P10 does not defend against. The engine runs a check's command itself and writes the receipt, which is sealed and bound to the files it ran on. The command is a check that the main session registered under a name (D-35), and a receipt counts only while that line of the log stands. The verifier says which checks prove a promise and brings no command. It can ask for one, and the final page shows what it asked for and did not get. So the one who asks for a verification also chooses its checks. What stands against a weak check is the verifier, who may refuse to pass on it, and the page of every gate, which shows the commands. Where no command shows the result, an item names its `steps:`, which is the verifier's word, and the page says so. A receipt proves only what its command ran: it is as good as the check, and a check that does not run the code under test proves little. It is current while the content and the promise set are as recorded. The engine cannot know who wrote the code, so "did not build it" means a fresh identity made for the check, and the record and the final page say who verified.
4. **One design gate before the final gate.** Gates have free names and three kinds: `design`, `look` and `final`. A `final` gate opens only when a design gate was approved earlier, no edited promise lacks a verdict, no change is open, a current passing verification exists, the folder is a clean checkout of what was verified, and the trunk has not gone on from that commit with other files. Where the clone cannot tell that, the gate opens and the page says that it could not be checked. Its approval covers exactly the content and the promises that its page showed. The engine reads both again when the word is recorded. When they moved, when the checkout is not clean, when a later verification is under way or failed, or when the word leaves something out or asks for a redo, the word is recorded and covers the rest, and the gate does not count as approved. What changes after an approval that counts takes nothing back. Code written before the design gate is fine. The page of a final gate also says in one line how the security pass stands (D-37).
5. **The absent flag and the list for the human.** The engine keeps two kinds of entries: for the human (every open change, every accepted change of the policy, every proposed change of a rule file, every decision filed as important) and notes (every fix and small decision). Only important decisions go in front of the human. The open list is shown on every gate page, in the status and in the checklist. One kind of entry closes without a word of the human: one about files of an old run, when they turn out to be in a place of another intent or run or to have an answer already, and a note says why. An approval of a gate closes only what its page showed: the page says which entries a yes closes and which it leaves open, and the command that records the yes names each entry it closed.
6. **Cleanup.** The cleanup list holds everything the work put on the disk: worktrees, build folders, copies, clones, sessions, processes. Claude adds an entry, takes it off when the thing is gone, or marks it "stays" with a reason. The engine also lists git worktrees that no entry names. An intent is finished only when the final gate opened last is approved and nothing on the list is left without "stays", so a final gate that is opened again or a new entry makes it unfinished. Sizes are measured when the list is asked for, never inside a hook.

## 4. The deciding function and its nine properties

Input: the events of the intent in order, each human word with the answer of the check "is this the human's word"; the promises as they are now; the content as it is now; the judge mode. Output: a standing (design approved, edited promises without a verdict, open changes, the open list, whether the newest verification is current and passing, what is left to clean up, whether the intent is finished) and, for each act, "yes" or the reasons for "no". Each property is a plain function tested over random event sequences:

1. The final gate opens only if an approved design gate comes earlier.
2. The final gate opens only if the newest verification passed with exactly one passing item for every promise, on exactly the content now, for exactly the promise set now, recorded by the holder of its token, who is not the identity that asked. The newest is the one started last, and the verifier was given exactly those promises at its start.
3. The final gate opens only if every promise now has the human's word at exactly its text, or a `fix` verdict from the text that word covered, and no promise that word covered is missing without that word.
4. A word that is not the human's changes nothing.
5. Every open change is on the open list until the human's word covers it, and every fix is among the notes.
6. A verdict holds for one pair of fingerprints. After any further edit the promise is without a verdict again, and an edit taken back leaves no difference.
7. One human turn is recorded at most once, whatever number of acts it carries.
8. An intent is finished only if the final gate opened last is approved, on exactly the content and the promises that its page showed, and nothing on its cleanup list is left without "stays". The human's yes to the final gate ends the intent. When it had no promises, the state says beside it, in text and as a field of its own in `--json`, that nothing was checked.
9. A word never covers what came from another machine after the two logs parted.

## 5. Where things live

| What | Where |
|---|---|
| The records of an intent | Data files in the intent's `records/` folder, any depth, free names. One copy exists however many checkouts the work uses |
| The ledger | `ledger.md` beside the records, in the same format, in a shape Claude picks |
| What the engine writes | `data/` beside the records: page data of each gate, the final page data, the ledger as JSON |
| The log | `log/events.jsonl` of the intent, sealed, first line `intent.begun`. It is append-only. State is replayed from it, so a command that is killed leaves nothing half-written |
| The policy | `factory/policy.md`, a data file Claude may edit. The engine prints its text and enforces none of it |
| The hook table | Sealed lines of the workspace log, one for each entry and one for its end. A hook reads a quick copy in the state folder and no log. A machine without the key shows the reminders and runs nothing |
| The old-run state, the session ties, the current intent | Sealed lines too, each with its quick copy in the state folder |
| The accepted text of the rule files | Sealed lines of the workspace log, with a quick copy in the state folder |
| A lost state folder | Made again from the log on a machine that has the key: every seal is checked, and each log is compared with the history of the remote's state branch that the clone holds. Until that worked the machine is a reader |
| The state folder and the keys | Closed to every session and agent by the guard and the permission rules, within what P10 and section 11 say. The key is a file there, or the variable `BF_PROJECT_KEY` of a cloud machine. A cloned project with neither is a reader: it reads the records, the status and the checklist and shows sealed lines as not checked, it can add a decision or a cleanup entry that is marked as not sealed, and every act that needs a seal is left to a machine with the key. Its old receipts cannot be verified, so its checks must be run again |

A workspace holds spaces, and a space holds intents, as before. The layout is known to one component, which every other part asks for a path. The engine follows a git worktree to the main checkout, so one workspace has one record, and the worktree's own `factory/` copy is never read. A command finds its project by walking up to the folder that holds `factory/`, and a workspace above wins over a nearer folder, so a code repository that holds a `factory/` folder of its own is never taken for the project. A workspace's code repositories get nothing written into them but branches, worktrees and commits: no factory folder, no harness, no ignore entries. A repository inside the workspace is hidden from the workspace's git through the local `.git/info/exclude`, not `.gitignore`, and the engine makes no `git add` in the workspace. Every command that reads the records prints their folder, so a session in another checkout edits the right copy.

**The record format.** A title, head lines, `## section`, `### group` and items written as `- ID | kind | One sentence.` with indented parts. Sections, groups, kinds and parts are free, and a part the engine does not know is kept as text. An item is a promise when its kind is `promise` or a kind that the head line `approve:` names. A promise is known by its id, and an id is unique in the intent, so a promise may move to another file. Its fingerprint is a SHA-256 over its id, kind, sentence and every part but `state`, after trimming and collapsing white space. Reordering items or parts changes nothing. A record that cannot be parsed, or an id used twice, is an input error that names the file and the line. Claude never tells the engine that it edited a record: the engine reads the records again when a gate opens, when a verification starts or is recorded, and for the checklist.

## 6. Commands and hooks

Commands are top-level verbs: `intent`, `word`, `gate`, `verdict`, `decision`, `verify`, `cleanup`, `ledger`, `job`, `duty`, `rule`, `sync`, `cloud`, `hooks`, `judge`, `harness`, `oldrun`, and the readers `next`, `status`, `waiting` and `progress`. [engine.md](engine.md) lists them. A command of an earlier flow answers in one sentence, from one place, that it is gone.

`bf next` gives no directive. It prints what may have been forgotten: edited promises without a verdict, open changes, a stale or missing verification, a missing or older security pass near the final gate, an open list the human has not seen, a gate that waits, a gate whose page link is missing, what is left to clean up, an old run that is not migrated, a way of building that is not decided, rules worth keeping while a final gate waits, and the advisor's text of the policy. For a lead it adds a few sentences of advice: when to propose a rule, that the way of building is its own to decide, how heavy the checks are, and what wakes it.

`bf pulse` says in numbers how the build is doing: what landed and how much of it in each of the last hours, what is finished and did not land and what that waits for, what waits, the longest wait, the checks and since when nothing moved. It writes nothing and judges nothing. `bf watch` is the pulse, waiting in the background until a slow place shows or, unless something else wakes the session by the clock, its time is up, so that the session that started it is woken. A watch that was stopped from outside wakes nobody, so the engine says in one line that it is gone. The session names with `--wake` what ends its watch: a slow place and the time, or a slow place alone where a scheduled task of the harness wakes it by the clock.

A rule lives at one of three levels. A rule of the factory holds for every space and intent, and stands in the policy, the instruction files or the rules folder of the factory's repository. A rule of a space holds for the intents of that space, and stands in the space's one rule file, `rules.md`. A rule of an intent holds for that intent. An accepted space rule holds over a factory rule in its space. An intent rule adds to both and overrides no rule the human accepted, unless the human asked for that in words. The engine looks for no contradiction.

A rule for the factory or a space is proposed with `bf rule propose` at any moment, and so is the change or the end of one. The proposal changes no file. It comes into force only when the human asks for it and the judge finds that their words do. A yes to a gate does not answer it: the proposal stays on the list, and holds up neither the gate nor the work, until a plain no to it, a message that says only that the list was seen, or a verdict. A rule for one intent is set by the lead and holds at once: a limit, a duty, or an item of kind `rule` in the records, which shows on the list for the human. The rules of an archived space stay accepted and reach nobody, and its proposals and edits by hand wait until it is back.

The harness installs its hooks once. The dispatcher reads one small table (`bf hooks list`) and does what it lists: a reminder handed back to Claude (once in a turn at most), a notice shown before a matching command (never blocking), a refusal that the lead set for the workers under it, an engine action such as writing the ledger JSON again, or any command. A hook may run anything, and every registered hook is listed. A refusal stops only what it matches and only a caller under another, and every fault lets the call through.

A command takes its locks in one fixed order: the intent's engine lock, the repository locks, the workspace lock, the intent's log lock. A second command waits up to three minutes (`BF_LOCK_WAIT_MS` changes it) and is then refused cleanly. The operating system frees a lock when its holder dies. Two notices are always on and block nothing: a leak audit before a push to a public repository, and a cleanup reminder before a command that makes a worktree, a clone, a large copy or a build in a new place. Two more belong to the sync: one before a session is started on another machine while the remote lacks something, and one before the first `bf sync` to a remote.

## 7. Roles in the harness

| Role | What it does |
|---|---|
| Main session | The session the human types in. It designs, decides the top-level points and acts as the advisor. Skill `factory` |
| Conductor | A session under the main session that runs one job and comes back with a verified result. None, one or several. Skill `conductor` |
| Workers | Build, review and research as the conductor sees fit. No fixed list |
| Verifier | Checks the final content against the promises. Never the builder and never the one that asked. Agent file `verifier` |
| Judge | A one-shot agent that gets the two texts of an edited promise and nothing else. Agent file `judge` |
| Migrator | Writes an old run in the new shape. Agent file `migrator` |

The two session skills state their goal, what is fixed and what is the reader's call. Every instruction file stays at most 200 lines. The model and effort of every role is the human's setting. No skill names a model. An agent file carries a default, and the migrator's also sets the effort, because that agent needs a strong model.

The craft knowledge of earlier work (how to design, review, build, verify and audit well, and the UI/UX guides) is kept as skills that a worker can load when it wants them. Nobody is told to follow them. Each of the two skills carries one short list of them.

## 8. Old runs

A run started on an earlier engine is detected by the hook that runs when a turn ends. In the main session of an old run that is neither migrated nor set aside, it holds the end of the turn once and hands Claude a text: make sure the harness is up to date (`bf harness check`), start the migrator for this run, have its files read by agents that did not write them, ask the human for what is needed, then continue the new way. The old log is never changed and never replayed.

The move makes new records out of the approved words, and the old approvals are not inherited. The engine compares each line with the units it names: a line that is their words is `kept`, and any other is `rewritten`. Rewriting changed the meaning of a few lines in a trial, and readers did not catch all of them. So a line is rewritten only where the old words cannot stand, and one more fresh agent judges the rewritten lines, which is a rule of the texts and not of the engine. That a kept line still holds after a later text is not proven. Each old claim record becomes one promise, with a new id, and its conditions as lines that name the units of the old text they keep. A unit is a sentence or a list entry that the engine numbers, and a short hash of the text pins the numbers. The engine refuses the check of a move unless every unit is named by an item of the new records or left out with a reason, so nothing is lost silently. Eight fields that only served the plan of the old flow, such as the links between its records, are the one exception. They count as such only when they hold exactly an id, a word of a fixed list, a number or a time. An entry for each record would put more than a hundred lines without meaning on the page that the human approves, in front of the few that matter. They need no entry, and the facts, the check and the page of the gate give their counts, the page with their values. A field that can limit a claim, such as its layer, is not among them ([engine.md](engine.md#bf-oldrun) has the list). It cannot see whether the words still say what a unit said, so readers compare each item with the units it names. A promise that names units needs two readers in the first round. The first does not see which units a line names, and the engine compares what they assign with the brackets, because a reader who sees them first tends to agree. The second sees them and quotes the words that keep each unit. Two approved texts that contradict each other are an entry of the records with exact quotes, which the engine checks and the human sees first on the gate. The reading stays because a unit that is named is not yet a unit that is kept.

The engine calls the run moved only when every item was read and passed and nothing of the move waits for the human: a design gate is approved with every promise as it stands, each proposed rule is answered, each entry that says what is not carried was on a gate, and approved files that no branch of the project has were put before them, but for those in a working copy of another intent or run, which this move takes nothing from. An answer holds for the whole working copy, clone or folder, because a run that goes on there would otherwise ask again with every commit. An agent of another type that wrote the files looks like any other to the engine, so that the writer does not read is a rule for the agents. The migrator alone compares the findings, unrecorded messages, open amendments, verdicts of the judge and steps that wait for the human. Once the run is marked as moved, the migrator may remove the old record files, in one commit that a revert brings back. At the end of a turn in a project with no old run, the detector reads one small file and nothing else.

## 9. Decisions

| # | Decision | Chosen | Rejected, and why |
|---|---|---|---|
| D-1 | Engine process model | One short process per command, no daemon and no background work | A background service: a second thing that can die |
| D-2 | Where state lives | Data files in git, one log per intent. Two layouts, one code path: a project folder, and a workspace of its own that points at code repositories, so that a public project keeps its factory files private. A workspace may have a private remote of its own, and `bf sync` carries the factory's own files there and back when a session runs it | A database file: cannot be reviewed or merged in a pull request |
| D-5 | How the human approves | In their own words in chat. The engine stores the quote with the whole message and checks it again on replay. A message from another session, a subagent, a hook or the app is never a human turn | A separate identity on the host; the engine judging the sentence |
| D-9 | One run of tests | A receipt is reusable by anyone for the same content | Each role re-running the suite |
| D-15 | Remote git | Local first. The engine opens no connection of its own and reaches the network only through git: `bf repo sync` fetches a code repository's own remote, and `bf sync` fetches from and pushes to the remote of the factory's repository. `bf watch --remote` fetches the branches of every repository and moves nothing, because a lead cannot see otherwise what sessions on other machines did. An ordinary `bf sync` sends no commit with a product file to the main branch of the code, because nobody looks at a diff before it: publishing the product is a push that somebody makes on purpose. `bf repo sync` moves the local main branch only when that is a straight line forward, so it cannot lose work. A branch that has diverged is named and left alone, and it pushes nothing and adds no remote. It runs where a stage needs the newer commit, or when asked | Checking the remote on every command |
| D-17 | How the engine uses git | The `git` program, a few times per command that needs it, with a cleaned environment (no `GIT_*` variables from the caller, a fixed `git` program, no user or system git configuration), never from the guard or the human-turn hook | A library: many dependencies for few operations |
| D-20 | Page design | One visual language: one line per row, a read mark per row tied to a hash of its text, detail folded, changes shown in place | Ad hoc pages |
| D-24 | One flow | The engine has one flow. The earlier flow's commands, rules and guard tables do not run in it | A second flow beside it: two sets of rules to keep honest |
| D-25 | Records | Free data files with fingerprints of promises | A fixed schema of record kinds: slow to change and drifts from the project |
| D-26 | Who decides | One module with no I/O, tested over random event sequences | Rules spread over commands |
| D-27 | Edits to approved text | A one-shot judge agent sorts each edit into `fix` or `change`; in doubt it says `change`. The strict mode makes every edit a change | The engine comparing texts |
| D-28 | Who verifies | A fresh identity, never the asker, by default a separate session the human can watch | Letting the asker verify its own request |
| D-29 | Cleanup | A fixed thing: the list, "stays", and the finished rule | A tool only |
| D-30 | Hooks | Sealed lines of the workspace log. A hook reads a quick copy of them in the state folder, and only a line with a good seal runs, so a cloned project cannot bring hooks that run commands | A table in the repository |
| D-31 | Old runs | An agent migrates them and the human's one word covers the result | A command with a fixed mapping |
| D-32 | The new log | The same path as every intent's log, first line `intent.begun`. An old run is told by its first line | A second log file: a rewrite of the log layer |
| D-33 | Two machines, one log | A machine with the key puts its lines after the remote's with new numbers and seals, and a word covers nothing that came from the other machine | Stopping the sync: a cloud machine is thrown away with its lines |
| D-34 | Who is trusted | The main session, its agents and other sessions. The guard and the commands refuse plain mistakes and keep the human's word, the sealed log, the state folder and the keys. A write to the log, and any access to the state folder or a key, by a written-out path stays refused, inside program code too (P10) | Defending against a disguised call: a script file already gets past a reader of command lines, and each form that is read adds code and refusals of honest lines |
| D-35 | Who chooses the command of a check | The main session registers it under a name in the log of the intent, and the engine runs it by that name. A verifier can ask for one. The human sees the list on the page of every gate and is asked nothing more | The command on the line of each run: the guard has to read it and find out who ran it |
| D-36 | Where the checks of a verification run | In one checkout for each verification, which the engine makes from the objects on this machine and keeps until the result is recorded | A folder the caller names: a file that git ignores can decide the result there, so the engine had to ask who runs the check. A checkout for each run: every check builds from nothing. A linked worktree: it takes over a sparse checkout and shares branches, hooks and settings with the project |
| D-37 | The security pass | Each intent should get at least one look at its security before it is finished, by whoever does it, and the engine records it with the content it stood on (`bf check security`). It is no seventh fixed thing and no check: no act asks for it. A finding is fixed, or the main session sets it aside with a reason, and then the page keeps naming it until the main session marks it as fixed. The page of the final gate always says how it stands, and the engine reminds near the final gate while no clean pass stands on the latest content | A gate that is refused without one: it slows a small fix that the main session does alone, and a pass made only to get through is worth nothing. A new kind of line: a machine with an older engine could not join the logs |

**Retired:** units, waves, checkpoints, amendments, review rounds, the five fixed design gates and their stage rules, check records, the cost cap and model tiers (the model is the human's setting), test mode (no flag, variable or mode makes an approval count without a recorded human turn), the guard's rules for working copies, records and instructions, plugins as a layer, and judging done by the engine while the human is away. The engine no longer turns the end of a turn back while the human is away: a reminder of that kind is one Claude registers itself in the hook table.

### Rows of the hard core list that later removals retire

Under D-34, parts of the guard that only read lines that are not plain may be removed, each in its own change. No row of `crates/bf/tests/hard_core.txt` is retired before the change that removes what its test holds.

A retired row keeps its first part, and its name stays in `hard_core_names.txt`. It is written `<old name> -> retired -> rule dropped by the design (D-34: <what the guard no longer reads>)`, and no live test keeps that old name. A test that also holds a plain refusal keeps that part. Its row keeps its status, and words in brackets say which cases went and why.

<details>
<summary>The rows that removals are expected to change, by the test that each row names today</summary>

"Part stays" means that the test holds a plain refusal, so its row is not retired. "May retire" means that no refusal in it is a plain one as P10 defines it. Removing the reading of shell variables, those that the line sets and those that name the state folder, is not planned, so the rows that hold it are not listed.

Patterns and braces:

- `guard_core::a_write_target_that_could_land_in_a_protected_place_is_refused`: part stays.
- `guard_writers::guard_intents_a_group_too_big_to_list_that_could_spell_the_engines_folder_is_refused`: part stays.
- `guard_writers::guard_intents_a_pattern_cannot_name_the_lock_folder_or_a_lock_file`: part stays.
- `guard_writers::guard_intents_brace_lists_and_bracket_classes_cannot_name_a_lock`: part stays, for its line with a shell variable.

The reading of `mktemp`:

- `src/guard/mod.rs::mktemp_is_judged_by_the_new_file_not_by_the_folder_it_is_made_in`: part stays.
- `src/guard/mod.rs::the_words_of_mktemp_are_read_as_gnu_and_bsd_read_them`: part stays.

The list is read from the names and texts of the tests, with nothing removed to try it, so a removal checks each row again. No row names a test of `caller_lines`. The rows about posing as the human stay. The rows about the second process of the guard and its step budget are not covered by D-34, because P7 asks for that process.

</details>

## 10. Targets

Each is a check, not a promise.

| ID | Target | Check |
|---|---|---|
| T-1 | Queries and state changes on a project of 1,000 records: median 50 ms and 150 ms, 99th percentile 200 ms and 500 ms | Timing test |
| T-2 | A run killed at any point resumes without redoing finished work | Crash test (`BF_CRASH_AT` kills the engine at a named point) |
| T-5 | A receipt for other content is rejected | Attack test |
| T-6 | Every refusal has the four parts of P6 | Test over all refusals |
| T-7 | Each harness instruction file stays at most 200 lines | CI and a test |
| T-8 | Core commands make no network call; git fetches only in `bf repo sync`, `bf sync` and `bf watch --remote`, and pushes only in `bf sync`, which the end of a turn also runs on a machine that has the key from its environment | Test with the network denied |
| T-11 | Every gate page is built from the records in under one second | Timing test |
| T-12 | The guard hook: median 30 ms, 99th percentile 100 ms with its second process, one small file read | Timing test |
| T-13 | Only a message the human typed counts as an approval | Attack test with a message from another session, an agent's report and a hook's text |
| T-14 | The nine properties of section 4 hold | Tests over random event sequences |
| T-15 | Every "no" of the engine has a test | One test for each |
| T-16 | A command of an earlier flow answers one sentence from one place and changes nothing | Test over every old command word |
| T-17 | No skill names a model. The agent files carry the models the tests pin | Test |
| T-18 | A hook call is fast. The numbers for the old and the new engine are written down | Measurement |
| T-19 | On a machine with the key, each command that checks its caller refuses a plain call by the caller that P10 names, also after `cd`, behind `env`, `timeout` or `sh -c`, in every round of a loop, and for `bf hooks`, `bf duty` and `bf rule propose` with the id in a variable. A command that needs a pass is refused without one, and while another caller's longer line that holds the same call is under way | Test |
| T-20 | A check of a verification runs in a checkout of the engine that holds exactly the content of the start, its submodules and Git LFS files included as far as this machine holds them, and what is missing is named in the receipt and at the top of the final page. A receipt of any other run is rejected | Test |

## 11. Threat sketch

What is protected: the human's word, the approvals, the evidence, the project's secrets. The sessions and agents are trusted (P10), so a threat from one of them is a mistake and not a disguise.

| ID | Threat | Mitigation |
|---|---|---|
| TH-1 | An agent claims a check passed | The engine runs checks and writes sealed receipts bound to the content (T-5) |
| TH-2 | An agent approves its own gate | Only the human's word approves (P1, T-13), and replay ignores a forged line |
| TH-3 | Text of a hook or an agent's report poses as the human | It is never recorded as a human turn: only the engine's own hook writes one, and the guard refuses a plain call that writes the log. A comment on a page is one only as the owner's press, in the answer of the platform's own server |
| TH-4 | The asker verifies its own request | `verify record` says no to the identity that asked, as the guard's pass names it |
| TH-5 | A secret or private text reaches a public repository | A notice before a push to a public repository |
| TH-6 | A cloned project brings hooks or checks that run commands | A check runs by its name only on a machine with the key. An entry runs a command only on a machine with the key, and only when this project's key sealed its line. A log that the human takes under a new key loses every entry that runs something |
| TH-7 | A migrator changes an old run | The old log is never replayed or changed, and the migrator may not write there |
| TH-8 | Text fetched from the internet instructs an agent | Research stays data: it is stored with its source, and research roles have no write tools. The auto mode of Claude Code is the layer against a deceptive agent |

A script file that takes up a session, or types into a false terminal, can still pose as the human. A session that starts a second Claude with a server of its own, and hides that from the guard, can forge a press on a page. The guards are against forgetting and carelessness, not against a session that cheats on purpose. The engine does not judge whether a human sat at the keyboard: an installed rule forbids it, and [engine.md](engine.md#known-limits) lists this with the other known limits.

The state folder is closed to the guarded tools and by permission rules, not against an unrestricted shell under the same account. Claude Code's sandbox is not supported beside this harness yet, so leave it off: the deny rule on the state folder hides that folder, and the key file in it, from a sandboxed `bf`. For real separation use a host where only the human merges.

## 12. Not built

Plugins, an unattended supervisor, opening pull requests from the engine, other harnesses and other code hosts, team work, records outside git, and the operations phase (deploy and observe), which has no design yet. The final page shows when the verifier's session was first seen, and the engine checks nothing about it.

The guard still reads the command that a call hands to the engine after `--` and in `--command`. The engine judges the command of a check and of a duty itself, at each run, and `bf hooks add` does not yet. When it does, that part of the guard can go.

The narrower guard of P10 is not built either. Today the guard also reads and refuses lines that are not plain, such as a path made with braces (D-34). In program code it reads only what is written out: the path in a call that writes or deletes, a line that the code hands to a shell, and every full path to the state folder or a key.

The driver of a run (D-6) is first a main session the human can watch. The supervisor is a later command that starts unattended workers and restarts dead ones. Team work is not built, and nothing in the record model forbids several people. `docs/using.md` lists what works today.
