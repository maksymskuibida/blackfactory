# Factory panel

A pane beside the chat that shows where a Black Factory intent stands and what waits on the human. It is a Claude Code mod of function hooks. It draws on every surface where Claude Code asks it to: the terminal, the desktop app, an editor or a phone. Not every one of them shows panes.

## Install it

```
/plugin install factory-panel --marketplace <owner>/<repo>
```

`<owner>/<repo>` is the repository on GitHub that this folder is in, and `claude plugin install` takes the same words in a shell. An install on one computer does not reach cloud sessions: for those add the marketplace to your account. All steps are in `docs/first-run.md`, "Install the panel".

## What it shows

- **Header.** The space and the intent the session speaks of, a stamp that says when the panel last read and a Refresh button. With no intent chosen it says so and shows nothing else.
- **Overview.** The progress line as the engine prints it, what waits on the human, what is left to do (the engine's checklist) and the gates, each approved, waiting or without a page link.
- **Ledger.** The ledger file: what waits on the human first, then every section and group. Each item is one sentence, its details behind a fold, with what every other id in it stands for.
- **Cleanup.** Every entry of the cleanup list with its state and, once measured, its size, then the worktrees no entry names.
- **Status line.** While the pane is not shown, one row above the prompt names the intent, the progress line and how much waits. Pressing anywhere on it opens the pane. It yields to a survey, the person can collapse it, and it is gone while the pane is shown.
- **States.** First read in progress, not a factory folder, engine not found, a read that failed (a red line under the header with the engine's message while the last good view stays), an engine older than the panel and no intent chosen. A narrow pane (under 48 columns) stacks the header.

Colours, type sizes, spacing and the tones of tags come from the pages' tokens file. The panel uses the app's own text, background and accent colours, because the API does not say whether the app is light or dark, and keeps the tokens' tones for tags. Every tag also says its word.

## See every state

`frames/run.sh` mounts the built panel on reads captured from the built engine and prints each tab of each state as text at the widths 40, 64 and 120, with the contrast of each tone. It runs no engine command: `sh frames/run.sh [captures-dir]`, where the folder holds one folder for each state with `status.json`, `progress.json` and `waiting.json`, and `ledger.json` and `cleanup.json` when the state has an intent. With no folder it prints the states of the fixtures. The desktop driver guide of the harness (`harness/claude/ux/drivers/desktop.md`) tells a verifier how to use it. The frames show content, order and widths, not pixels.

## Options

Set them in the plugin's configuration.

| Option | Default | Meaning |
|---|---|---|
| `panel` | `auto` | `auto` opens the pane by itself in the desktop app in a factory folder, once a read succeeded. In the terminal, an editor and on a phone it shows the status line alone, and the pane opens with `/factory-panel` or a press on that line. `command` does the same in the desktop app. `off` draws nothing and reads nothing. |
| `pollSeconds` | `5` | How often the engine's event count is read while the pane or the status line is on screen. At least 3; `0` turns the poll off. |
| `bf` | `bf` | The name of the engine's command, when it is not `bf` on the path. |

A pane the person closed stays closed for the session. The command `/factory-panel` and the status line open it again. In a session that has nothing to draw on, such as one that a script runs, nothing is read and the command says so. In a folder that is not a factory, or where the engine cannot be run, the command says which of the two it is and nothing opens.

## How it reads

The panel runs only the engine's read commands, as argument lists with no shell:

- `bf status --json`
- `bf progress --json`
- `bf waiting --json`
- `bf ledger --json` (the engine also writes its own data file for the ledger page when a ledger file is there)
- `bf cleanup list --no-size --json`
- `bf cleanup list --json`, which measures sizes: only when the person opens the Cleanup tab
- `bf --version --json`, only when the engine does not know one of the commands above

With no intent chosen only `bf status --json` is run, because the engine refuses the reads of one intent.

`src/reads.ts` is the whole list, and the reader refuses any other argument list. The panel runs no other program and no command that changes what stands, reads no file and writes none. It hooks no tool call and no prompt, puts nothing into the prompt and sends nothing on the human's behalf. It keeps nothing beyond what the person chose in it (the tab and the folds), for the session.

## How it updates

It reads at session start, when an app or a terminal attaches, on Refresh and when a turn completes. While the pane is placed or the status line is on screen and not collapsed, it runs `bf status --json` once per interval and reads the rest only when the engine's event count, the intent or the list of what waits changed. While both are hidden, closed or collapsed it reads nothing. Each part is read by itself. A failed read keeps what that part showed last and shows the engine's own message under the header. When the engine does not know a command because it is older than the panel, one line says so with both versions, and the other parts are shown.

## How it is made

```
.claude-plugin/plugin.json   name, options
hooks/hooks.json             names hooks/register.tsx
hooks/register.tsx           the only file that touches the engine interface
types/index.d.ts             the model, the person's choices, the strings function, the tokens
src/reads.ts                 the list of commands
src/reader.ts                runs a read through one port
src/names.ts                 says what the ids in a text stand for
src/model.ts                 turns the reads into what the screens draw
src/refresh.ts               reads and polls
src/panel.ts                 when the pane opens, the command, the presses
src/render/                  one renderer per screen
src/strings/en.ts            every word the panel writes itself
src/tokens.ts                written by views/dev/build.py from views/tokens/tokens.json
tests/ fixtures/             run with claude plugin test
```

Do not edit `src/tokens.ts` by hand: run `python3 views/dev/build.py`, and `python3 views/dev/build.py --check` fails when the file is out of date. Sentences, names, states and the progress line come from the engine; the panel's own words (button labels, tab names, headings, empty and error lines) are in `src/strings/en.ts`, read through one function, and an empty string hides its element.

## Check it

```bash
claude plugin validate harness/claude/panel
claude plugin test harness/claude/panel
python3 views/dev/build.py --check
```
