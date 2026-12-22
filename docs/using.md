# Using Black Factory

This page takes you from nothing to a running factory on a project of your own. For a short checklist of the first run, see [first-run.md](first-run.md). You need Rust, Claude Code, `git` and `python3`.

## 1. How it works in one minute

You say what you want and make the design decisions. A Claude Code session plans and orders the work itself, and the engine (`bf`) remembers the few things that must stay honest, so that no session or agent forgets one.

- **Design.** The main session, the one you type in, works the design out in its own order and gives you a page with read marks. You say what to change. When you approve, the promises on the page are fixed.
- **Build.** The main session builds, alone or through conductors it starts. Nothing in the engine fixes the order, the split or the checks. You are asked only for what it cannot decide.
- **Verification.** Someone who did not build it checks the result against the promises, with proof for each. Nothing is shown to you as done without it.
- **Records.** Everything is stored as small text files, in git, inside your project or in a workspace of its own (section 3). The engine's secrets live outside, in a state folder (section 9).

## 2. Build the engine

1. Clone this repository and go into it.
2. Build:
   ```bash
   cargo build --release
   ```
3. The binary is `target/release/bf`. Put it on your `PATH`, for example:
   ```bash
   mkdir -p ~/.local/bin && ln -sf "$PWD/target/release/bf" ~/.local/bin/bf
   ```
4. Check it:
   ```bash
   bf --help
   ```

## 3. Choose a layout and install the harness

There are two layouts. Pick one before you start.

| | Project folder | Workspace |
|---|---|---|
| Where the factory's files live | In the code repository: `factory/` and `.claude/` are committed with your code | In a folder of its own, normally a private repository, that points at one or more code repositories |
| Where Claude Code runs | In the project | In the workspace folder, the root that holds `factory/` and `.claude/` |
| What the code repositories get | The factory's files | Nothing but branches and commits |
| Use it for | A private project with one repository | A public project, several repositories, or any code history you want free of factory files |

Install the harness into the folder that holds the factory, never into a code repository of a workspace:

```bash
harness/claude/install.sh /path/to/your/project              # project folder
harness/claude/install.sh --workspace /path/to/workspace     # workspace
```

It copies the skills (`factory` for the main session, `conductor` for a conductor, and the knowledge skills a worker can load), the UI/UX guides, the agent files and the page tool into that folder's `.claude/`, takes out the files of the earlier flow (keeping a `.bak` copy of each), and adds the hooks and permission rules to `.claude/settings.json`. It touches nothing outside the folder and is safe to run again. The hooks and rules are explained in `harness/claude/README.md`. `bf harness check` tells you when a folder's `.claude` differs from what the engine ships, and changes nothing.

**A session in a git worktree of the workspace.** The engine acts on the main checkout, the same records, log and human turns, as if the session ran there. The session runs the worktree's own committed `.claude/` instructions, so install into the worktree too, or commit the new instructions and bring them into its branch.

## 4. Start

1. Run `bf init` from a shell where the tools your project's checks need (`python3`, `cargo`, `node`) are on the `PATH`. For a project folder: commit, install, `bf init --name <project>`, commit again. For a workspace: `bf init --workspace --name <name>`, add each code repository with `bf repo add`, install, commit.
2. Start Claude Code in that folder and type `/factory`. Describe what you want.
3. The main session starts an intent (`bf intent new`), asks what it cannot settle itself and goes on from there.

## 5. The design gate

A design reaches you as a page. Each item is one sentence, with the detail behind a fold, and a read mark you press when you have read it. Your marks and notes help the session. They are never your approval.

You approve in chat, in your own words. The engine records your message once, with the words it took as the decision, and every act the message holds:

| You say | It means |
|---|---|
| "Yes, build it." | The design gate is approved as it stands |
| "Yes, except N-7." | Everything but N-7 is approved, and N-7 stays open |
| "Seen. Keep the guesses." | The list for you was seen, and the open changes are approved by id |
| "Change N-3 to ..." | The session edits the promise and shows you the changed lines |

A question approves nothing. A message from another session, an agent's report or the text of a hook is never your word. The gate page shows the words that were recorded.

After your word, the promises are fixed. Any later edit to the text of a promise is judged: a `fix` (a wrong name, a clearer sentence with the same meaning) is a note, and a `change` comes back to you and is open until you answer it with Keep or Redo. Work goes on meanwhile as a marked guess.

