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
| P2 | **The engine limits no edit and no command.** Claude may change records, policy, instructions and rules. Claude Code's own permission checks and auto mode are the layer against deceptive behaviour. The guard closes only the engine's own log, state and keys. |
| P3 | **The engine says "no" only to its own acts:** opening a gate, recording a verification, calling an intent finished. Everything else it offers is a tool Claude may use or leave. |
| P4 | **What can be data is data.** Records, page data and the ledger share one text format. Claude writes them in any shape and edits them whenever it wants. |
| P5 | **One function decides.** Every rule of the six things lives in one module that reads no file, clock or network. Commands, status, checklist and pages show what it says. |
| P6 | **A refusal teaches.** Every "no" says what, why, the steps to take and how to check. A plain input error names the place and is no rule. |
| P7 | **Hooks are cheap.** An event with no entry costs one small file read. Nothing that runs per tool call starts a second process, calls git or touches the network. |
| P8 | **Speed is tested, not promised.** Each class of command has a budget. |
| P9 | **Every word a human reads is in the strings files.** There is no copy in code as a fallback. |

## 3. What the engine remembers

1. **The human's word.** Four acts count only from it, with the words quoted: approving a gate, approving changes by id, saying that the list was seen, and setting or clearing the absent flag. Making the judge less strict counts too. One message may carry several acts. It is recorded once, by one command (`bf word`), and the human is never asked twice. The engine checks every approval again when it replays its log, so a line forged into the log counts for nothing.
2. **Promises.** A promise is an item of a record marked `promise`. A gate keeps a snapshot of the promises and their fingerprints, and the human's word approves it ("yes, except N-7" leaves N-7 out). A later edit to a promise is a difference. An edited promise needs a verdict from a one-shot judge agent: `fix` (a note) or `change` (open until the human's word covers it, with how to take it back and what a redo costs). An added or removed promise is a change at once. Work goes on while a change is open, as a marked guess. The engine says no to `gate open` and `verify start` while an edited promise has no verdict, and names the items.
3. **The final verification.** A verification is made by an identity other than the one that asked, on the content named at the start, in a clean checkout, with one result and one proof for each promise. Receipts are sealed and bound to the files they ran on. It is current while the content and the promise set are as recorded. The engine cannot know who wrote the code, so "did not build it" means a fresh identity made for the check, and the record and the final page say who verified.
4. **One design gate before the final gate.** Gates have free names and three kinds: `design`, `look` and `final`. A `final` gate opens only when a design gate was approved earlier, no edited promise lacks a verdict, no change is open, a current passing verification exists, and the folder is a clean checkout of what was verified. Code written before the design gate is fine.
5. **The absent flag and the list for the human.** The engine keeps two kinds of entries: for the human (every open change, every edit of the policy, every decision filed as important) and notes (every fix and small decision). Only important decisions go in front of the human. The open list is shown on every gate page, in the status and in the checklist.
6. **Cleanup.** The cleanup list holds everything the work put on the disk: worktrees, build folders, copies, clones, sessions, processes. Claude adds an entry, takes it off when the thing is gone, or marks it "stays" with a reason. The engine also lists git worktrees that no entry names. An intent is finished only when its final gate is approved and nothing on the list is left without "stays". Sizes are measured when the list is asked for, never inside a hook.

## 4. The deciding function and its eight properties

Input: the events of the intent in order, each human word with the answer of the check "is this the human's word"; the promises as they are now; the content as it is now; the judge mode. Output: a standing (design approved, edited promises without a verdict, open changes, the open list, whether the newest verification is current and passing, what is left to clean up, whether the intent is finished) and, for each act, "yes" or the reasons for "no". Each property is a plain function tested over random event sequences:

1. The final gate opens only if an approved design gate comes earlier.
2. The final gate opens only if the newest verification passed with exactly one passing item for every promise, on exactly the content now, for exactly the promise set now, recorded by the holder of its token, who is not the identity that asked.
3. The final gate opens only if every promise now has the human's word at exactly its text, or a `fix` verdict from the text that word covered, and no promise that word covered is missing without that word.
4. A word that is not the human's changes nothing.
5. Every open change is on the open list until the human's word covers it, and every fix is among the notes.
6. A verdict holds for one pair of fingerprints. After any further edit the promise is without a verdict again, and an edit taken back leaves no difference.
7. One human turn is recorded at most once, whatever number of acts it carries.
8. An intent is finished only if its final gate is approved and nothing on its cleanup list is left without "stays".

