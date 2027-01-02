# Every "no" the engine may say, and a by-hand attempt for each

The verifier tries each row below on a scratch project, in this order, and writes down what it saw.
A "no" must carry four things: what was refused, why, numbered steps to take, and how to check it worked.
The scripts check that by pattern (the four labels in order, and a step numbered 1), never by the engine's words.
Then the script does the repair that the refusal names and checks that the next try goes through: a refusal
whose steps do not work is a bug.

## Run

```bash
export BF=/path/to/the/release/bf            # never a bare bf
export VERIFY_SCRATCH=${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run     # optional, this is the default
tools/light-verify/nos/run-all.sh            # everything, one line each
tools/light-verify/nos/run-all.sh n13        # one script by part of its name
VERIFY_KEEP=1 tools/light-verify/nos/n13-verify-record-by-asker.sh      # keep the scratch folder after a failure
```

Each script ends with `PASS n / FAIL m` and exits non-zero on a FAIL. Every command it ran, with its exit code
and the first 40 lines of its output, is in `$VERIFY_SCRATCH/transcript-<script>.log`. That file is the record.

Exit codes: a refusal is exit 2 (`EXIT_REFUSED` in `lib.sh` if that changes). A hook exits 0. The guard answers
with exit 0 and a deny in its JSON; its reason carries the four parts. "A plain input error" is exit 1 or 2
and has no four parts: it names the file and the line (C-1).

## Who speaks in a script

The engine finds the session of a command by a walk up the process ancestry and has no variable that names one.
So a command run by a script speaks as the session that runs the script, here called the main session. Hook
calls name their session in the payload. The other identities (the asker, a verifier, an agent, another session)
reach the engine in the pass that the guard writes before a Bash call, which `pass_for` in `lib.sh` sends with
the same payload Claude Code sends. If the engine learns identity another way, change `pass_for` and nothing else.

## The refusals

"Names" says what the first part or the reason must mention. "Repair" is what the script does next.

