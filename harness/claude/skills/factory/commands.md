# The `bf` commands

One line each, with the flags. `bf help` prints the command words and few of the flags, and `bf intent new --help` prints the forms of that command with their flags. Every command that prints data takes `--json`. By itself the engine refuses no command, whatever you edited or ran. It says "no" only to its own acts (open a gate, record a verification, call an intent finished, hand back with a firm duty that has neither proof nor reason), and each "no" says what, why, the steps to take and how to check. A command is stopped only by a limit that a lead set for those under it.

"Human's word" means the command needs `--quote` of what the human typed in this turn.

A session that works on no intent, such as a conductor's or a verifier's, adds `--intent NAME` to every command, and `--space NAME` when the intent is in another space. IDS is a list with commas.

## The six fixed things

| Command | What it is for | Who |
|---|---|---|
| `bf intent new NAME --quote "..."` | Start an intent on the human's words: its records folder and its log. The session then works on it | human's word |
| `bf word --quote "..." [--gate NAME [--except IDS]] [--change IDS] [--seen] [--keep IDS] [--redo IDS] [--decline IDS] [--absent\|--back] [--loosen-judge]` | Record one human turn once, with every act it holds: approve a gate, approve changes by id, keep or redo lines of the list, the list was seen, less strict judge, absent or back. A yes with a change in words the engine knows is recorded as a no to the gate and refused. A yes to a gate also closes the open list of its page, and the answer names each entry: tell the human. `--except` leaves only a proposed rule (`RP-1`) out of a gate. `--redo` beside a gate records what to redo with the no. `--loosen-judge` lets the judge go back to `normal`. `bf gate approve NAME --quote ".."` and `bf judge mode normal --quote ".."` are thin forms of it | human's word |
| `bf gate open NAME --kind design\|look\|final [--file PATH] [--dir NAME=PATH]` | Open a gate: keep a snapshot of the promises and write its page data with the open list. `--file` names the record to show, and a final gate takes none. `--dir` names the folder of another repository | main session |
| `bf gate list` / `bf gate show NAME` | Read gates, snapshots, page links and approvals | anyone |
| `bf page set gate-NAME <url> [--built FOLDER]` / `bf page set gate-NAME --chat` / `bf page list` | Tell the engine the link of the page built for a gate, with the folder when it is an article that the page tool checked, say that its whole text was shown in the chat, or read the links | main session |
| `bf verdict ask` | List edited promises without a verdict, issue the judge's token, print both texts | main session |
| `bf verdict ask --rule <path> --quote <words>` | Ask whether the human's words ask for the change of a rule file (`--proposal <id>` for a proposed rule or a change that went back) | main session |
| `bf rule propose --level factory\|space --text "<rule>" --why ".." [--space NAME] [--file PATH]` | Put a rule worth keeping on the list for the human, at any time. The rule file stays as it is. `--change "<rule as it stands>"` beside `--text` changes that rule, `--remove "<rule as it stands>"` in place of `--text` takes it out, and `--new FILE` proposes a whole new text of the file. `--file` names a rule file of the factory. A space has one, its `rules.md` | anyone |
| `bf rule propose --level intent --text "<rule>" --why ".."` | Set a rule for this intent: it writes an item of kind `rule` into the record `rules.md`, and it holds at once | main session |
| `bf verdict give --token T --file F` | The judge's answer, one line for each edit: `- ID \| fix or change \| One sentence why.` `--file -` reads it from standard input. A refused try uses the token up: ask again | judge |
| `bf decision add --important\|--note --what .. --why .. [--undo .. --redo-cost ..]` | Add a decision. An important one goes in front of the human and needs both `--undo` and `--redo-cost` | anyone |
| `bf decision list` | What is open for the human now, and the notes | anyone |
| `bf decision redone ID` | An entry the human asked to redo is redone, so it waits for them again | main session or conductor |
| `bf change file ID --undo .. --redo-cost ..` | How to take back an open change and what a redo costs, shown beside it on the list | whoever made the change |
| `bf verify start [--dir NAME=PATH]` | Start the final verification: print the brief and the verifier's token. Add how to run the product when you hand it over | main session or conductor |
| `bf check add NAME [--repo R] --why ".." -- PROGRAM ARGS` / `bf check drop NAME --why ".."` | Register a command that a verification or a duty runs by its name, or take it off, which ends its receipts. One program with its arguments; steps go into a script in the repository. `--repo` is needed with several repositories | main session |
| `bf check ask NAME [--repo R] --token T --why ".." -- PROGRAM ARGS` | Ask the main session for a check that is not there | verifier |
| `bf check decline NAME --why ".."` | Say no to what a verifier asked for. The human sees it on the final page | main session |
| `bf check security clean\|open --saw ".." [--did agent\|session\|human] [--repo NAME] [--dir NAME=PATH]` | Record a security pass on the content as it is now: `clean`, or `open` when something found is still open. `--saw` is one line on what was looked at, for `open` on what was found. Each open one is a finding with an id: fix it, then record a new pass, or mark it as fixed, or set it aside. `--did` names who did a pass that you record for them. It holds up nothing | anyone |
| `bf check security aside ID --why ".." [--quote ".."]` | Set an open security finding aside for later. The page of the final gate names it until it is marked as fixed, and `bf decision list` keeps it | main session |
| `bf check security fixed ID --why ".."` | Mark a security finding as fixed, an open one or one that was set aside. The page of the final gate stops naming it, and `bf decision list` keeps it with the reason | main session |
| `bf check list` | The checks with their commands, those taken off, and what was asked for | anyone |
| `bf verify run --token T NAME` | Run a registered check in a checkout of the commit that the engine makes, and write a sealed receipt | verifier |
| `bf verify record --token T --file F --dir PATH` | Record the verifier's results, one `pass` or `fail` item with its proof for each promise. With several repositories give one `--dir NAME=PATH` for each | verifier |
| `bf verify abandon V-n --why T` | Give up a verification that was started and will not be recorded; until then the final gate stays shut | main session or conductor |
| `bf verify show [V-n]` | Read a verification: who, content, each promise's result | anyone |
| `bf cleanup add KIND TARGET [TARGET ..] --why ..` | Put a thing on the list, or several with one reason. KIND is `worktree`, `build`, `copy`, `clone`, `session`, `process` or `other`, which also takes a branch. `--key K` names the entry yourself. `--remote` says that the thing lives on the remote | anyone |
| `bf cleanup done KEY [KEY ..]` / `bf cleanup stays KEY [KEY ..] --why ..` | Take an entry off, or mark that it stays, with a reason a human can read. `done` needs `--why` too for an entry of another machine, and for a key that starts with `from-` | anyone |
| `bf cleanup list [--no-size]` | The list with sizes, and worktrees that no entry names | anyone |
| `bf absent status` | Read the absent flag. Set or clear it through `bf word` | anyone |