## 5. Where things live

| What | Where |
|---|---|
| The records of an intent | Data files in the intent's `records/` folder, any depth, free names. One copy exists however many checkouts the work uses |
| The ledger | `ledger.md` beside the records, in the same format, in a shape Claude picks |
| What the engine writes | `data/` beside the records: page data of each gate, the final page data, the ledger as JSON |
| The log | `log/events.jsonl` of the intent, sealed, first line `intent.begun` |
| The policy | `factory/policy.md`, a data file Claude may edit. The engine prints its text and enforces none of it |
| The hook table and the old-run state | The state folder, written only by commands, never read from the repository |
| The state folder and the keys | Closed to every session and agent |

A workspace holds spaces, and a space holds intents, as before. The layout is known to one component, which every other part asks for a path. The engine follows a git worktree to the main checkout, so one workspace has one record. Every command that reads the records prints their folder, so a session in another checkout edits the right copy.

**The record format.** A title, head lines, `## section`, `### group` and items written as `- ID | kind | One sentence.` with indented parts. Sections, groups, kinds and parts are free, and a part the engine does not know is kept as text. An item is a promise when its kind is `promise` or a kind that the head line `approve:` names. A promise is known by its id, and an id is unique in the intent, so a promise may move to another file. Its fingerprint is a SHA-256 over its id, kind, sentence and every part but `state`, after trimming and collapsing white space. Reordering items or parts changes nothing. A record that cannot be parsed, or an id used twice, is an input error that names the file and the line. Claude never tells the engine that it edited a record: the engine reads the records again when a gate opens, when a verification starts or is recorded, and for the checklist.

## 6. Commands and hooks

Commands are top-level verbs: `intent`, `word`, `gate`, `verdict`, `decision`, `verify`, `cleanup`, `ledger`, `hooks`, `judge`, `harness`, `oldrun`, and the readers `next`, `status`, `waiting` and `progress`. [engine.md](engine.md) lists them. A command of an earlier flow answers in one sentence, from one place, that it is gone.

`bf next` gives no directive. It prints what may have been forgotten: edited promises without a verdict, open changes, a stale or missing verification, an open list the human has not seen, a gate that waits, a gate whose page link is missing, what is left to clean up, an old run that is not migrated, and the advisor's text of the policy.

The harness installs its hooks once. The dispatcher reads one small table (`bf hooks list`) and does what it lists: a reminder handed back to Claude (once in a turn at most), a notice shown before a matching command (never blocking), an engine action such as writing the ledger JSON again, or any command. A hook may run anything, and every registered hook is listed. Two notices are always on and block nothing: a leak audit before a push to a public repository, and a cleanup reminder before a command that makes a worktree, a clone, a large copy or a build in a new place.

## 7. Roles in the harness

| Role | What it does |
|---|---|
| Main session | The session the human types in. It designs, decides the top-level points and acts as the advisor. Skill `factory` |
| Conductor | A session under the main session that runs one job and comes back with a verified result. None, one or several. Skill `conductor` |
| Workers | Build, review and research as the conductor sees fit. No fixed list |
| Verifier | Checks the final content against the promises. Never the builder and never the one that asked. Agent file `verifier` |
| Judge | A one-shot agent that gets the two texts of an edited promise and nothing else. Agent file `judge` |
| Migrator | Writes an old run in the new shape. Agent file `migrator` |

The two skills and the agent files state their goal, what is fixed and what is the reader's call. Every instruction file stays at most 200 lines. The model and effort of every role is the human's setting, and no file names one, except that the migrator's file sets its own because that agent needs a strong model.

The craft knowledge of earlier work (how to design, review, build, verify and audit well, and the UI/UX guides) is kept as skills that a worker can load when it wants them. Nobody is told to follow them. Each of the two skills carries one short list of them.

## 8. Old runs

A run started on an earlier engine is detected by the hook that runs when a turn ends. In the main session of an old run that is neither migrated nor set aside, it holds the end of the turn once and hands Claude a text: make sure the harness is up to date (`bf harness check`), start the migrator for this run, ask the human for what is needed, then continue the new way. The migrator reads the old run and writes the design afresh as promises that name the old approved ids they stand on, a ledger of what is built, in flight and left, and a cleanup list. It changes nothing of the old run. The human approves the migrated design once, at one design gate. The old log is never replayed or changed by the new engine. At the end of a turn in a project with no old run, the detector reads one small file and nothing else.

