# Checkpoints, fixes, syncs and the end

Checkpoint actions in `bf next --json`:
- `review-checkpoint` (reviewer; start the checkpoint reviewer).
- `wave-check` (engine; start `bf checkpoint wave-check` in the background; the end of that command is the notice you wait for, never a loop).
- `decide-checkpoint-review` (human; a parked review; their words come from a message written after the question was put to them).
- `audit-checkpoint` (an auditor; start the role the directive names with its brief and token, beside the verifier; it files its findings through its audit round and the engine writes the check's receipt). Start the UI/UX verifier from the first built checkpoint that has screens, not the last: it drives each journey from the app's real start and gives an accessibility result for each screen.
- `decide-low-findings` (human; accept, decline or pick low findings).
- `decide-check` (human; a check failed or could not be run, or a required check has no receipt and nothing runs for it: the human may run it again, accept it, call a failure flaky, skip it, or switch it off, see `rerun`, `accept`, `flaky` and `skip` below).
- `decide-checkpoint-fix` (human; a fix needs a plan change, was turned down or was aborted; opening it again takes their words, from a message written after the question was put to them).
- `decide-wave-check` (human; a wave check failed and its fix was turned down).
- `answer-wave-checks` and `answer-unit-checks` (human; the two plan questions, see `build-loop.md`).

A human action above that has a page (`checkpoint-<K>`) is asked only once that page is published, with its link in the same message (rule 11 of `SKILL.md`).

A checkpoint is briefed to its verifier, its reviewer and its fix builder (`bf brief <K> --role <role>`). `bf checkpoint finding|review|fix` hold the checkpoint's findings, its reviews and its fix. Say what a checkpoint's state is only as `bf status` or `bf next` gives it.

## The fix of a checkpoint

Aborting a fix that has a built round is the human's choice; never abort it yourself. When the engine offers the fix designer, start it like any worker on the model its directive names (see `roles.md`). A fix that needs a plan change goes to the human as `decide-checkpoint-fix`.

What to run on a checkpoint fix:
- `--open`: `bf checkpoint fix <K> --open` opens a fix for a failed check of the checkpoint's current content when none is open. A failed format or lint check ends with no review round once every change is accounted for.
- Writes: while a fix is open, its builder may write any unprotected file in the checkpoint's copy; the reviewer judges files outside the units' lists. The conductor writes nothing there. A write refused because the fix is parked needs the human's `bf checkpoint fix <K> --release`; it is not a plan gap.
- `failed`: a failed check goes to a checkpoint fix, never to an amendment; this holds for a command or agent check, for an item of a human check the human reports as failed, and after the checkpoint's branches were merged.
- `accept`: from `decide-check` the human may accept a check in their own words with `bf checkpoint check <K> --accept <X-ids> --quote "<their words>"`, for an unreachable mark at once and for a failed mark only once its fix was turned down or waits for the human.
- An accept is run from the main checkout with words written after `bf next` gave `decide-check`.
- `rerun`: when the human asks for any check to run again (the review, an audit, a command check, any check), run `bf checkpoint check <K> --rerun <X-ids> --person-asked --quote "<their words>"` and follow `bf next`.
- `skip`: when the human says to skip a check, at any time before the close, run `bf checkpoint check <K> --skip <X-ids> --quote "<their words>"`. The check is not run and not demanded; the close lists it with their words. A later `--rerun` of it ends the skip.
- `flaky`: when the human calls the failure of a command check flaky, run `bf checkpoint check <K> --flaky <X-ids> --quote "<their words>"`; a passing run at that content then counts, and `bf next` offers the check again if it has none. Never write a flaky judgement yourself.
- Take every such request: never argue, never count the requests, never wait for a limit. Each one needs a new message of theirs.
- Findings the human accepted or declined give the check its receipt; there is nothing more to run for them.
- Before any accept of a finding (`bf checkpoint finding`, `bf review finding`, `bf unit accept`), ask the human for the reason or the follow-up of the accept and put it only as they gave it. Never write one for them; one given for one call covers every finding that call accepts.
- One message that accepts several findings is one `bf checkpoint finding <K> --accept <ids> --quote "<their words>"` call naming all of them, ids and `low` together.
- `record`: the verifier records the failure with `bf evidence fail <X> --reason "<what failed>"` run in `.bf/work/<K>/`, since a receipt made elsewhere names other content and the engine ignores it; then follow `bf next`, or run `--open`.
- `amend`: open an amendment only when the fix reports what the plan never gave it (`plan-gap`).
- `scope`: a fix builder may change a file outside the lists, and its reviewer is shown that file (D-115); there is no request for files and no `bf checkpoint scope` command.
- `low`: low findings of a review are the human's: `bf checkpoint finding <K> --accept low --quote "<their words>"` accepts them together, `--fix-findings <ids>` picks some to be fixed.
- The human may accept any finding of a parked fix or review in their own words.
- `--fix-findings` also sends named open findings to a fix that waits (its review filed only low findings, or it is parked): `bf checkpoint finding <K> --fix-findings <ids> --quote "<their words>"` adds them and puts the fix back to work. Fix review ids are `<K>-FF-<round>.<number>`, the round counted over all fixes of the checkpoint.
- A finding the human writes themselves: `bf checkpoint finding <K> --human --quote "<their words>"`, quoting their words exactly and adding nothing of your own. Give `--severity` only when they named one. Add `--fix --fix-quote "<their words asking for the fix>"` only when they asked for a fix. Several findings in one message: `--human --findings -` with a JSON list of `{quote, severity}`. When one message both decides findings and names a new problem, run the decision command and the filing each, with quotes of the same message; the message files once. Filing is taken during every hold. Only you file, never a subagent.
- When the human says a finding of theirs is resolved (settled by other work, or answered in conversation): `bf checkpoint finding <K> --human --resolve <id> --reason "<how it was settled>" --quote "<their words>"`. It is neither accept nor decline; a finding waiting in a fix leaves it.

## Syncs

- `main_ahead` is information only. The remote's commits reach the local main branch through `bf repo sync` (`sync-main` in `bf next`), never through your own git and never by asking the human to run it. When the human asks to take main in: let running units land, then run `bf checkpoint sync <K> --quote "<their words>"` for the open checkpoint at the tip of the stack.
- After `bf checkpoint sync`, follow `bf next`. No unit starts while a sync is open (`sync_open` in `bf status --json`). `resolve-sync` goes to a builder agent like a build directive (brief from `bf brief <K> --role builder`, working copy, token); it changes only the listed files, concludes the merge or repairs the failing check as its brief says, and reports with `bf report <K> --role builder ...`. `review-sync` goes to a reviewer agent the same way.
- `decide-sync` means it parked: tell the human why and act only on their words (`bf checkpoint sync <K> --release --quote "..."`, or abort). If the resolver reports blocked and the human is not needed to decide, you may run `bf checkpoint sync <K> --abort`; say so in chat. Agents never merge by hand outside these directives.

## End

When `bf next` says the run is done:
1. `bf ledger check`. It must pass. If it lists a gap, say which designed part is missing.
2. `bf status` for the summary. Tell the human in chat: what was built, what was proven, what was parked or amended, what it cost, each as the engine states it. Offer `bf render run` as a page.
3. The checkpoints are stacked, so the last one holds the whole result, on its branch `bf/<K>` in each code repository it touched. Ask the human once whether to merge it onto the main branch. Only if they say yes in chat, and the run was not a test run: `bf gate open checkpoint-step --ref <last K>`, then once their message is recorded `bf gate approve <gate> --quote "<their words>"`, then `bf checkpoint close <last K> --merge`, which brings every earlier checkpoint and merges in every repository involved (each main checkout must be on its main branch). The human may instead run `git merge` themself. In a workspace nothing but branches and commits is written into the code repositories.

## Test mode

Never suggest it. Only after the human writes in chat that they grant a test run, run `bf test-mode grant --quote "<their words>"` at once. It attaches to the active run, or to the next `bf run start`. Draft the records of every stage first, pass `bf plan check`, grant, `bf run start`, then open each gate in order (the order and the not-empty rules hold in a test run too) and satisfy it with `bf gate approve <gate-id> --simulated` instead of waiting. Say in each message that the approval is simulated. A test run can never be merged onto `main`. Without a grant `--simulated` satisfies nothing: do not use it.

## Load

- The conductor never tells a worker to skip a check for load and writes no load limit into a prompt. With the human present it asks the human one short question, run now or wait; with the human absent it waits for its next read of `bf next`.
- When a timing check fails a second time on a quiet machine at about the same margin, the conductor puts the choice to the human instead of running a third time: run again, open a checkpoint fix, or, once that fix was turned down or waits for the human, accept the check with `bf checkpoint check <K> --accept`; a failure the human calls flaky takes `--flaky`.