## Tools around them

| Command | What it is for |
|---|---|
| `bf next` | A checklist of what may have been forgotten, the policy's advice and its section `## The way of building` in full. It gives no directive |
| `bf glossary --json` | Every id with its kind and title, for a page you write yourself |
| `bf status`, `bf waiting`, `bf progress` | What the engine knows, what waits for the human, the status line |
| `bf ledger [--json]` | Your ledger read back, with what waits for the human and the checklist |
| `bf policy [--all]` | The start of the policy text `factory/policy.md`, or all of it |
| `bf audit` | Each decision made from the human's words, with the quote and the whole message |
| `bf job list` / `bf job show NAME` | The jobs written for other sessions with their state and hand-back, or one job with the folder of the records, the policy's advice and the section on the way of building. Both work without `--intent`, unless several intents hold that name |
| `bf job handback NAME [--reason DUTY=".."]... [--state WORD]` | Hand a job back with one line for each duty: its proof, or "missing". A missing firm duty needs a reason |
| `bf duty add NAME --for everyone\|session:ID\|role:AGENT --proof check\|record\|evidence --why ".." [--firm] [--check CHECK] [--quote ".."]` | Set what a worker shows before it hands work back. The lead's |
| `bf duty drop NAME --why ".." [--quote ".."]` / `bf duty list` | Take a duty off, or see each with its proofs |
| `bf duty run NAME [--repo R] [-- COMMAND]` / `bf duty prove NAME --file PATH [--job JOB]` | Show a duty: run its check, or attach a record or evidence. Give `--job` whenever a record is about one job; attached from another session, it counts only with it |
| `bf pulse` | How the build is doing, in numbers: what landed, also by hour, what is finished and did not land and what it waits for, what waits, the longest wait, the checks, the open lines of `factory/slowness.md`, and since when nothing moved |
| `bf pulse record NAME passed\|failed [--minutes N] [--repo R]` | Record a check that ran on a remote machine, so that the pulse counts it. It proves nothing |
| `bf watch --wake time [--minutes N] [--slow-after N] [--remote]` | The pulse, waiting, for a session that nothing else wakes by the clock. Start it in the background: it ends when a slow place shows that you were not told of, or after 15 minutes. `--remote` also fetches, for sessions on other machines |
| `bf watch --wake slow --every N [...]` | The same where a scheduled task wakes the session every N minutes: it ends for a slow place alone. `--minutes` is then how long it lives, 100 unless named: just under a limit of two hours for background commands, so give another where the harness has another limit |
| `bf sync [--check\|--waiting\|--solved COMMIT\|--let-go NAME --quote W]` | Commit the factory's own files, bring in the remote's and push. It finds the branch for them by itself and says which and why. In a project folder a commit with a product file on the main branch stops it: ask the human, then run the push that the "no" prints, or the command that keeps the commit back. `--check` changes nothing and says what the remote lacks. `--waiting` pushes to this machine's waiting branch, for a session that may not push to the state branch. `--solved` goes on after a conflict that you settled in the files, with the commit that the "no" names. `--let-go` goes on although a receipt or a kept file was changed, on the human's word that names it |
| `bf sync --send yes --quote W` / `bf sync --send no` / `bf sync --state-branch NAME` / `bf sync --on-remote NAME` | The human's answer before the first push to a branch of an address. The question has to name both, or their typed words the address; a yes counts for that branch alone; another branch for the factory's state; the remote, where several could hold it. The "no" of `bf sync` prints each with its names filled in, so the human picks and types none |
| `bf cloud setup [--from-source]` | Print the script that puts `bf` on a cloud machine, for the setup step of its environment. It does nothing else |
| `bf hooks add EVENT` with one of `--reminder T`, `--notice T`, `--engine NAME`, `--command CMD` | Register your own reminder, notice before a command, engine action (`ledger`, `checklist`, `cleanup-list`, and `pulse` on `stop`) or command. Narrow it with `--tool NAME`, `--match PATTERN` (such as `git push *`), `--path GLOB` (the file a tool writes), `--scope everyone\|session:ID\|role:AGENT` and `--end always\|once\|gate:NAME`. Events and limits are below |
| `bf hooks add pre-tool --refuse "what is off limits and why"` with `--tool`, `--match` or `--path` | Stop a matching call of the sessions and agents under you. The main session sets it, or a session it named, or anyone with `--quote` of the human's words |
| `bf hooks list` / `bf hooks remove H-n [--why ".."] [--quote ".."]` | Every entry, or take one out. A refusal needs the reason. A quote that takes a rule off has the word for it right beside the name, such as "Take H-3 off.", in a message that says nothing against it, asks nothing and takes no other rule off. An answer picked in a question box has to name the rule itself. The words are `removal_words` in the policy, English by default. For `bf duty drop` it holds the word duty too: "Take the duty tests off." |
| `bf hooks setter add\|drop SESSION` | Name one more session that may set rules for others, or take the name off. The main session only, and never for itself: it sets rules already |
| `bf harness check` | Compare this folder's `.claude` with what the engine ships. Changes nothing. When it is out of date, run the `install.sh --update` that it prints yourself, before the next gate, and say so in one line. Ask only about a file that somebody changed by hand, once, with the difference and whether to move their lines into a file of their own, or when a verification or a final gate is open |
| `bf judge mode [normal\|strict] [--quote ".."]` | How strict the judge is. In `strict` mode every edit of a promise is a change at once and no judge is asked. Going back to `normal` needs the human's word |
| `bf oldrun start RUN --to INTENT` / `done RUN` / `aside RUN --why ..` / `list` | Record that an old run began migrating, is migrated, or is set aside. `done` refuses while the check names a gap, an item of the new files is unread, failed or gone from the reading, or something waits for the human: a proposed rule, the approval of the design and of what is not carried, something the main session cleared, or approved files on no branch of the project. From outside the project name its folder: `bf -C PROJECT oldrun list` |
| `bf oldrun facts RUN [ID ..] [--kind KIND] [--json]` | Read what an old run's human approved, read only (the migrator uses it). Ids, a kind or both narrow it, because all of it can be megabytes |
| `bf oldrun units RUN [ID ..] [--json]` | The numbered sentences and list entries of each approved text of an old run, with the pin that a new record names them by |
| `bf oldrun check RUN --records DIR` | Whether every unit of the approved texts is named by a new record or left out with a reason, whether each rule accepted there is in force, proposed or declined since, and whether every item was read and passed. It counts the lines that are the approved words and those that were rewritten. It ends without an error only when all of this holds |
| `bf oldrun outside [RUN] [--all] [--json]` | The approved files that no main branch holds, of one old run or of all. Run it before a worktree, clone or branch of an old run is taken away. `--all` names every file of a folder |
| `bf oldrun outside-ask RUN` | Put the approved files that no branch of the project has on the human's list as one entry. `done` refuses until they are on a branch or the human has answered. An answer holds for the whole working copy, and a place of another intent is left out. The main session only, alone on its line |
| `bf oldrun readback RUN --records DIR [ITEM ..] [--part N/M] [--blind]` | Print each new item with the units of the approved texts that it names, which of its lines are the approved words and which were rewritten, and the mark that a verdict on it names. `--part` prints one of the M parts that `bf oldrun ask` names. `--blind` prints the lines of each promise without their brackets, and all units of the texts they draw on |
| `bf oldrun ask RUN --records DIR` | Ask for the reading of the new files: a token, the number of items and of parts, and what to tell the readers. The main session runs it, alone on its line, and an agent is refused |
| `bf oldrun read RUN --records DIR --token T --file F` | A reader's verdicts, one entry for each item: `- N-4 \| pass \| One sentence.` or `fail`, under it `mark: MARK` from the read-back, and for a passed promise `keeps: ID NUMBER \| A sentence of the promise.` for each unit, but not for a line that is proven to be the approved words. A blind reader writes `- N-4 \| units \| One sentence.` with a `line: N \| UNITS` for each line. A promise that names units needs both in the first round. Alone on its line. Refused for whoever asked and for the migrator |
| `bf oldrun clear RUN ITEM --records DIR --why ..` | Let an item stand that a reader failed wrongly, or let one go that left the reading. It goes on the human's list, and `done` waits for their answer. A failed item still needs its readers. When the human asks to redo that entry, the fail counts again. The main session only, alone on its line |
| `bf log [--tail N]`, `bf log --whole N`, `bf log --verify [--all]`, `bf doctor [--perf]` | Read the engine's log or one event of it in full, check it, and check the engine's own health or its speed |
| `bf head accept --quote ".."` | Take a log that does not match its head as it stands. Human's word |
| `bf scan secrets\|licences` | Look for secrets in the files and the history, or check the licences of the dependencies |
| `bf intent list [--all] [--all-spaces]` | The intents and what each waits for. `bf intent new` also takes `--do-not-make-current` |
| `bf intent use\|archive\|unarchive NAME --quote ".."` | Work on an intent in this session, close one or bring it back. Human's word. For `use` the main session quotes words that mean the intent, also without its name; `unarchive`, and `archive` after such a tie, need the name in the words or in the question of a pick |
| `bf space list`, `bf space show`, `bf space new\|use\|archive\|unarchive NAME --quote ".."` | Groups of intents. Changing them needs the human's word |
| `bf init [--workspace] [--name NAME] [--new-key]` | Set up a project folder or a workspace. `--new-key` is for a project whose key is lost |
| `bf repo add NAME PATH [--branch B] [--public true\|false]` / `bf repo list` / `bf repo sync [NAME] [--quote ".."]` | Add, show and update the code repositories of a workspace. `--public` says whether strangers can read it, for the notice before a push |

