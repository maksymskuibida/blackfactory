# Driver: desktop panes

For screens whose `interface` is `desktop`, today the factory panel: a pane of Claude Code, which opens by itself in the desktop app and on request in the terminal or an editor. No pixels are seen: the frames run mounts the built panel, as the desktop app asks for it, on reads captured from the built engine and prints each state as text. What it proves is the content, the order, the strings keys, the tags, the rows of what waits and the widths (40, 64 and 120 columns). It does not prove the look.

## Tools needed

- `claude` (the harness's command-line program, which runs the panel's test runner)
- `sh` and `bf` (the built engine, from the working copy)

Check each with `command -v <tool>`. When `claude` is missing the screen is unreachable: settle the check as unreachable, with the reason "claude missing for desktop screen <S-id>". The frames script exits with 3 and says so. Never pass.

## Start the product

Build the engine as your request says. Prepare a throwaway workspace in the scratch folder, one for each state the screen record names, with the built engine and the steps that make the state (the panel's README lists its states, for example a gate that waits, nothing waits, a filled ledger and cleanup list, a finished intent, no intent chosen). Work only in the scratch folder.

## Act

For each state, capture the output of each read command the panel runs, into `<scratch>/captures/<state>/`:

- `bf status --json --panel` as `status.json`
- `bf progress --json --panel` as `progress.json`
- `bf waiting --json --panel` as `waiting.json`
- `bf ledger --json --panel` as `ledger.json`
- `bf cleanup list --json --panel` as `cleanup.json`

With no intent chosen the last two commands refuse: leave their files out.

Then run the frames from the working copy: `sh harness/claude/panel/frames/run.sh <scratch>/captures > <scratch>/frames.txt 2>&1`. The script copies the built panel to its own scratch folder, writes the captures there and runs `claude plugin test` on the copy with the frames test. It reads captures only and runs no engine command that changes state.

## Capture evidence

- Each frame starts with `== frame <state> width <n> folds <closed or open>`. A line `text [<key>] <words>` is a visible label with its strings key (`key?` when the words only fit the key's template and may be the engine's own, `-` for the engine's own text, such as a name or a sentence).
- Judge a state by its frame: the labels, the tags, the rows of what waits in the engine's order and the line for nothing waiting only when nothing waits.
- The contrast of each tone is printed after the frames as `tone <name> <theme> <colours> <ratio>`; compare it with the accessibility checklist.
- Keep `frames.txt`, or the part of it for one state, as the evidence of each step, and say what you saw.

## Stop

Remove nothing outside the scratch folder.