## 6. Building

The main session decides how: it may build alone or write a job file for a conductor, a session under it that runs a job and comes back with a verified result. Gates that you or the session propose may show you working pieces on the way. The ledger, a file the session keeps, says where the work stands. `bf next` prints what may have been forgotten, and `bf status`, `bf waiting` and `bf progress` answer from the same standing. They give no orders.

## 7. When you are away

Say in chat that you are away. The session goes on with best guesses and marks them. A guess that changes a promise is built on its own branch and not merged. A step that cannot be undone, or would be expensive to redo, waits for you, and only the work that hangs on it waits. The engine does not stop the session at the end of a turn while you are away. If the session wants such a reminder, it registers it in the hook table (`bf hooks add`), where every registered hook is listed.

When you are back, the first thing you see is the list: each important decision made without you, with what, why, how to take it back and what a redo costs, and Keep or Redo for each. A marked guess cannot pass the final verification before you have seen it.

## 8. The final verification and the result page

`bf verify start` prints the brief and a one-use token for the verifier. By default the verifier is a separate session you can watch, and an agent when you say so. It is never the one that asked for the verification. It works in a clean checkout of the content, runs its checks through the engine so each receipt is sealed and bound to the files it ran on, and writes one result for each promise with the proof.

The final gate opens only when a design gate was approved earlier, no edited promise lacks a verdict, no change is open, a current passing verification exists and the folder is a clean checkout of what was verified. The result page shows what was built, the proof for each promise, who verified, the list of what was decided without you, and what the work left on your disk with its size. The merge itself is not the engine's business. The final gate keeps the commits, so what is merged later can be compared with what you approved.

## 9. Where things are

- **The records of an intent:** `factory/spaces/<space>/intents/<intent>/records/` (a project folder with one intent uses `factory/`). Every command that reads them prints the folder. Edit that copy, whichever checkout you are in.
- **What the engine writes:** `data/` beside the records (page data of each gate, the ledger as JSON) and the log `log/events.jsonl`.
- **The policy:** `factory/policy.md`, a text file the session may edit. An edit goes on your list.
- **The engine's state:** a folder outside the project (`$BF_STATE_HOME`, else `$XDG_STATE_HOME/blackfactory`, else `~/.local/state/blackfactory`) with the key that seals the log, the hook table and one-use tokens. The guard keeps every session out of it.

## 10. Looking at status

`bf status` shows where the intent stands, `bf waiting` what waits for you, `bf progress` the line the status bar shows, `bf ledger --json` the ledger with what the engine knows, and `bf hooks list` every registered hook. In the Claude desktop app, the panel shows the same. `bf doctor` checks the engine's own health and the folder's `.claude` against the engine.

## 11. When something is refused

The engine says "no" only to its own acts: opening a gate, recording a verification, calling an intent finished, and a few plain input errors. Each refusal says what, why, the steps to take and how to check. Do what the steps say. A command of the earlier flow answers in one sentence that it is gone.

## 12. Clean up

The cleanup list holds everything the work put on the disk: worktrees, build folders, copies, clones, sessions and processes. `bf cleanup list` shows it with sizes, and names git worktrees that no entry covers. The work is not called finished while an entry is left without a reason to stay. The final page shows what is left and its size.

## 13. Runs of the earlier flow

A run started on an earlier engine is detected when its main session ends a turn. The session is told to check the harness (`bf harness check`), start the `migrator` agent for that run, ask you once for what is needed, and continue the new way. The agent reads the old run, which it never changes, and writes the design afresh: promises that name the old approved ids they stand on, a ledger of what is built, in flight and left, and a cleanup list. You approve the migrated design once, at one design gate. `bf oldrun list` names the old runs that are not migrated or set aside.

## 14. What the factory checks, and what it leaves to Claude Code

The engine remembers six things and checks them: your word, the promises you approved and every edit of them, the final verification, the one design gate, the absent flag with the list for you, and cleanup. Everything else is the session's call, and nothing limits what it edits or runs. Claude Code's own permission checks and auto mode stay on and are the layer against deceptive behaviour. The factory does not claim to stop a determined agent.

## 15. What is not built yet

Plugins, an unattended supervisor, opening pull requests from the engine, other harnesses and other code hosts, team work, and a fresh-identity check for agents (sessions only).
