# The `bf` commands

One line each. `bf help` and `bf <command> --help` give the flags. The engine never refuses a command because of what you edited or ran. It says "no" only to its own acts (open a gate, record a verification, call an intent finished), and each "no" says what, why, the steps to take and how to check.

"Human's word" means the command needs `--quote` of what the human typed in this turn.

## The six fixed things

| Command | What it is for | Who |
|---|---|---|
| `bf intent new` | Start an intent: its records folder and its log | main session |
| `bf word --quote "..." [--gate NAME [--except ID,..]] [--change ID,..] [--seen]` | Record one human turn once, with every act it holds: approve a gate, approve changes by id, the list was seen, less strict judge, absent or back. `bf gate approve` and `bf judge mode` are thin forms of it | human's word |
| `bf gate open NAME --kind design\|look\|final` | Open a gate: keep a snapshot of the promises and write its page data with the open list | main session |
| `bf gate list` / `bf gate show NAME` | Read gates, snapshots, page links and approvals | anyone |
| `bf page set gate-NAME <url>` | Tell the engine the link of the page built for a gate | main session |
| `bf verdict ask` | List edited promises without a verdict, issue the judge's token, print both texts | main session |
| `bf verdict give --token T --file F` | The judge's answer: `fix` or `change` for each edit | judge |
| `bf decision add --important\|--note --what .. --why .. [--undo .. --redo-cost ..]` | Add a decision. Important ones go in front of the human | anyone |
| `bf verify start` | Start the final verification: print the brief and the verifier's token | main session or conductor |
| `bf verify run --token T NAME -- COMMAND` | Run a check through the engine and write a sealed receipt | verifier |
| `bf verify record --token T --file F --dir PATH` | Record the verifier's results | verifier |
| `bf verify show [V-n]` | Read a verification: who, content, each promise's result | anyone |
| `bf cleanup add KIND TARGET --why ..` | Put a worktree, build folder, copy, clone, session or process on the list | anyone |
| `bf cleanup done KEY` / `bf cleanup stays KEY --why ..` | Take an entry off, or mark that it stays, with a reason a human can read | anyone |
| `bf cleanup list [--json]` | The list with sizes, and worktrees that no entry names | anyone |
| `bf absent` | Read the absent flag. Set or clear it through `bf word` | anyone |

## Tools around them

| Command | What it is for |
|---|---|
| `bf next` | A checklist of what may have been forgotten. It gives no directive |
| `bf status`, `bf waiting`, `bf progress` | What the engine knows, what waits for the human, the status line |
| `bf ledger [--json]` | Your ledger read back with what the engine knows |
| `bf hooks add\|remove\|list` | Your own reminders, notices before a command, engine actions and commands, registered per event. Every one is listed |
| `bf harness check [--json]` | Compare this folder's `.claude` with what the engine ships. Changes nothing |
| `bf judge mode normal\|strict` | How strict the judge is. Loosening needs the human's word |
| `bf render`, `bf view` | Build page data and pages |
| `bf oldrun start RUN --to INTENT` / `done RUN` / `aside RUN --why ..` / `list` | Record that an old run began migrating, is migrated, or is set aside |
| `bf oldrun facts RUN [--json]` | Read what an old run's human approved, read only (the migrator uses it) |
| `bf log --verify`, `bf doctor` | Check the engine's log and the engine's own health |
| `bf repo ...` | Add and sync the code repositories of a workspace |

## The engine's own parts

`bf human-turn`, `bf hook <event>` and `bf guard` are called by the harness's hooks. Do not run them by hand. A command of the earlier flow (units, checkpoints, amendments, reviews, checks and the rest) answers with one sentence that it is gone.
