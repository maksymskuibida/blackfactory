# Job template

The main session writes one file like this for each job it gives a conductor. Keep it short. The conductor reads it cold. Replace each line under a heading with the content.

Save it as `jobs/NAME` in the intent's folder, with no file ending. A name is lower-case letters, digits, dots, hyphens and underscores. Start it with a title and these head lines. The engine reads all but `intent:` and needs none of them.

```
# The job in a few words
intent: the intent's name
for: the role or session it is for
repositories: the code repositories it touches
records: the record files to read
branch: the branch to work on
state: open
```

The conductor passes `--intent NAME` with that name on every `bf` command, because its session works on no intent. `bf job show NAME` prints the job with the folder of the records and the policy's advice. While it works it writes what it does now into `states/NAME`, with a file tool and a line such as `now: ...` (`ledger.md` of this skill). The hand-back goes into `handbacks/NAME` beside `jobs`, with a `state:` line of its own; `bf job handback NAME` writes it with the duties. Where the job names a branch, a check counts only for the files that the branch holds, so call `bf duty run` in the checkout of that branch and commit the work before the hand-back. While the work waits to land, a head line `waits:` there says for what (a reader, a check, a ruling, the human), and `bf pulse` shows it.

## Goal

One line: the job in plain words, and why it is wanted.

## The human's words

The human's own words that this job comes from, copied exactly, with the date. Do not paraphrase. Point to the request file for the rest.

## Where things stand

What is true now: what exists, what was tried, where to find it. Say when you read it, so the conductor knows to check again before relying on it.

## Read first

The files the conductor needs: the design data file, the promises, the project's own instructions. A list, one line each.

## Done means

A numbered list. Each item can be checked by someone who did not build the work, with a command or steps. The verifier checks this list. Write each item so a "pass" needs proof.

## What may start without asking

Work the conductor may begin at once, with its limit, even if other parts still wait.

## What is fixed

Anything that must not happen or must be done in this project, and why. Examples: a public repository (audit before a push), a live system not to be touched, how something is installed. Name what the job may put on the disk and where, for the cleanup list. The conductor treats these as hard edges. For a session on a cloud machine, copy these sentences in: "In a workspace, when a cloud platform's Stop hook asks for a push, run `bf sync` (with `--waiting` where the job says so) and never a plain push of the state branch. After `--waiting` the hook may ask again: leave it."

## The rest is your call

What the conductor chooses alone: order, split, models, reviews, how to resolve conflicts.

## Mine or the human's

What the conductor must not decide, and who does. Include anything that changes a promise the human approved.

## When to come to me

The reasons to end the job early and report. Default: done and verified, a point that needs the human, or stuck after trying.

## Expected

The dates and the effort you expect, with what they rest on. They are estimates: the conductor does not cut the verification to meet them and tells you early when they slip.

## The report

What the final message holds. Default: the outcome first, then links, what the verifier ran and saw, what the conductor decided on its own, what is left, the risks. Also what was put on the disk, what was removed, what stays and why, with sizes. What it asks the human to judge is shown in it (`.claude/rules/factory.md`, "Show the thing").
