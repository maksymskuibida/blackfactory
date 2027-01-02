# Factory panel

A pane beside the chat that shows where a Black Factory intent stands and what waits on the human. It is a Claude Code mod of function hooks, and it draws where Claude Code asks it to.

| Where you read | What you see |
|---|---|
| Terminal, desktop app, VS Code | The pane, and the status line while the pane is not shown |
| Phone | No pane. The panel gives the app a short card under a tool call, and nobody has yet seen whether the app draws it |
| A cloud session | The same by app, but Claude Code does not draw a plugin in every cloud session |
| A session on your computer that you follow from claude.ai or a phone (Remote Control) | The pane in the terminal on your computer |

The guides of Claude Code name the terminal, the desktop app and VS Code as the places where a plugin draws. Only the description of its plugin interface speaks of a card on a phone.

## Install it

```
/plugin install factory-panel --marketplace <owner>/<repo>
```

`<owner>/<repo>` is the repository on GitHub that this folder is in, and `claude plugin install` takes the same words in a shell. An install on one computer does not reach cloud sessions: for those add the marketplace to your account. All steps are in `docs/first-run.md`, "Install the panel".

## What it shows

One page, in this order. A wide pane, from 100 columns, has the ledger in a second column.

- **Header.** The title of the ledger or the name of the intent, where the work stands in plain words, a stamp that says when the panel last read and a Refresh button. With no intent in the session it says so and lists the open ones.
- **This session.** What it does now, what comes next and how far it is, from its ledger or from the state file of its job. A session that works on a job sees the whole work below it. Where the engine cannot tell what the session works on, only the whole work is shown.
- **Waits for you.** Each thing once, with all its details and its link, and the page of a gate where one is linked. It is not shown again in its section, and a section that held nothing else is not drawn.
- **Sessions.** The other jobs of the intent with the state of each and since when. From the hand-back on, that is shown, and what the session had asked stays behind its details. Closed jobs wait behind a fold.
- **The ledger.** Every section and group, in the order of the file. Each item is one sentence with its state, and its details behind a fold, with its id and what every other id in it stands for. A folded section still shows its most worrying state. A section draws its first 30 items, and a press opens the next 30. Past 300 items of one file that are drawn, one line says how many more are in the file. What waits for the person and what is blocked or failed is drawn wherever it stands. The app draws nothing of a pane that is too large, so where the whole would not fit, every list is drawn shorter and says how many items are left.
- **What the engine knows.** What is left to do, the notes, the gates and the last run of each check, and the cleanup list, closed until the person opens it.

The words that the panel knows in a ledger or a state file are in the skill file `harness/claude/skills/factory/ledger.md`. A line that has no form it knows stands there as it was written. A control character in a text is drawn as a visible sign, because the app would draw nothing of the whole pane otherwise.

**Old news.** A text that says something runs or is blocked, in its head or in an item, turns old when its session worked on after it, or after an hour. Those states lose their colour, their words stay, and one line says why. What is done, planned or waiting keeps its colour.

**Where a state stands.** At the right of its sentence. In one column it goes below when the two do not fit on one line, and then it does so in every row of that card. The panel estimates what fits from the number of letters.

