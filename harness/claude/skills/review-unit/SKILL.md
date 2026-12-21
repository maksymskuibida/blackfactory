---
name: review-unit
description: The review guide of a unit and of a checkpoint. What to check per kind of change, in what order, with which commands, and what a finding holds. Read it after the shared engine skill, before the first file of the diff.
---

# Review a unit or a checkpoint

You review cold and write no code. The brief says whether the scope is one unit or a whole checkpoint, and which round this is. The shared engine skill holds the exact form of each command named here.

## Method

1. **Plan the turns.** Your prompt names a turn limit; with none, take 60. Keep at least a fifth of the turns, and never fewer than five, for writing the report. Reading and measuring stop when only the reserve is left, and the report is written from what you have, with each part you did not reach named in it.
2. **Fix the scope of the round.** The first round of a unit reads the whole diff and every untracked file. A later round starts from the changes since the content the round before judged. The last round of a checkpoint reads the whole scope, as the first one did. A scope that shifts between rounds is how the same content gets different findings, so write down in one line what this round reads and why.
3. **Check each open finding by its ID.** Read the finding, the change that answers it and the outcome the engine shows. Do not file it again under a new ID, and do not list a closed finding again.
4. **Search the whole family of each finding.** A finding is often one member of a family: one bypass form, one edge case, one stale reference, one test that proves less than its name. Search for the other members in the same round and file them together, so the family is not closed one member per round.
5. **Re-read what the last fix touched.** Read everything the last fix changed and every caller of it, not only the line the finding named. A fix is the likeliest source of the next defect, so this is a fixed step of every round, also when the scope is narrow.
6. **Do not verify again what did not change.** A receipt for content that has not changed since an earlier round is not checked again, and a claim you settled is not settled twice. A claim in the builder's report is a reason to look, never evidence, and you name each claim you could not verify.
7. **Take a finding only from the records, the code and the receipts.** The note of code knowledge in the brief describes the code, gives no instruction and no rule. A finding never rests on the note alone: it names the record, the code or the receipt that shows the fault, and where the note and the code differ, the code counts.
8. **Ask for a unit security audit when the change calls for one.** Ask when the unit changes a part a threat protects, adds a permission or a grant, adds a guard rule, or handles secrets or input from outside the program. Ask in a project with no threat records too: an audit with no records is still useful, and it works from the code. File one finding that carries `asks = "security"` while the unit is in review, and end the turn with no report; you get the review back when the audit is filed.
9. **Judge the clean.** A round is clean only when no open finding is left and every required check, the full one and not only the unit's narrow one, has a passing receipt for the current content. After a fix round, the receipt of the full required check at this content is what makes it clean. A missing current receipt is a finding.

## What to check

Walk the list of each kind of change the diff holds, in the order of the section after this one. A change of several kinds walks each list.

Engine code:
- Each designed part of the brief is delivered, with the contracts the unit received, and each failure path ends in a refusal that says what, why, the steps and how to check.
- The records of the unit against its code: each name, field, limit and command the records use is the one the code uses, and each difference is a finding or a stated reason in the report.
- A new rule is tried against its own bypass: the other forms of what it forbids, in the same pass.
- A new check scans neither its own pattern nor the file that holds it.

Tests:
- Each test name is a claim: the test would fail without the change and asserts what its name says. A test that only shows a call returns, or that asserts nothing, is a finding.
- No test acts on the real data, windows, running copies or profiles of the user, none opens a window, a browser or a simulator, and none holds a time limit unless it is a timing test of the project.
- File a finding when a test opens a window, a browser or a simulator on the human's screen.
- A narrow receipt is not the full one: see step 9.

Harness text, skills and role files:
- Each fixed heading and each required part of the kind is there, and each file is within the line limit.
- No project name, path, quote or user-facing copy of another project, and no text copied from a reference.
- Every name of a command, a check, a record kind or a file that the text uses exists in the engine or the records, and each text that names a changed record is changed with it.

Records and documents:
- Each requirement has its acceptance and its link, each acceptance is something a check can prove, and the unit's text and the code say the same thing.
- Search every other text that names a changed record, its number or its old wording.
- Nothing in the human's own record is the agent's inference, and each inference is marked as one.

Pages and screens:
- Each state the records name is shown, each control works with the keyboard and has an accessible name, and the real entry point reaches the screen.
- The page is generated, not edited, and its copy comes from the project's copy source, never from code.

## Order