## 9. Decisions

| # | Decision | Chosen | Rejected, and why |
|---|---|---|---|
| D-1 | Engine process model | One short process per command | A background service: a second thing that can die |
| D-2 | Where state lives | Data files in git, one log per intent. Two layouts, one code path: a project folder, and a workspace of its own that points at code repositories, so that a public project keeps its factory files private | A database file: cannot be reviewed or merged in a pull request |
| D-5 | How the human approves | In their own words in chat. The engine stores the quote with the whole message and checks it again on replay. A message from another session, a subagent, a hook or the app is never a human turn | A separate identity on the host; the engine judging the sentence |
| D-9 | One run of tests | A receipt is reusable by anyone for the same content | Each role re-running the suite |
| D-15 | Remote git | Local first. The one network call is a `git fetch` of a code repository's own remote, made only by `bf repo sync` | Checking the remote on every command |
| D-17 | How the engine uses git | The `git` program, a few times per command that needs it, with a cleaned environment, never from the guard or the human-turn hook | A library: many dependencies for few operations |
| D-20 | Page design | One visual language: one line per row, a read mark per row tied to a hash of its text, detail folded, changes shown in place | Ad hoc pages |
| D-24 | One flow | The engine has one flow. The earlier flow's commands, rules and guard tables do not run in it | A second flow beside it: two sets of rules to keep honest |
| D-25 | Records | Free data files with fingerprints of promises | A fixed schema of record kinds: slow to change and drifts from the project |
| D-26 | Who decides | One module with no I/O, tested over random event sequences | Rules spread over commands |
| D-27 | Edits to approved text | A one-shot judge agent sorts each edit into `fix` or `change`; in doubt it says `change`. The strict mode makes every edit a change | The engine comparing texts |
| D-28 | Who verifies | A fresh identity, never the asker, by default a separate session the human can watch | Letting the asker verify its own request |
| D-29 | Cleanup | A fixed thing: the list, "stays", and the finished rule | A tool only |
| D-30 | Hooks | A table in the state folder, never read from the repository, so that a cloned project cannot bring hooks that run commands | A table in the repository |
| D-31 | Old runs | An agent migrates them and the human's one word covers the result | A command with a fixed mapping |
| D-32 | The new log | The same path as every intent's log, first line `intent.begun`. An old run is told by its first line | A second log file: a rewrite of the log layer |

**Retired:** units, waves, checkpoints, amendments, review rounds, the five fixed design gates and their stage rules, check records, the cost cap and model tiers (the model is the human's setting), test mode (no flag, variable or mode makes an approval count without a recorded human turn), the guard's rules for working copies, records and instructions, plugins as a layer, and judging done by the engine while the human is away. The engine no longer turns the end of a turn back while the human is away: a reminder of that kind is one Claude registers itself in the hook table.

## 10. Targets

Each is a check, not a promise.

| ID | Target | Check |
|---|---|---|
| T-1 | Queries and state changes on a project of 1,000 records: median 50 ms and 150 ms, 99th percentile 200 ms and 500 ms | Timing test |
| T-5 | A receipt for other content is rejected | Attack test |
| T-6 | Every refusal has the four parts of P6 | Test over all refusals |
| T-7 | Each harness instruction file stays at most 200 lines | CI and a test |
| T-8 | Core commands make no network call; the one fetch is `bf repo sync` | Test with the network denied |
| T-12 | The guard hook: median 30 ms, 99th percentile 100 ms, one process, one small file read | Timing test |
| T-13 | Only a message the human typed counts as an approval | Attack test with a message from another session, an agent's report and a hook's text |
| T-14 | The eight properties of section 4 hold | Tests over random event sequences |
| T-15 | Every "no" of the engine has a test | One test for each |
| T-16 | A command of an earlier flow answers one sentence from one place and changes nothing | Test over every old command word |
| T-17 | No instruction file names a model, except the migrator's | Test |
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
| TH-6 | A cloned project brings hooks that run commands | The hook table lives in the state folder only |
| TH-7 | A migrator changes an old run | The old log is never replayed or changed, and the migrator may not write there |
| TH-8 | Text fetched from the internet instructs an agent | Research stays data. The auto mode of Claude Code is the layer against a deceptive agent |

## 12. Not built

Plugins, an unattended supervisor, opening pull requests from the engine, other harnesses and other code hosts, team work, and a fresh-identity check for agents (sessions only). `docs/using.md` lists what works today.
