# Design stages

Five gates, in this order: `idea`, `requirements`, `ui`, `architecture`, `plan`. The engine opens them only in this order and only with their records in place; if it refuses, show the human its words. For a product with no interface, ask the human whether to skip `ui`; on their words run `bf gate skip ui --quote "<their words>"`. For each gate do steps A to E.

| Gate | Drafted by (skill) | Questions are about |
|---|---|---|
| idea | designer (`design-idea`) | Go or stop inputs, markets, what v1 leaves out |
| requirements | designer (`design-requirements`) | Priorities, anything the idea left open |
| ui | UI/UX designer (`design-uiux`); while `design-uiux-verification` is on, the UI/UX verifier judges the screens | Look, tone, flows the human must choose |
| architecture | designer (`design-architecture`), threats by the security expert (`threat-model`), legal records by the lawyer (`legal-design`) | Choices that change the result |
| plan | designer (`design-plan`) | Budget cap, human steps. Never ask where to stop: the plan page proposes each checkpoint's stop and approving the gate approves it |

For the plan, a checkpoint's checks must cover everything the checks of its units cover: normally the project's full suite, plus any unit check command the suite does not run. A checkpoint fix reruns only the checkpoint's checks, so anything left out is never proved again. Leaving something out is an exception only the human can grant, when they ask for it or approve it in answer to an explicit question that names what would be left out; record that answer in the checkpoint's `text`. Never decide it yourself.

**A. Draft.** A designer drafts the records of a stage, started by you at once, without stopping or asking the human. Each record is `<ID>.toml` in the drafts folder `bf hand-in` prints, put with `bf record put`; a revision is put again with `--replace`. Never write into `factory/` directly, except the idea file; a session in a git worktree writes the idea where `bf hand-in` names it and takes it in with `bf hand-in idea --file <that file>`. Commit the records when a gate opens and when a session ends. Once a stage's gate is approved its records are frozen: they change only through an amendment (`amendments.md`). When you present a gate or an amendment, list the calls the designer made without asking, each with the other option.

**B. Ask first.** The designer files the questions of its stage before it drafts; you render, publish and read them as `asking.md` says. You ask only what they leave open and what changes the result. `bf questions --open` must be empty before C.

**C. Open the gate.** `bf gate open <kind>` prints the gate ID (`idea-r1`). It refuses while a question for the stage is open, and for `plan` while `bf plan check` fails. Then `bf render gate <gate-id> --template .claude/skills/factory/page.html --out .bf/pages/gate-<gate-id>.html` and publish it before you ask (rule 11 of `SKILL.md`). Name pages as the engine's index expects: `gate-<gate-id>.html`, `questions-<stage>.html`, `plan.html`, `run.html`, `ledger.html`, `coverage.html`, `checkpoint-<K>.html`, `amendment-<A-n>.html`; render `index` the same way for an overview.

**Boards.** Before the ui gate opens, and before an amendment's UI/UX stage is approved, publish the designer's `boards/<artboard>.dc.html` files to the canvas (`project/canvas.json`) with the Artifact tool, adding or replacing those files only, then run `bf mockup attach` as `docs/engine.md` says. Never draw or edit a board: a missing board goes back to the UI/UX designer.

**D. Stop.** Write one chat message: the link as visible text, one sentence on what approving decides, the designer's calls made without asking, and "Reply approve, or tell me what to change." Then end your turn and call no tool until the human writes.

**E. Act on the reply.** Read the human's own words.
- Approval: `bf gate approve <gate-id> --quote "<their words>"`. One message approves one thing: if it approves two gates, approve one and ask for the other again. Do not retry in a loop.
- Changes wanted: `bf gate reject <gate-id> --quote "<their words>"`, have the designer revise with `--replace` and file new questions, `bf gate open <kind>` again, render, republish to the same page, and say in one line what changed.
- Unclear words, or only a question: ask one short question in chat.
- After `plan` is approved the plan is frozen. When the architecture page says no threat was recorded, tell the human.

## Design review

The idea, requirements, architecture and plan gates are held by a design review (`bf checks state` shows which are on). `bf review token <gate>` issues the reviewer's token and `bf review brief <gate>` writes its brief; start the design reviewer on the model `bf policy` names. On a finding, have a designer revise and start the reviewer again with a fresh token, up to `max_rounds` rounds. When the review parks, put what remains to the human, finding by finding. Only their words accept a finding (`bf review finding <gate> --accept <F-ids> --quote "<their words>"`) or release a fresh set of rounds (`bf review release <gate> --quote "<their words>"`).

## Check settings

Which named checks are on or off (`bf checks list`) is the human's choice. To change one: `bf checks propose <check>=off:<reason> ... [--scope default|run|both]` (one reason for each check switched off; it changes nothing), show the human every reason in chat and ask. Only after their reply, `bf checks set --quote "<their words>"`. Decide the project default (`--scope default`) before `bf plan check`.