- **Status line.** While the pane is not shown, one row above the prompt names the intent, the progress line and how much waits. Pressing anywhere on it opens the pane. It yields to a survey, the person can collapse it, and it is gone while the pane is shown.
- **Card on a phone.** Under the last tool call that wrote the ledger or a state file with a file tool, or that ran `bf ledger`, `bf status` or `bf progress`: what happens now and next, the progress, the first three things that wait with their links, and one line with the other sessions. There is one in the chat, and it moves to the next such call. The panel stands in no tool call and knows of one only when the phone asks for its row, so after a phone joined the card can stand under an older one until the next call. There is none while another app that is attached shows the pane. A read that failed is said on it in the engine's own words, above the last good view, or alone where nothing was read. Where the ledger could not be read, the card, the pane and the status line say so and never that nothing waits.
- **States.** First read in progress, not a factory folder, engine not found, a read that failed (a red line under the header with the engine's message while the last good view stays), an engine older than the panel and no intent chosen. A narrow pane (under 48 columns) stacks the header.

Colours, type sizes, spacing and the tones of tags come from the pages' tokens file. The panel uses the app's own text, background and accent colours, because the API does not say whether the app is light or dark, and keeps the tokens' tones for tags. Every tag also says its word.

## See every state

`frames/run.sh` mounts the built panel on reads captured from the built engine and prints each state as text at the widths 40, 64 and 120, as it opens and with every fold open, with the contrast of each tone. It runs no engine command: `sh frames/run.sh [captures-dir]`, where the folder holds one folder for each state with `status.json`, `progress.json` and `waiting.json`, and `ledger.json` and `cleanup.json` when the state has an intent. With no folder it prints the states of the fixtures. The desktop driver guide of the harness (`harness/claude/ux/drivers/desktop.md`) tells a verifier how to use it. The frames show content, order and widths, not pixels.

## Options

Set them in the plugin's configuration.

| Option | Default | Meaning |
|---|---|---|
| `panel` | `auto` | `auto` opens the pane by itself in the desktop app in a factory folder, once a read succeeded. In the terminal and an editor it shows the status line alone, and the pane opens with `/factory-panel` or a press on that line. `command` does the same in the desktop app. `off` draws nothing and reads nothing. |
| `pollSeconds` | `5` | How often the engine's event count is read while the pane or the status line is on screen. At least 3; `0` turns the poll off. |
| `bf` | `bf` | The name of the engine's command, when it is not `bf` on the path. |

A pane the person closed stays closed for the session. The command `/factory-panel` and the status line open it again. In a session that has nothing to draw on, such as one that a script runs, nothing is read and the command says so. In a folder that is not a factory, or where the engine cannot be run, the command says which of the two it is and nothing opens.

## How it reads

The panel runs only the engine's read commands, as argument lists with no shell:

- `bf status --json --panel`
- `bf progress --json --panel`
- `bf waiting --json --panel`
- `bf ledger --json --panel` (the engine also writes its own data file for the ledger page when a ledger file is there)
- `bf cleanup list --no-size --json --panel`
- `bf cleanup list --json --panel`, which measures sizes: only when the person opens the cleanup list
- `bf --version --json`, only when the engine does not know one of the commands above

`--panel` lets a session that is tied to no intent, such as a worker's, read the one it named in a command before. It grants nothing, and an engine that does not know it passes over it. With no intent at all only `bf status --json --panel` is run, because the engine refuses the reads of one intent.

`src/reads.ts` is the whole list, and the reader refuses any other argument list. The panel runs no other program and no command that changes what stands, reads no file and writes none. It hooks no tool call and no prompt, puts nothing into the prompt and sends nothing on the human's behalf. It keeps what the person chose in it (the folds) and the id of the call that the card stands under, for the session.

## How it updates

It reads at session start, when an app or a terminal attaches, on Refresh, when a turn completes and, within one interval after a phone first drew the row of such a call, for the card. After `/clear` it starts again within one interval. While the pane is placed or the status line is on screen and not collapsed, it runs `bf status --json --panel` once per interval and reads the rest only when the engine's event count, the intent, the list of what waits or one of the texts changed: the ledger, a job, a hand-back or a state file. While both are hidden, closed or collapsed it reads nothing. Each part is read by itself. A failed read keeps what that part showed last and shows the engine's own message under the header. When the engine does not know a command or gives no mark of the texts because it is older than the panel, one line says so with both versions, and the other parts are shown.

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
src/statecall.ts             which tool calls the card on a phone stands under
src/waits.ts                 what waits for the person, for the page, the status line and the card
src/visible.ts               the sign for a character that the app cannot draw
src/tones.ts                 the colour of a state, the share of a progress, the name of a link
src/panel.ts                 when the pane opens, the command, the presses
src/render/                  the page, one file for each part of it
src/strings/en.ts            every word the panel writes itself
src/tokens.ts                written by views/dev/build.py from views/tokens/tokens.json
tests/ fixtures/             run with claude plugin test
```

Do not edit `src/tokens.ts` by hand: run `python3 views/dev/build.py`, and `python3 views/dev/build.py --check` fails when the file is out of date. Sentences, names, states and the progress line come from the engine; the panel's own words (button labels, headings, empty and error lines) are in `src/strings/en.ts`, read through one function, and an empty string hides its element.

## Check it

```bash
claude plugin validate harness/claude/panel
claude plugin test harness/claude/panel
python3 views/dev/build.py --check
```