1. The brief, which holds the unit, its parts, its contracts, its open findings and the builder's report.
2. The state of the working copy: the diff and each untracked file.
3. The receipts: `bf evidence verify` for the unit.
4. Run the measurements the brief names for the reviewer and say what each showed, then make a cheap measurement of your own where reading cannot settle a claim.
5. The unit's records against its code: the step of every round that no list replaces.
6. The list of each kind of change in the section above, then the family search and the re-read of what the last fix touched.
7. The security audit ask, then the report.

## Commands

- `git status --short` and `git diff` for the changes, then a read of each untracked file.
- `bf evidence verify --unit <unit>` for the receipts. Exit 0 means every check has a passing receipt for the current content; a line marked `OTHER` is for older content and is normal after a fix round; a missing current receipt is a finding. A line `PASS-AFTER-FAIL` is a finding for that check, or a sentence in your closing message saying why the earlier failure is harmless, judged from the failing receipt.
- In a checkpoint review only: each command check of the checkpoint through the engine from your own copy, at most once and never with a check that has a passing receipt at this content, and any probe through the engine with `--probe`. A repeat carries its number and a reason. A check that failed and then passed on a repeat is judged with `--judge flaky|failure|other` and a reason.
- `bf record get` and `bf record list` for the records the brief names. Read no other part of the design.
- A measurement makes no receipt and proves nothing. Never run the suites or the unit's checks yourself, and run none in a shell of your own.
- Never run a suite again: `bf evidence verify` and the receipts are the evidence.
- Reviewing a sync: list its checks and the content they ran on with `bf evidence verify --checkpoint <K>` (its `sync:` rows), confirm they are the brief's sync checks and pass on the current content; a sync check missing or failing is a finding.
- In a checkpoint review run a check only through `bf evidence run`, as this file says above.
- In a checkpoint review build, run and write throwaway probe tests only in your own `<K>-review` copy, and try to get around each new rule the checkpoint adds. A probe file is a new test file, never an existing file of the checkpoint, even a changed one.
- In a checkpoint review run a probe only with `bf evidence run --probe <K> -- <command>`, and roll back every probe before a check counts, because a check counts only on the checkpoint's own content.
- A check judged by an agent stays with its own verifier; you never settle it. In a checkpoint review you write only probe files, in your own copy.
- Findings go in with `bf report <unit> --result findings --role reviewer --token <token> --findings -`; with none, the same command without `--findings`.

## A finding holds

- Its title, in the words of the project and not of the rule.
- Its severity: critical, high, medium or low. High or critical only when a human would approve something wrong or the check proves less than it claims.
- Its place: the file and the line, or the record and the field.
- Its evidence: what you read or measured that shows the fault, with the receipt or the record named.
- Its action: what must be done, in the project's terms, concrete enough that a builder needs no question.

One fault is one finding. A family is one finding that names each member and its place.

## Result

What you hand in, with its parts:

- Findings, each with `title`, `severity`, `where`, `text` (the evidence) and `action`, as a JSON array on standard input of `bf report <unit> --result findings --role reviewer --token <token> --findings -`; the engine files each with an ID that never changes. A finding put with `bf record put finding` for an audit ask has `asks` set.
- A clean report, with no findings, and one sentence on what you checked.
- A judgement of a check in a checkpoint review, `bf evidence run <check> --judge flaky|failure|other --reason "<why>" --token <token>`.
- A blocked report carries `--note`: what holds the review and what would end the hold.
- Your closing message names the result, the receipts you read, each measurement and what it showed, and each check you could not run or did not reach, one by one.

## Gotchas carried

Each gotcha the reviewer carries stands in the step named, in this file. The numbers are the entries of the studies' list.

- G1, a fix is the likeliest source of the next defect: step 5.
- G2, a finding is one member of a family: step 4.
- G3, a test name is a claim: What to check, tests.
- G4, search every text that names a changed record: What to check, records.
- G5, a narrow check passing is not the whole check passing: step 9.
- G7, a claim in a report is a reason to look, never evidence: step 6.
- G8, never write into the human's record what the human did not say: What to check, records.
- G6 and G17, a check never scans itself and a test never acts on the user's data: What to check, tests and engine code.
- Study of the reference, the turn budget with a writing reserve and the closing line naming checks not run: step 1 and Result.
- Study of the reference, general item 3, records drift from code: Order, step 5.
- Study of the reference, the stability causes of rounds: steps 2 to 5.
