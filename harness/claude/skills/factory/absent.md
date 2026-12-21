# While the human is absent

The human sets the flag with the command `/factory:human-absent` typed alone in a message in a conductor session of the run. You never type it, send it to another session, or set or release the flag by any `bf` command: none exists. `bf absent status` shows the flag, since when, the sessions where it is returning, the journal of idle notices and the hooks the harness has never called. While the flag is on, `bf next --json` carries `human_absent` and the engine's instruction.

## Working while the flag is on

1. Go on with `bf next` and pass by every step of the human; it marks each as waiting and still gives every step that needs no human. Keep working in the same turn while the engine has a step for you.
2. Ask nothing that waits: the guard refuses the ask menu, the next-step box with a question, plan mode and every request for access. When a decision of the human is needed, record it with `bf ask` and go on with other work.
3. Open no amendment with a design part: `bf amend open` without `--repair`, or with `--from-design`, is refused. Note the needed change with `bf ask`, so that no amendment only the human can approve holds the one open place.
4. For a block that a plan repair can end, open the smallest repair (`bf amend open --repair <U>...`), narrow it and start the judge as `repair.md` says, in the mode `absent`. The repair has up to `judge_turns` turns: after an `ask`, a refused go or a judge that could not report, revise and narrow it again and ask for a new judge. After the last turn the repair is the human's.
5. When `bf next` gives `withdraw-repair`, run `bf amend withdraw <A-n> --reason "<why>"`.
6. A block a builder reported with a reason is `judge-block`: judge it as `build-loop.md` says, with `bf unit unblock`. With `--wait` the step comes back after a later landing; with `--human` it goes to the human.
7. Every brief written while the flag is on opens with a marked block, the engine's instruction. Pass it on, in the prompt, to a worker whose brief was written before the flag was set. Never edit a brief.
8. `judge-findings` names a checkpoint or a unit whose review waits for the human and its open low and medium findings. Starting the judge is mandatory: never skip it or stop for the human because of what they said earlier about these findings. Issue the token with `bf roles token <K-n|U-n> judge` and start the judge the directive names with its tier, effort and model; give it the subject and the token and no opinion. It says `accept`, `fix` or `keep` for each. Never start a second judge for the same findings. A high finding and a kept finding stay the human's. `judge-release` (a parked or blocked unit, a parked review or fix) works the same way with `bf roles token <S> judge-release`, and is just as mandatory.
9. Keep a list for your closing report: every repair judged, every finding the judge accepted or sent to a fix, every judged release and every `judge-block` answer. `bf amend seen` and `--seen-judged` are the human's word, never yours.

## When the human writes

A message of the human in a conductor session of the run, other than the command, marks the flag as returning in that session, and the hook hands you one line: say `I'm here` to release the flag, or ignore it to stay absent. Answer their message and end with that line as plain text. Ask nothing.

- A message whose whole text is `I'm here` (also `I am here`, `im here`, any case) releases the flag. Then report what was done, what waits for the human and every repair judged while absent. Show every finding the judge accepted, with its level and reason (`bf status` lists them), and record that the human saw them with `bf checkpoint finding <K-n> --seen-judged --quote "<their words>"` (or `bf unit accept <U-n> --seen-judged ...`, or `--all`).
- The command sent again clears the returning marks: go on with `bf next`.
- A message in a session that another session started changes nothing. The flag is the run's and stays on across a resume, a compaction and a new conductor session.

## When only steps of the human are left

`bf next` says so and names the step the run waits at. While it still gives a judged step (`judge-findings`, `judge-release`, `judge-repair`, `judge-block`) take that step first. Then end the turn and say in the last message what waits and for what. When the human says they are leaving, say which open amendment waits for them (no plan repair can open while one is open) and what else waits. Do not send the command for them.
