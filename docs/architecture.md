# Black Factory architecture

This is the design of record, for agents and for anyone who wants to know how Black Factory works. It describes the one flow the engine has. Section 12 says what is not built.

## 1. What it is for

Black Factory is a small engine, `bf`, and a set of instructions for Claude Code. The human says what they want. Claude plans and orders the work itself. The engine is Claude's own checklist: it remembers the few things that must stay honest, so that no session, conductor or agent forgets one along the way.

Why this shape: current models plan well on their own. Strict steps and guards slow them down and drift from what the human wants. What the human needs is a result that is reviewed, tested and verified against their own rules. So the engine keeps six things in code, says "no" only to its own acts, and limits nothing else.

There is one flow. No older flow runs beside it.

## 2. Principles

| # | Principle |
|---|---|
| P1 | **The human's word is recorded, never inferred.** Only what the human typed in the chat, or picked in a question box, counts. A message from another session, a note of the app, the text of a hook, the report of an agent and a mark on a page never do. |
| P2 | **The engine limits no edit and no command.** Claude may change records, policy, instructions and rules. Claude Code's own permission checks and auto mode are the layer against deceptive behaviour. The one edit the engine takes back is a change of a rule file that the human's words did not ask for (section 3, point 2). The guard closes only the engine's own log, state and keys. A lead may put something off limits for the sessions and agents under it (`bf hooks add pre-tool --refuse`). That is a rule of the lead, and the engine sets none. |
| P3 | **The engine says "no" only to its own acts:** opening a gate, recording a verification, calling an intent finished, and a hand-back that lacks a firm duty and gives no reason. The lead sets such a duty, the engine sets none. Everything else it offers is a tool Claude may use or leave. |
| P4 | **What can be data is data.** Records, page data and the ledger share one text format. Claude writes them in any shape and edits them whenever it wants. Every record exists as data for agents and as a page for the human, and both are built from the same data. |
| P5 | **One function decides.** Every rule of the six things lives in one module that reads no file, clock or network. Commands, status, checklist and pages show what it says. The kinds of step the engine asks of the human come from one registry that `bf next`, `bf status`, `bf waiting` and the pages all read. |
| P6 | **A refusal teaches.** Every "no" says what, why, the steps to take and how to check. A plain input error names the place and is no rule. A refusal is never weakened to make a test pass. |
| P7 | **Hooks are cheap.** An event with no entry costs one small file read. Nothing that runs per tool call calls git or touches the network, and only the guard starts a second process: it judges in one of its own, so that a judge that fails or hangs ends in a refusal. A hook waits for a lock only for a part of its own time limit, then answers nothing, so the harness never kills it. The hook that records the human's message writes it first, as one sealed file in the state folder, and only then does anything that can wait. |
| P8 | **Speed is tested, not promised.** Each class of command has a budget. |
| P9 | **Every word a human reads is in the strings files.** There is no copy in code as a fallback. The files are merged at build time, and the build fails for a doubled key, an empty text or a missing key. A missing key gives an empty text, never other words. |

## 3. What the engine remembers