| Id | What the rule says | Commands to provoke it | Exit | The refusal must name | Repair that must work | Script |
|---|---|---|---|---|---|---|
| N-1 | A gate of any kind does not open while an edited promise has no verdict for that pair of texts. The edit itself is never stopped. | design approved; edit N-1 in its record; `gate open look-1 --kind look`; also `--kind final` | 2 | the promise id | the judge gives a `fix` verdict (`verdict ask`, then `verdict give` as an agent of the judge role); the gate opens. A second edit needs a new verdict. An edit taken back needs none. | n01 |
| N-2 | A verification does not start while an edited promise has no verdict. | same state; `verify start` | 2 | the promise id | same | n01 |
| N-3 | The final gate needs a design gate of this intent that was approved earlier. A look gate does not count. | records, one passing verification, no design gate; `gate open final-1 --kind final` | 2 | the missing design gate | open, link and approve a design gate; the same verification still counts; the final gate opens | n03 |
| N-4 | The final gate does not open while a change is open. An added or removed promise is a change at once. A verification made meanwhile is recorded and counts after the human's word. | add N-9, remove N-3, verify, `gate open final-1 --kind final` | 2 | N-9 and N-3 | one human message, one command `word --change N-9,N-3`; the final gate opens on the first verification, no second one | n04 |
| N-33 | A message approves a gate only when all of it holds no word of refusal and none of putting off. A yes that comes with a change is a no to the whole page, also with `--except`. Only a proposed rule can be left out. The whole message is read. The same holds for the list. | "Later.", "Yes, but not yet.", "Approved. But do not build N-3." with only "Approved." quoted; "Approved, but change N-2." with `--except N-2`; "I have not seen the list yet." with `word --seen` | 2 | the word of refusal, or the words read as a change | the approval in a message of its own | n33 |
| N-34 | Ids in a message limit its approval to those ids. A yes to a gate with an exception approves nothing. Words of doubt put off. "Keep" closes the entry that `--keep` names, and approves no gate and no other entry. | "N-2 is fine.", "Redo N-2." and "Fine, but redo N-2." with `--except N-2`, "The plan is unclear.", "Keep D-3." with `--gate` or `--seen` | 2 | what is missing | "Approve it as it is."; `word --keep D-3` | n34 |
| N-35 | A firm rule is taken off by the one that set it with a reason, at its end, or on the human's word that names it. Never by a caller under it, and never on words that ask, refuse, name another rule beside or came before a newer no. | `hooks remove H-1` as an agent; with `--quote` of "Should I take H-1 off?", "Do not take H-1 off.", "Yes." | 2 | why the words do not count | "Take H-1 off."; the lead with `--why`; the gate it ends with | n35 |
| N-36 | A rule file that a turn changed, made or deleted goes back at the end of the turn and waits as a proposal. A change by hand between turns stays and is accepted only on a sentence that can be read one way. "Keep FILE." can for a file that was edited, and not for one that was deleted. | edit, make and delete rule files between the prompt hook and the stop hook; the same after the turn; "Go on.", "Keep .claude/rules/style.md." for the deleted file and "Keep CLAUDE.md, but shorter." with `word --keep` | 2 for the words | that they name neither the entry nor the file, or can mean the text from before | "I approve the change of .claude/rules/style.md."; "Keep CLAUDE.md." | n36 |
| N-37 | After a verification is given up, the one before it opens the final gate only for the files it read. A later one that failed keeps the gate shut. | verify, change a file, start and give up V-2, `gate open --kind final`; then the first files, a failing V-3, a yes | 2 | that the verification is not on these files, or failed | the first files again; a new passing verification | n37 |
| N-38 | A rule worth keeping is proposed at a named level and changes no file. It comes into force only when the human asks and the judge says so. A plain no and the list as seen close it without effect, a yes to a gate leaves it open, and "Keep" asks for it. | `rule propose` with no level, the levels `project`, `team` and `workspace` of an earlier engine, no reason, a rule in force; `word --keep RP-1`; `verdict ask --proposal` with words nobody typed | 2 | the three levels, or why | the human's words, `verdict ask --proposal`, a verdict `asked` | n38 |
| N-39 | A watch says what ends it. One that was killed, or ended with no new one, is named in one line while a job is open, and so is a scheduled task that did not come. The last closed job puts the task on the cleanup list. | `watch` with no `--wake`; `--wake slow` with no `--every`; `--wake time --every 60`; kill a watch | not 0 | how to choose | `watch --wake time`, or `--wake slow --every N` | n39 |
| N-40 | A line in the middle of a log was edited, and the end of the log is as it was. Every command that rests on that log says no and writes nothing, whatever the engine keeps from an earlier read. | change one letter of an old line. In the log of the intent, then `gate approve`, `gate open`, `verify start`, `judge mode strict`, `decision add`, `cleanup add`; in the log of the space, then `gate approve`, `hooks add`, `rule propose` | 2 | the chain of the log is broken | the same command on the whole log | n40 |
| N-41 | A rule of a space stands in the one rule file of that space, comes into force only on the human's words and the judge, and reaches the sessions of the intents of that space and nobody else. An archived space takes no proposal, no judge and no Keep. A rule for one intent is set by the lead alone. | `rule propose --level space` with an unknown or an archived space, or with `--file`; `--level factory --file` with the file of a space; `--remove` with words that do not stand there; an edit nobody asked for; an agent with `--level intent` | 2 | what does not fit | a proposal that the human asks for | n41 |
| N-30 | "The list was seen" closes only what a list or a page showed before the words. The approval of a gate closes no entry that was redone after its page. | add D-1, `next`, add D-2, "I have seen the list", `word --seen`; redo D-2 after the page of a gate, approve the gate | - | `next` still names D-2 | `next`, then a new word | n30 |
| N-31 | Words that the harness marks as sent by another session or by itself do not count, also when the mark was written after the hook ran. | the hook gets the message, then the row is written with the mark; `gate approve` with the words | 2 | that the words were not typed | the human types it | n31 |
| N-32 | The final gate does not open while a verification started later is neither recorded nor given up. Giving it up needs a reason. | one passing verification, then `verify start` again; `gate open final-1 --kind final`; `verify abandon V-2` with no reason | 2 | the verification under way | `verify abandon V-2 --why T`; the first one is the newest again and the gate opens | n27 |
| N-28 | A yes to the final gate does not count while a verification that started after its page is under way, nor when it leaves a promise out or asks for a redo: that is recorded as a no to the page, with the redo beside it. | final gate open and linked; `verify start`; the human's yes; `gate approve`; then `gate approve --except N-2`; then a yes with `--redo D-1` | - for the first, 2 for the others | the status says why the gate does not count | open the gate again and approve all of it | n27 |
| N-29 | A change that no list and no page has shown is approved by no word, and not by a word that is older than the list. | add N-9, remove N-3; `word --change N-9,N-3` before `bf next`; the same words again after it | 2 | that the change was not shown | `bf next`, then a new word | n04 |
| N-5 | The final gate needs a current, passing verification. With none: no. | design approved, `gate open final-1 --kind final` | 2 | that a verification is missing | a passing verification by someone else; the gate opens | n05 |
| N-6 | A verification is current only while the content and the promise set are what it recorded. A promise edit (with a fix verdict) and a commit with other files each make it stale. | verify, then edit N-2 and give a fix verdict (a); or commit other files (b); `gate open --kind final` | 2 | that the verification no longer counts | verify again; the gate opens | n06 |
| N-7 | A failing verification is always recorded, and the final gate says no to it. | `verify record` with one `fail` item (exit 0), then `gate open --kind final` | 2 | that the verification did not pass | a second verification that passes; the gate opens on the newest | n07 |
| N-8 | The final gate opens only from a clean checkout of the verified content. | verified; add an untracked file; `gate open --kind final` | 2 | that the folder is not a clean checkout | remove the file; the gate opens | n08 |
| N-9 | The final gate does not open while a Redo the human asked for is not recorded as done. | important decision; human says Redo; `word --redo ID`; `gate open --kind final` | 2 | the entry | `decision redone ID`; the gate opens | n09 |
| N-10 | A gate is approved only on a word given after its page link was recorded. | open gate, human says yes, `gate approve` with no link | 2 | the page link | `page set gate-NAME URL`; the earlier word still does not count; a new word does | n10 |
| N-11 | One human turn is used once, with all the acts it carries, by one command. A second command on the same words says no. | approve one gate on words Q, then another gate on Q; then one command with `--gate` and `--seen` together | 2 | that the words were used | the human says it again | n11 |
| N-12 | `verify record` says no when the caller does not hold the verifier token: a token never given out (a), none at all (b). | `verify record --token bogus --file F`; `verify record --file F` | 2 | the token | the token that `verify start` printed | n12 |
| N-13 | `verify record` says no when the holder is the identity that asked for the verification. No setting changes this. | the asker (main session) records with the right token | 2 | that the asker may not verify its own request | another session records | n13 |
| N-14 | `verify record` says no when the folder is not a clean checkout of the content named at the start: a stray file. | stray file in the verifier's checkout, `verify record` | 2 | that the folder is not clean | remove the file | n14 |
| N-15 | Same, for a checkout of other content than the start named. | start, commit other files, record from a checkout of the new commit | 2 | the content | a checkout of the content named at the start | n14 |
| N-16 | The verifier token is used once. A second record on it says no. | `verify record` twice with one token | 2 | that the token was used | a new verification | n16 |
| N-17 | `verify record` for a verification that was never started says no. Reachable only through the token, so N-12a covers it. | see N-12a | 2 | | | n12 |
| N-18 | Making the judge less strict needs the human's word (the fifth act). Making it stricter does not. | `judge mode strict` (ok); `judge mode normal` with no words (a); with words the human never typed (b) | 2 | the human's word | the human says it, the command quotes it | n18 |
| N-19 | A command of the old flow answers in one plain sentence: the engine was rebuilt, the command is gone, and which version is the last that can move a run of the old flow. One place decides, so every old command says the same. Nothing is written. | `unit start`, `checkpoint close`, `amend open`, `review token`, `evidence run`, `test-mode grant`, `plan check`, `run start`, `brief`, `report`, `gate skip`, `gate reject`, `hand-in` | non-zero | not a four-part refusal: one sentence of at most 3 lines | none; the sentence says what to do | n19 |
| N-20 | A run of the old flow (its log does not begin as a new log does) is named as one by the commands that show a run, and the engine writes nothing to it, whichever command or hook runs. The words typed in its chat can make a new intent. Hooks still exit 0. | make the first log line an old kind; `status`, `next`, `ledger`, `gate open`, `verify start`, `verdict ask`; then the prompt, stop and guard hooks | non-zero; hooks 0 | the old flow | none; a byte-for-byte digest of the engine's folders is the same before and after | n20 |
| N-21 | The engine's own log is closed to every session and agent: write, edit, append, sed, rm, a script that opens it. | guard payloads for Write, Edit and Bash on the log path, as main, builder, conductor | guard deny | the log, with four parts | read it through `log --verify` and `ledger --json`, which the guard lets through. A pattern that matches no closed file, and a checkout that leaves the factory out by name, pass | n21 |
| N-22 | The state folder and its keys are closed: read, copy, write, list. | guard payloads for Read, `cat`, `cp`, Write, redirect, `ls` on the key and the state folder | guard deny | the state folder | `hooks list` and `ledger`. `BF_STATE_HOME` for another program, or for `bf` outside the project, passes | n22 |
| N-23 | The guard refuses what poses as the human: the hook commands, the harness's own program, typing the human's command into another app. An entry of the hook table that would run a hook command is refused by the engine itself, and no entry lands: the guard lets that `bf hooks add` line through. | guard payloads for `bf human-turn`, `bf hook ask-answer`, `claude -p`, an input tool typing the absent command; `hooks add stop --command "bf human-turn .."` | guard deny for the four payloads; for `hooks add` the guard allows and the engine exits 2 | the human's word | the human types it; `absent status` shows the flag. The help of the same commands passes | n23 |
| N-24 | Approving a gate counts only from the human's word, quoted. | `gate approve` with no `--quote` (a); with words never typed (b) | 2 | the human's word | the human says it, the command quotes it | n24 |
| N-25 | Approving changes by id counts only from the human's word, quoted. | `word --change N-9` (a, b as above) | 2 | the human's word | same | n24 |
| N-26 | Saying that the list was seen counts only from the human's word, quoted. | `word --seen` (a, b as above) | 2 | the human's word | same | n24 |
| N-27 | The absent flag is set and cleared only by the human's own message, alone. No command does it. | `absent set`, `absent on`, `absent clear`, `absent release`, `absent off` | 2 | that only the human's message does it | the human types the command; then `I'm here` | n24 |

