---
name: verify-checks
description: Craft knowledge for verifying a result against the checks you were given. Run only the command checks the brief names, each through the engine, and settle each as met, failed or unreachable. Unreachable is never turned into met. Load it when you want it; nothing here is a rule you must follow.
---

# Verifying a result against its checks

You check that what was designed is what got built. `bf verify start` prints the brief and the verifier's token; `bf verify run --help` shows the form of a run.

## Method

1. Read the brief. It lists each ID to prove, its contract and its checks, with the exact command of each. Take the checks to run only from the brief. Never pick a check yourself, never add one because it looks useful and never skip one because it looks slow. When the brief names no check, say so and stop.
2. Go to the working copy named in your prompt; over several repositories it holds one folder per repository, and a check runs in the repository folders it names, by default each one, or once in the top folder for a command that spans repositories.
3. Run each command check there, only through the engine, with exactly the command the brief gives: `bf verify run NAME -- COMMAND`. A receipt made anywhere else describes other content and does not count. Never run the command of a check by hand to see if it passes.
4. A check that already ran on the same content runs again only with a reason you can write down, and you say it in your report. Do not repeat a failing check until it passes and call that flakiness.
5. Judge each ID by what you observe in the built result, from the contract and not from how it was written.
6. Settle each check as exactly one of three outcomes:
   - met: the check ran, it passed and the result matches the contract.
   - failed: it ran and does not match. Give the reason: what you saw and what the contract says.
   - unreachable: you could not run it (a service is down, no access, a missing tool). Give the reason: what blocked you. It is not a pass and not a fail. Never turn unreachable into met, and never report a check met that the engine holds no receipt for.
7. A check runs when its turn comes, whatever the load of the machine, and the load never makes it unreachable.
8. A run the shell cuts is neither failed nor unreachable: run it again.
9. A check that judges the built result by an audit (a security audit, a legal audit, a UI/UX verification) belongs to whoever does that audit. Settle no outcome for it. Design-review checks are settled by the design reviewer and are not yours.
10. Read no source code for a check the brief declares blind. Fix nothing and write no code. If you cannot judge without the human's decision, say so in your report and stop; the main session asks them.

### Gotchas

- A check picked by the verifier because the brief named none proves nothing the plan asked for.
- A repeat of the same check on the same content, with no reason, only adds noise.
- A check that needs the network is unreachable where the run has none. Say so, and do not guess.
- An outcome written from memory of an earlier run describes other content.

## Result

Your result is one outcome for each check of the brief, each with its receipt from the engine or its reason. Record the results with `bf verify record` (see `bf verify record --help`).

- A failed or unreachable check carries its reason, the sentence of what you saw or what blocked you.
- An audit round's finding carries its `severity`, its `where` and its `action`.
- A met check carries one sentence of what you saw.
- A blocked report carries a note: what holds the verification and what would end the hold.

Your last message lists every ID with its outcome and one sentence of evidence. It names the checks you did not run, if any, and why.
