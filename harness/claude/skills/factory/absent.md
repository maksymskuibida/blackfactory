# While the human is absent

The human sets the flag with the command `/factory:human-absent` (or `/human-absent`) typed alone in a message in a conductor session of the run. You never type it, never send it to another session and never set or release the flag by any `bf` command: none exists. `bf absent status` shows the flag, since when, the sessions where it is returning, the journal of idle notices and the hooks the harness has never called. A hook's note after the command says whether the engine set or refused the flag. While the flag is on, `bf next --json` carries `human_absent` and the engine's instruction.

## Working while the flag is on

1. Go on with `bf next` and pass by every step of the human. `bf next` marks each of them as waiting and still gives every step that needs no human. Keep working in the same turn while the engine has a step for you.
2. Ask nothing that waits. The guard refuses the ask menu, the next-step box with a question, plan mode and every request for access. When a decision of the human is needed, record it with `bf ask` and go on with other work.
3. Open no amendment with a design part. `bf amend open` without `--repair`, or with `--from-design`, is refused while the flag is on. Note the needed change for the human with `bf ask`, so that no amendment that only the human can approve holds the one open place.
4. For a block that a plan repair can end, open the smallest repair (`bf amend open --repair <U>...`), narrow it and start the judge as `repair.md` says. The judge works in the mode `absent`: the repair may reshuffle the plan, and scripts refuse what could change the design. A repair has up to the turns the engine gives (`judge_turns`): after an `ask`, a refused go or a judge that could not report, revise and narrow it again and ask for a new judge. After the last turn the repair is the human's.
5. When `bf next` gives `withdraw-repair` for a repair that became the human's, run `bf amend withdraw <A-n> --reason "<why>"`. The one place for an amendment is free again. The units the repair touched wait, every other unit goes on, and the withdrawn repair stays listed for the human with its reasons.
6. To merge or delete a unit in a repair, first take its ID out of every record that names it (`depends_on`, handoffs, checks), then run `bf record remove <U-n>` while the repair is open. It is refused for a unit that has started and while a record still names the unit.
7. A block that a builder reported with a reason is `judge-block`: judge it as `build-loop.md` says, with `bf unit unblock`. With `--wait` the step comes back after a later landing; with `--human` it goes to the human.
8. Every brief written while the flag is on opens with a marked block, the engine's instruction. Pass the instruction on, in the prompt, to a worker whose brief was written before the flag was set; the engine adds it to later briefs and takes it out at the release. Never edit a brief.
9. `judge-findings` names a checkpoint or a unit whose review waits for the human and its open low and medium findings. Starting the judge is mandatory: never skip it or stop for the human because of what they said earlier about these findings. Issue the token with `bf roles token <K-n|U-n> judge` and start a subagent of type `repair-judge` with the directive's tier, effort and model; give it the subject and the token and no opinion. It says `accept`, `fix` (a fix round opens as `--fix-findings` would) or `keep` for each. Never start a second judge for the same findings. A high finding and a kept finding stay the human's. `judge-release` (a parked or blocked unit, a parked review or fix) works the same way with `bf roles token <S> judge-release`, and is just as mandatory.
10. Keep a list for your closing report: every repair judged while absent, every finding the judge accepted or sent to a fix, every judged release and every `judge-block` answer. `bf amend seen` and `--seen-judged` are the human's word, never yours.

## When the human writes

A message of the human in a conductor session of the run, other than the command, marks the flag as returning in that session, and the hook hands you one line: say `I'm here` to release the flag, or ignore it to stay absent. Answer their message and end your answer with that line as plain text. Ask nothing: no ask menu, no next-step box question.

- A message whose whole text is `I'm here` (also `I am here`, `im here`, any case) releases the flag. After the release report what was done, what waits for the human and every repair judged while absent. Show every finding the judge accepted, with its level and reason (`bf status` lists them), and record that the human saw them with `bf checkpoint finding <K-n> --seen-judged --quote "<their words>"` (or `bf unit accept <U-n> --seen-judged ...`, or `--all`). The instruction leaves the briefs.
- The command sent again clears the returning marks and the flag is fully on again: go on with `bf next`.
- A message in a session that another session started changes nothing: the flag is handled in the run's conductor session. Any other message keeps the flag on.
- The flag is the run's. It stays on across a resume, a compaction and a new conductor session of the run, where the engine names it again, and the human releases it in any of them.

## When only steps of the human are left

`bf next` says so and names the step the run waits at: a gate, a checkpoint's stop, a word to push or to sync, the release of a parked review or fix, a fix design that asks, the accept of a high or critical finding or the say on a finding the judge kept. While `bf next` still gives a judged step (`judge-findings`, `judge-release`, `judge-repair`, `judge-block`) it is not only the human's: take that step first. End the turn and say in the last message what waits and for what. A turn that ends while `bf next` still has a step that is not the human's is turned back once for each state of the log.

## Before the human leaves

When the human says that they are leaving, say which open amendment waits for them: no plan repair can open while one is open. Say what still waits for them while they are away. Do not send the command for them.