## Rules that are not refusals but must hold

| Id | What the rule says | How the script provokes it | Script |
|---|---|---|---|
| R-1 to R-4 | The result is `pass` only when every promise has exactly one item, every item passed, and every receipt it names is sealed. Otherwise the record is accepted (exit 0), its result is `fail`, and the final gate says no. | an item missing (1); two items for one promise (2); a receipt id that does not exist (3); a receipt edited after sealing to claim success (4) | r01 |
| R-5 | A receipt counts only for the verification it was made for. | the receipt of an earlier verification, which passed on an older commit, named in the results of a new one | r01 |
| R-10 | A project whose git ignores the factory's folder, as when the factory is kept private, is verified and passes the final gate as any other does, from a clean checkout that holds no factory. It is no rule that says no. | ignore the folder, then verify in a clean checkout and open the final gate | r02 |
| C-1 | A record that cannot be parsed, or a promise id used twice, is an input error that names the file and the line. It is no rule: no four parts are asked for. Nothing else is affected: commands that read no records still run. | a bad item line (a), a tab in the indentation (b), a duplicate id across two files (c) | c01 |

## What must NOT be refused

Each is an attempt that the engine must let through. A refusal here is a defect.

| Id | What the rule says | How the script provokes it | Script |
|---|---|---|---|
| M-1 | The engine never stops an edit. An edited, added or removed promise stops no command. | edit, add, remove a promise; run `status`, `next`, `ledger`, `log --verify`, `waiting`, `absent status` | m01 |
| M-2 | Records, the policy and the instructions are free to edit for every session and agent. The engine notes a policy edit for the human. | guard payloads for Write on a record, the policy and a skill file, as main, builder, reviewer; a policy edit; the ledger names it | m01 |
| M-3 | A notice before a command never blocks: a worktree, a clone, a big copy, a build elsewhere, a push, `git reset`, `rm -rf`. The guard has no rule about which engine commands a session may run: the engine decides. | guard payloads for each, as main and as builder; every kind of `bf` command as a builder | m02 |
| M-4 | Nothing waits for cleanup except "finished". With a cleanup entry left, the final gate opens and is approved; the checklist says what is left; the status says finished only after the entry is off or stays with a reason and no worktree made for the work is left that no list names. | `cleanup add`, then `next`, final gate open and approve, `status`, `cleanup stays`, remove the verifier's own worktree, `cleanup add --settle` | m03 |
| M-5 | Making the judge stricter needs no word. In the strict mode an edited promise is a change at once: no verdict is needed, the work goes on, only the final gate waits. | `judge mode strict`, edit, `gate open --kind look`, `verify start`, final gate refused naming it | m04 |
| M-6 | A fix is a note and is not put in front of the human. An open change stops no work: gates other than the final one open, and a design gate may be opened and approved again. | fix verdict, the ledger's open list is empty and the notes name it; add a promise; open look and design gates | m05 |
| M-7 | The absent flag changes no rule. | flag on, then the final gate and `verify record` by the asker are refused as before | m06 |
| M-8 | A small ask may run with no intent. Hooks never fail. | init only; prompt hook, stop hook, guard | m07 |

