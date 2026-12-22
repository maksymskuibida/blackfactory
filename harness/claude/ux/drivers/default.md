# Driver: any other screen kind

For screens whose `interface` has no driver guide of its own: `voice`, `api`, `desktop` on a system with no guide (`drivers/macos.md` covers `platform = "macos"`), and any kind added later. The tools are not fixed here. They are proposed at the ui stage and approved by the human together with the screens.

## Propose the tools (ui stage)

The UI/UX designer, or the main session, proposes how to drive each such kind on the built result.

- Put one decision per kind: `driver = "<kind>"`, `tools = ["<tool>", ...]` (command-line tools only) and, in `chosen`, the steps that start the product, act on it and capture what it shows, one sentence each.
- Prefer tools that ship with the system or the product's own tool chain. Name each tool by the command the verifier runs.
- Say in `rejected` what you considered and why not, so the human can choose.
- Show the decision on the page the human approves the screens on: approving it approves the tools. A kind with no decision has no tools.

## Tools needed

Only the tools of the approved decision for the screen's kind. The brief of the built-result verification lists them under "Approved drivers", with the steps.

- A kind with no approved decision, or whose decision changed after the gate approved it, has no tools: each of its steps is settled as unreachable, with the reason "no approved tools for <kind> screen <S-id>".
- Check each approved tool with `command -v <tool>`. When one is missing, settle the check as unreachable, with the reason "<tool> missing for <kind> screen <S-id>". Never pass.
- Use no tool the decision does not name, even one that would work. Never turn unreachable into met.

## Start the product

Follow the start step of the approved decision. Run the built product from the working copy by the path the brief gives, with a throwaway home and working folder in the scratch folder (`HOME=<scratch>/home`).

## Act

Follow the act steps of the approved decision, one command per journey step, with the input the step names. Wait for start-up with a fixed number of tries, never with an open loop.

## Capture evidence

- Save what the product showed or said for each step into one file in the scratch folder, outside the working copy.
- Name the method in each sentence of evidence: `J-<n> step <k>: <what was seen> (via <tool>)`.
- Check each state the contract names and the accessibility items the checklist marks for the kind; an item the tools cannot check is unreachable.
- Keep one file per step as its evidence.

## Stop

Stop what you started with the stop step of the decision. Remove nothing outside the scratch folder.
