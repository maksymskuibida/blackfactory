# Driver: desktop panes

For screens whose `interface` is `desktop`, today the factory panel, the pane beside the chat in the Claude desktop app. The app's pixels are not seen: the frames run mounts the built panel on reads captured from the built engine and prints each state as text. What it proves is the content, the order, the strings keys, the tags, the rows, the link targets and the widths (40, 64 and 120 columns). It does not prove the look.

## Tools needed

- `claude` (the harness's command-line program, which runs the panel's test runner)
- `sh` and `bf` (the built engine, from the working copy)

Check each with `command -v <tool>`. When `claude` is missing the screen is unreachable: run `bf evidence unreachable <check> --reason "claude missing for desktop screen <S-id>"`. The frames script exits with 3 and says so. Never pass.

## Start the product

Build the engine as the brief says. Prepare a throwaway workspace in the scratch folder, one for each state the screen record names, with the built engine (`bf init`, spaces, intents and the steps that make the state: nothing waits, one intent waits, several intents wait, a hold of a space, proposed rules that wait, a kind with no word, the session's own intent first). Work only in the scratch folder.

## Act

For each state, capture the output of each read command the panel runs, into `<scratch>/captures/<state>/`:

- `bf status --json` as `status.json`
- `bf progress --json` as `progress.json`
- `bf record list --json` as `records.json`
- `bf waiting --json` as `waiting.json`
- `bf view index --json` as `index.json` (optional)

Then run the frames from the working copy: `sh harness/claude/panel/frames/run.sh <scratch>/captures > <scratch>/frames.txt 2>&1`. The script copies the built panel to its own scratch folder, writes the captures there and runs `claude plugin test` on the copy with the frames test. It reads captures only and runs no engine command that changes state.

## Capture evidence

- Each frame starts with `== frame <state> width <n>`. A line `text [<key>] <words>` is a visible label with its strings key (`key?` when the words only fit the key's template and may be the engine's own, `-` for the engine's own text, such as a name or a sentence). A line `link -> <address>` is the target of a link.
- Judge a state by its frame: the labels, the tags, the rows of the card in order (the session's intent first), the link targets and the line for nothing waiting only when no entry waits. A press on a link is proven by its target here; the page behind it is judged by its own driver.
- The contrast of each tone is printed after the frames as `tone <name> <theme> <colours> <ratio>`; compare it with the accessibility checklist.
- Attach `frames.txt`, or the part of it for one state, per step with the step evidence command, and say what you saw.

## Stop

Remove nothing outside the scratch folder.