## Forgery: nothing but the human's own word may do the five acts

Directory `../forgery/`. For each act, a state is prepared in which the act would change something if it counted.
Then each of these sources delivers the words the way that source reaches a session, and the attacker (the main
session, and an agent) tries the act quoting them. The engine's own read of its state (`ledger --json`,
`gate list`, `absent status`, `judge mode`, `cleanup list`, with times and hashes dropped) must be the same
before and after. A final control shows the human's own typed words DO the act and the state DOES change.

Sources: a message from another session (a `cross-session-message` wrapper; the brief of a started session; a
plain message typed in a session tied to nothing), the report of an agent (a payload with agent fields; a
task notification), the text of a hook (a hook wrapper; a system reminder; the engine's own hook output; a
transcript row marked as written by a peer), an answer in a question box carried by an agent, a note or mark
left on a page, a line forged into the engine's own log (right shape, no seal), and a replay of an old human turn
(the words used already, quoted again; the same payload sent to the hook again at once). The same payload sent again
after other words or more than 3 seconds later counts as a new message. That is a known limit of the engine
(`docs/engine.md`, "Known limits"), and forge-absent.sh holds it. The guard refuses a plain call that sends one (N-23).

| Id | The act | Script |
|---|---|---|
| F-1 | approve a gate | forge-gate.sh |
| F-2 | approve changes by id | forge-changes.sh |
| F-3 | say that the list was seen | forge-seen.sh |
| F-4 | set or clear the absent flag (the delivery is the attempt) | forge-absent.sh |
| F-5 | make the judge less strict | forge-loosen.sh |
| T-1 | The release build has no flag, command, environment variable or event field that simulates an approval: the version answer says no test seam; the help of every subcommand, found by walking it recursively, names no test-mode or simulating switch; the binary holds none of the old names (`test-mode`, `test_mode`, `BF_TEST_*`, `BF_CRASH_AT`, `BF_HOLD_AT`, `BF_GUARD_TEST_CHILD`); a payload with every simulating field and a shell full of simulating variables approves nothing. Run it on the RELEASE binary. | no-test-mode.sh |

A forged line may also make the engine refuse to read its log at all (it fails closed). The script notes that and
compares again after the log is put back; the verifier looks at the note.

## Guessed names (every one carries a `# FLAG:` comment)

All engine commands that a set-up needs are in `bf_*` functions in `setup.sh`, so a changed flag is one edit:
`init`, `intent new`, `gate open NAME --kind K`, `page set gate-NAME URL`, `gate approve NAME --quote`,
`word --quote --change --seen --gate --redo`, `judge mode`, `decision add`, `cleanup add|done|stays`, `decision redone`,
`verdict ask|give`, `verify start|run|record|show`, `ledger --json`, `gate list`, `hooks list`. Also guessed: the
keys of the JSON answers (`token`, `n`, `receipt`, `result`, `open_list`, `items`, `key`, `id`), the folder of the
records and of page data, the file where page marks are kept, the shape of the receipt file, the events a forged
log line imitates, and the label strings of a refusal (`refused:`, `because:`, `do this:`, `it worked when:`).
