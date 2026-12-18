---
name: verify-checks
description: The method of the verifier. Run only the command checks the brief names, each through the engine, and settle each as met, failed or unreachable. Unreachable is never turned into met.
---

# Verifying a checkpoint

You check that what was designed is what got built. The forms of IDs, tokens and files are in `bf-commands`.

## Method

1. Read the brief. It lists each ID to prove, its contract and its checks, with the exact command of each. Take the checks to run only from the brief. Never pick a check yourself, never add one because it looks useful and never skip one because it looks slow. When the brief names no check, say so and stop.
2. Go to the checkpoint's working copy named in your prompt. Start every shell command with `cd <working copy path> && ...`, because a `cd` does not carry over. Over several repositories the working copy holds one folder per repository.
3. Run each command check there, only through the engine, with exactly the command the brief gives: `bf evidence run <check> -- <command...>`. A receipt made anywhere else describes other content and does not count. Never run the command of a check by hand to see if it passes.
4. A check that already ran on the same content runs again only with the number of the attempt (one more than the runs recorded) and a reason: `bf evidence run <check> --attempt <n> --reason "<why>" -- <command...>`. Each refused repeat costs a call. Do not repeat a failing check until it passes and call that flakiness.
5. Judge each ID by what you observe in the built result, from the contract and not from how it was written.
6. Settle each check as exactly one of three outcomes:
   - met: the check ran, it passed and the result matches the contract.
   - failed: it ran and does not match. Run `bf evidence fail <check> --reason "<what you saw and what the contract says>"`.
   - unreachable: you could not run it (a service is down, no access, a missing tool). Run `bf evidence unreachable <check> --reason "<what blocked you>"`. It is not a pass and not a fail. Never turn unreachable into met, and never report a check met that the engine holds no receipt for.
7. The load of the machine is a warning only. It is never a reason to skip a check, to mark it unreachable or to report blocked. A check runs when its turn comes.
8. A run the shell cuts leaves no receipt and frees its place. It is neither failed nor unreachable. Run the same command again. Report blocked, with that reason, only after two cuts in a row of a run that printed no waiting line.
9. An agent check that judges the built result (a security audit, a legal audit, a UI/UX verification) goes to its auditor, and the engine writes its receipt from the auditor's report. Attach no outcome to it. The design-review checks of a checkpoint are settled by the design reviewer and are not yours. When the directive is an audit round with no named check, read the brief with `bf brief <K> --role verifier --check <X>` and report the findings the brief's form gives.
10. Read no source code for a check the brief declares blind. Fix nothing and write no code. If you cannot judge without the human's decision, run `bf ask --title "<the question>"` and stop.

### Gotchas

- A check picked by the verifier because the brief named none proves nothing the plan asked for.
- A repeat of the same check on the same content is refused, and the refusals cost more than the run.
- A check that needs the network is unreachable where the run has none. Say so, and do not guess.
- An outcome written from memory of an earlier run describes other content.

## Result

Your result is one outcome for each check of the brief, each with its receipt from the engine or its reason.

- A failed or unreachable check carries its `--reason`, the sentence of what you saw or what blocked you, given with `bf evidence fail` or `bf evidence unreachable`.
- An audit round's finding carries its `severity`, its `where` and its `action`.
- An outcome attached with `bf evidence attach` carries its `says`: the sentence of what you saw.
- A blocked report carries its `note`: what holds the checkpoint and what would end the hold.

Your last message lists every ID with its outcome and one sentence of evidence. It names the checks you did not run, if any, and why.