## Events of the hook table

- Any action works on `stop`, `subagent-stop`, `start`, `prompt`, `pre-tool`, `post-tool` and `ask-answer`. A `--notice` and a `--refuse` work only on `pre-tool`.
- `permission`, `elicitation`, `idle`, `pre-compact` and `session-end` carry no text to Claude, so they take only `--engine` and `--command`.
- `watch` is each look of `bf watch`. It takes `--command`, where each line printed is a slow place, and `--reminder`, which comes with every report.
- `--tool`, `--match` and `--path` work on the tool events `pre-tool`, `post-tool`, `permission` and `ask-answer`.
- `--match` is compared word by word from the name of the program on, and a `*` at its end takes the rest of the command: `touch frozen*` fits `touch frozen-a.txt` and not `cat frozen-a.txt`. A pattern that begins with `*`, or that no command can fit, such as `git -C src push*`, is refused, and the answer names the form that works.
- `bf word` can leave out entries that a message of many lines says no to, and says "these stay open". Tell the human which entries stayed open, and ask about them. It also prints the lines that counted for no entry: stop and ask only if one of them takes an answer back, limits it or asks to wait, and else go on without a question.
- `role:AGENT` is the type of an agent, such as `verifier`, and never fits a session. A reminder on `stop` holds the turn once.

## The engine's own parts

`bf human-turn`, `bf hook <event>` and `bf guard` are called by the harness's hooks. Do not run them by hand. A command of the earlier flow (units, checkpoints, amendments, reviews, checks and the rest) answers with one sentence that it is gone.
