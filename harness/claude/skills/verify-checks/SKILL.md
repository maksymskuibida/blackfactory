---
name: verify-checks
description: Craft knowledge for verifying a built result against its promises. Pick the commands that prove each promise, run them through the engine, and settle every promise as pass or fail with its proof. What could not be reached is never a pass. Load it when you want it; nothing here is a rule you must follow.
---

# Verifying a result against its promises

You check that what was designed is what got built. `bf verify start` prints the brief and the verifier's one-use token. The brief lists the promises, the content to check, the checks that the main session registered and the form of each command. Which of the checks prove a promise is your call.

## Method

1. Read the brief. It lists each promise with its ID, and says which ones were edited after the approval. For each promise write down what a person would see if it is kept, and pick the check or the steps that show exactly that. Read the command of a check and the script it starts: one that would also pass with the promise broken proves nothing. Whoever asked for the verification chose the checks, so this judgement is yours to make. Never skip a check because it looks slow.
2. Make a clean checkout of the content the brief names, one folder for each repository, to use the product in and to record from. Keep your notes and the results file outside it.
3. Run each check by its name: `bf verify run --token T NAME`. The engine makes the checkout it runs in and keeps it, so a second run finds what the first one built. A command you ran by hand is no proof. When a check is missing, ask for it with `bf check ask NAME --token T --why ".." -- PROGRAM ARGS` and go on with the other promises until `bf check list` shows the answer. After a no, take the steps by hand and write them down, or say `fail`.
4. A check that already ran on the same content runs again only with a reason you can write down, and you say it in your report. Do not repeat a failing check until it passes and call that flakiness.
5. Judge each promise by what you observe in the built result, from its text and not from how the code was written.
6. Settle each promise as `pass` or `fail`:
   - `pass`: what you saw matches the promise, and a receipt or the steps you took show it.
   - `fail`: it does not match. Say what you saw and what the promise says.
   - A promise you could not reach (a service is down, no access, a missing tool) is a `fail`, and the sentence says what blocked you. Never turn unreachable into a pass.
7. A check runs when its turn comes, whatever the load of the machine, and the load never makes it unreachable.
8. A run the shell cuts shows nothing either way: run it again.
9. A promise may rest on an audit (security, legal, UI/UX). Read the audit's report as a claim, check on the result what it stands on, and load the skill for that audit when you need it.
10. For a promise about what a person sees or does, use the product and not its source. Fix nothing. If you cannot judge a promise without the human's decision, mark it `fail`, say so in its sentence and go on with the others; the main session asks them.
11. When the result moves data or upgrades something in use, try the whole run first on copies of the real data. Whoever drives it should not have built it, and you fit that. Plant a few faults in the copies and see whether the checks find each one. Plant none in the real data or in the checkout that the engine keeps.

### Gotchas

- A whole test suite that passes says little about one promise. Name the test or the step that shows it.
- A repeat of the same check on the same content, with no reason, only adds noise.
- A check that needs the network is unreachable where the run has none. Say so, and do not guess.
- An item with neither `receipts:` nor `steps:` does not count as passed.
- An outcome written from memory of an earlier run describes other content.

## Result

Your result is one file with exactly one item for each promise of the brief:

```
- N-1 | pass | One sentence of what you saw.
  receipts: rc-00001, rc-00002
- N-2 | fail | What you saw and what the promise says.
  steps: what you did, where no command can show it
```

Record it once with `bf verify record --token T --file FILE --dir PATH`, alone on its line. A verification that did not pass is recorded too.

Your last message lists every promise with its outcome and one sentence of evidence. It names what you could not check, and why.