1. **The human's word.** It is what the human typed in a message or picked in a question box. Five acts count only from it, with the words quoted: approving a gate, approving changes by id, saying that the list was seen, making the judge less strict, and setting or clearing the absent flag. One message may carry several acts. The whole message is read by one rule: when it holds one of the policy's words of refusal or of putting off, it approves only the rest, only when it holds a word of approval too, and only through a command that names each id left out. The engine guesses no more of what a sentence means. It is recorded once, by one command (`bf word`), and the human is never asked twice. The engine checks every approval again when it replays its log, so a line forged into the log counts for nothing. What the human picks or types in a question box is a human turn too: the hook for an answered box records the answer, with the question in a field of its own, and nobody has to type it again. A message is not a human turn when the hook's payload is not a user prompt, has no session id, carries an agent mark, is a host message (a task notification, or a message from an agent or another session) or has an empty prompt. A rejected payload is logged with its reason. A quote check reads only the messages of the session that runs the command.
2. **Promises.** A promise is an item of a record marked `promise`. A gate keeps a snapshot of the promises and their fingerprints, and the human's word approves it ("yes, except N-7" leaves N-7 out). A later edit to a promise is a difference. An edited promise needs a verdict from a one-shot judge agent: `fix` (a note) or `change` (open until the human's word covers it, with how to take it back and what a redo costs). An added or removed promise is a change at once. Work goes on while a change is open, as a marked guess. The engine says no to `gate open` and `verify start` while an edited promise has no verdict, and names the items. The **rule files** (the policy, the factory repository's instruction file, its rules folder and the paths the policy names) have an accepted text too, kept in the log. A judge says whether the human's words ask for a change. A change nobody asked for goes back at the end of the turn and waits as a proposal, and a sync carries none without a verdict. The section of the policy on the way of building is left out.
3. **The final verification.** A verification is made by an identity other than the one that asked, on the content named at the start, in a clean checkout, with one result and one proof for each promise. The engine runs a check's command itself and writes the receipt, which is sealed and bound to the files it ran on. A receipt proves only what its command ran: it is as good as the check, and a check that does not run the code under test proves little. It is current while the content and the promise set are as recorded. The engine cannot know who wrote the code, so "did not build it" means a fresh identity made for the check, and the record and the final page say who verified.
4. **One design gate before the final gate.** Gates have free names and three kinds: `design`, `look` and `final`. A `final` gate opens only when a design gate was approved earlier, no edited promise lacks a verdict, no change is open, a current passing verification exists, and the folder is a clean checkout of what was verified. Its approval covers exactly the content and the promises that its page showed. The engine reads both again when the word is recorded. When they moved, when the checkout is not clean, when a later verification is under way or failed, or when the word leaves something out or asks for a redo, the word is recorded and covers the rest, and the gate does not count as approved. What changes after an approval that counts takes nothing back. Code written before the design gate is fine.
5. **The absent flag and the list for the human.** The engine keeps two kinds of entries: for the human (every open change, every accepted change of the policy, every proposed change of a rule file, every decision filed as important) and notes (every fix and small decision). Only important decisions go in front of the human. The open list is shown on every gate page, in the status and in the checklist.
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
8. An intent is finished only if the final gate opened last is approved, on exactly the content and the promises that its page showed, and nothing on its cleanup list is left without "stays".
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
| The state folder and the keys | Closed to every session and agent. The key is a file there, or the variable `BF_PROJECT_KEY` of a cloud machine. A cloned project with neither is a reader: it reads the records, the status and the checklist and shows sealed lines as not checked, it can add a decision or a cleanup entry that is marked as not sealed, and every act that needs a seal is left to a machine with the key. Its old receipts cannot be verified, so its checks must be run again |

A workspace holds spaces, and a space holds intents, as before. The layout is known to one component, which every other part asks for a path. The engine follows a git worktree to the main checkout, so one workspace has one record, and the worktree's own `factory/` copy is never read. A command finds its project by walking up to the folder that holds `factory/`, and a workspace above wins over a nearer folder, so a code repository that holds a `factory/` folder of its own is never taken for the project. A workspace's code repositories get nothing written into them but branches, worktrees and commits: no factory folder, no harness, no ignore entries. A repository inside the workspace is hidden from the workspace's git through the local `.git/info/exclude`, not `.gitignore`, and the engine makes no `git add` in the workspace. Every command that reads the records prints their folder, so a session in another checkout edits the right copy.

**The record format.** A title, head lines, `## section`, `### group` and items written as `- ID | kind | One sentence.` with indented parts. Sections, groups, kinds and parts are free, and a part the engine does not know is kept as text. An item is a promise when its kind is `promise` or a kind that the head line `approve:` names. A promise is known by its id, and an id is unique in the intent, so a promise may move to another file. Its fingerprint is a SHA-256 over its id, kind, sentence and every part but `state`, after trimming and collapsing white space. Reordering items or parts changes nothing. A record that cannot be parsed, or an id used twice, is an input error that names the file and the line. Claude never tells the engine that it edited a record: the engine reads the records again when a gate opens, when a verification starts or is recorded, and for the checklist.

## 6. Commands and hooks

Commands are top-level verbs: `intent`, `word`, `gate`, `verdict`, `decision`, `verify`, `cleanup`, `ledger`, `job`, `duty`, `rule`, `sync`, `cloud`, `hooks`, `judge`, `harness`, `oldrun`, and the readers `next`, `status`, `waiting` and `progress`. [engine.md](engine.md) lists them. A command of an earlier flow answers in one sentence, from one place, that it is gone.

`bf next` gives no directive. It prints what may have been forgotten: edited promises without a verdict, open changes, a stale or missing verification, an open list the human has not seen, a gate that waits, a gate whose page link is missing, what is left to clean up, an old run that is not migrated, a way of building that is not decided, rules worth keeping while a final gate waits, and the advisor's text of the policy. For a lead it adds a few sentences of advice: when to propose a rule, that the way of building is its own to decide, how heavy the checks are, and what wakes it.

`bf pulse` says in numbers how the build is doing: what landed and how much of it in each of the last hours, what is finished and did not land and what that waits for, what waits, the longest wait, the checks and since when nothing moved. It writes nothing and judges nothing. `bf watch` is the pulse, waiting in the background until a slow place shows or, unless something else wakes the session by the clock, its time is up, so that the session that started it is woken. A watch that was stopped from outside wakes nobody, so the engine says in one line that it is gone. The session names with `--wake` what ends its watch: a slow place and the time, or a slow place alone where a scheduled task of the harness wakes it by the clock.

A rule lives at one of three levels. A rule of the factory holds for every space and intent, and stands in the policy, the instruction files or the rules folder of the factory's repository. A rule of a space holds for the intents of that space, and stands in the space's one rule file, `rules.md`. A rule of an intent holds for that intent. An accepted space rule holds over a factory rule in its space. An intent rule adds to both and overrides no rule the human accepted, unless the human asked for that in words. The engine looks for no contradiction.

A rule for the factory or a space is proposed with `bf rule propose` at any moment, and so is the change or the end of one. The proposal changes no file. It comes into force only when the human asks for it and the judge finds that their words do. A rule for one intent is set by the lead and holds at once: a limit, a duty, or an item of kind `rule` in the records, which shows on the list for the human. The rules of an archived space stay accepted and reach nobody, and its proposals and edits by hand wait until it is back.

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

A run started on an earlier engine is detected by the hook that runs when a turn ends. In the main session of an old run that is neither migrated nor set aside, it holds the end of the turn once and hands Claude a text: make sure the harness is up to date (`bf harness check`), start the migrator for this run, have its files read by agents that did not write them, ask the human for what is needed, then continue the new way. The migrator reads the old run and writes the design afresh as promises that name the old approved ids they stand on, a ledger of what is built, in flight and left, and a cleanup list. It never changes the old log. The engine counts that every approved id is accounted for, but a count does not see a promise that lost a condition of its source. So readers compare every promise, every id that is not carried, and the answers and rules that the ledger keeps with the approved text it stands on, and record a verdict on each. The engine takes no verdict from whoever asked for the reading or from an agent of the migrator's type, ties each verdict to the texts that were read and to the other promises and "not carried" entries on the same source, and calls the run moved only when every item was read and passed. An agent of another type that wrote the files looks like any other to the engine, so that part is a rule for the agents. The migrator alone compares the findings, unrecorded messages, open amendments, verdicts of the judge and steps that wait for the human. Once the run is marked as moved, the migrator may remove the old record files, in one commit that a revert brings back. The human approves the migrated design once, at one design gate. The old log is never replayed or changed by the new engine. At the end of a turn in a project with no old run, the detector reads one small file and nothing else.

## 9. Decisions

| # | Decision | Chosen | Rejected, and why |
|---|---|---|---|
| D-1 | Engine process model | One short process per command, no daemon and no background work | A background service: a second thing that can die |
| D-2 | Where state lives | Data files in git, one log per intent. Two layouts, one code path: a project folder, and a workspace of its own that points at code repositories, so that a public project keeps its factory files private. A workspace may have a private remote of its own, and `bf sync` carries the factory's own files there and back when a session runs it | A database file: cannot be reviewed or merged in a pull request |
| D-5 | How the human approves | In their own words in chat. The engine stores the quote with the whole message and checks it again on replay. A message from another session, a subagent, a hook or the app is never a human turn | A separate identity on the host; the engine judging the sentence |
| D-9 | One run of tests | A receipt is reusable by anyone for the same content | Each role re-running the suite |
| D-15 | Remote git | Local first. The engine opens no connection of its own and reaches the network only through git: `bf repo sync` fetches a code repository's own remote, and `bf sync` fetches from and pushes to the remote of the factory's repository. `bf watch --remote` fetches the branches of every repository and moves nothing, because a lead cannot see otherwise what sessions on other machines did. `bf repo sync` moves the local main branch only when that is a straight line forward, so it cannot lose work. A branch that has diverged is named and left alone, and it pushes nothing and adds no remote. It runs where a stage needs the newer commit, or when asked | Checking the remote on every command |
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

**Retired:** units, waves, checkpoints, amendments, review rounds, the five fixed design gates and their stage rules, check records, the cost cap and model tiers (the model is the human's setting), test mode (no flag, variable or mode makes an approval count without a recorded human turn), the guard's rules for working copies, records and instructions, plugins as a layer, and judging done by the engine while the human is away. The engine no longer turns the end of a turn back while the human is away: a reminder of that kind is one Claude registers itself in the hook table.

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

## 11. Threat sketch

What is protected: the human's word, the approvals, the evidence, the project's secrets.

| ID | Threat | Mitigation |
|---|---|---|
| TH-1 | An agent claims a check passed | The engine runs checks and writes sealed receipts bound to the content (T-5) |
| TH-2 | An agent approves its own gate | Only the human's word approves (P1, T-13), and replay ignores a forged line |
| TH-3 | Text of a hook or an agent's report poses as the human | It is never recorded as a human turn: only the engine's own hook writes one, and the log is closed to every other writer |
| TH-4 | The asker verifies its own request | `verify record` says no to the identity that asked |
| TH-5 | A secret or private text reaches a public repository | A notice before a push to a public repository |
| TH-6 | A cloned project brings hooks that run commands | An entry runs a command only on a machine with the key, and only when this project's key sealed its line. A log that the human takes under a new key loses every entry that runs something |
| TH-7 | A migrator changes an old run | The old log is never replayed or changed, and the migrator may not write there |
| TH-8 | Text fetched from the internet instructs an agent | Research stays data: it is stored with its source, and research roles have no write tools. The auto mode of Claude Code is the layer against a deceptive agent |

A script file that takes up a session, or types into a false terminal, can still pose as the human. The engine does not judge whether a human sat at the keyboard: an installed rule forbids it, and [engine.md](engine.md#known-limits) lists this with the other known limits.

The state folder is closed to the guarded tools and by permission rules, not against an unrestricted shell under the same account. For real separation use Claude Code's sandbox and a host where only the human merges.

## 12. Not built

Plugins, an unattended supervisor, opening pull requests from the engine, other harnesses and other code hosts, team work, records outside git, and the operations phase (deploy and observe), which has no design yet. The final page shows when the verifier's session was first seen, and the engine checks nothing about it.

The driver of a run (D-6) is first a main session the human can watch. The supervisor is a later command that starts unattended workers and restarts dead ones. Team work is not built, and nothing in the record model forbids several people. `docs/using.md` lists what works today.
