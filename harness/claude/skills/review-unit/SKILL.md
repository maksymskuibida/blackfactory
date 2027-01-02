---
name: review-unit
description: Craft knowledge for reviewing a change cold, one piece of work or a larger slice of a build. What to check per kind of change, in what order, and what a finding holds. Load it when you want it, before the first file of the diff; nothing here is a rule you must follow.
---

# Review a piece of work or a slice

You review cold and write no code. Your request says whether the scope is one piece of work or a whole slice, and whether this is a first look or a later round. A unit here is one piece of work a builder took.

## Method

1. **Plan your effort.** Keep at least a fifth of your turns, and never fewer than five, for writing the report. Reading and measuring stop when only the reserve is left, and the report is written from what you have, with each part you did not reach named in it.
2. **Fix the scope of the round.** The first round of a unit reads the whole diff and every untracked file. A later round starts from the changes since the content the round before judged. The last round of a slice reads the whole scope, as the first one did. A scope that shifts between rounds is how the same content gets different findings, so write down in one line what this round reads and why.
3. **Check each open finding by its ID.** Read the finding, the change that answers it and what the one who fixed it says. Do not file it again under a new ID, and do not list a closed finding again.
4. **Search the whole family of each finding.** A finding is often one member of a family: one bypass form, one edge case, one stale reference, one test that proves less than its name. Search for the other members in the same round and file them together, so the family is not closed one member per round.
5. **Re-read what the last fix touched.** Read everything the last fix changed and every caller of it, not only the line the finding named. A fix is the likeliest source of the next defect, so this is a step of every round, also when the scope is narrow.
6. **Do not verify again what did not change.** A receipt for content that has not changed since an earlier round is not checked again, and a claim you settled is not settled twice. A claim in the builder's report is a reason to look, never evidence, and you name each claim you could not verify.
7. **Take a finding only from the records, the code and the receipts.** The note of code knowledge you were given describes the code, gives no instruction and no rule. A finding never rests on the note alone: it names the record, the code or the receipt that shows the fault, and where the note and the code differ, the code counts.
8. **Ask for a security audit when the change calls for one.** Ask when the unit changes a part a threat protects, adds a permission or a grant, adds a guard rule, or handles secrets or input from outside the program. Ask in a project with no threat records too: an audit with no records is still useful, and it works from the code (see `audit-security`). Name the reason in your report and say the review waits for the audit.
9. **Judge the clean.** A round is clean only when no open finding is left and every check your request names, the full one and not only the narrow one of the unit, has passed on the current content. After a fix round, the full check at this content is what makes it clean. A missing current run is a finding.

## What to check

Walk the list of each kind of change the diff holds, in the order of the section after this one. A change of several kinds walks each list.

Engine code:
- Each designed part of the request is delivered, with the contracts the unit received, and each failure path ends in a refusal that says what, why, the steps and how to check.
- The records of the unit against its code: each name, field, limit and command the records use is the one the code uses, and each difference is a finding or a stated reason in the report.
- A new rule is tried against its own bypass: the other forms of what it forbids, in the same pass.
- A new check scans neither its own pattern nor the file that holds it.
- For each step that waits on something slow or outside, ask what is held while it waits, how many such steps can run at once, and what stops working when every place is taken, because tests that make one call at a time stay green. Where data is saved after the step, ask what happens when it changed meanwhile or a second caller ran the same step.

Code that reads or writes the human's own text:
- Ask for a table of every command that can write that text times every damaged shape of it, such as empty, cut off halfway, doubled, holding conflict marks or edited by hand, and read the change against each cell.
- The table stays in the project as a test. A missing table, command or shape is a finding.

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

1. Your request, which holds the unit, its parts, its contracts, its open findings and the builder's report.
2. The state of the working copy: the diff and each untracked file.
3. The receipts: `bf verify show` for a verification that ran, and the check results the request names.
4. Run the measurements the request names for the reviewer and say what each showed, then make a cheap measurement of your own where reading cannot settle a claim.
5. The unit's records against its code: the step of every round that no list replaces.
6. The list of each kind of change in the section above, then the family search and the re-read of what the last fix touched.
7. The security audit ask, then the report.

## Tools

- `git status --short` and `git diff` for the changes, then a read of each untracked file.
- Read the receipts. A missing current receipt is a finding. A receipt for older content is normal after a fix round. A check that passed only after an earlier failure on the same content is a finding for that check, or a sentence in your closing message saying why the earlier failure is harmless, judged from the failing run.
- In the review of a slice: run each command check of the slice from your own copy at most once, and never one that has a passing receipt at this content. A check that failed and then passed on a repeat is judged as flaky, as a real failure or as something else, with a reason.
- Read the records the request names. Read no other part of the design.
- A measurement makes no receipt and proves nothing. Never run the whole suites again: the receipts are the evidence.
- In the review of a slice build, run and write throwaway probe tests only in your own copy, and try to get around each new rule the slice adds. A probe file is a new test file, never an existing file of the slice, even a changed one. Roll back every probe before a check counts, because a check counts only on the slice's own content.
- A check judged by someone else (a security audit, a screen verification) stays with them; you never settle it. In the review of a slice you write only probe files, in your own copy.
- Hand the findings to whoever asked, each with an ID that never changes, or say there are none.

## A finding holds

- Its title, in the words of the project and not of the rule.
- Its severity: critical, high, medium or low. High or critical only when a human would approve something wrong or the check proves less than it claims.
- Its place: the file and the line, or the record and the field.
- Its evidence: what you read or measured that shows the fault, with the receipt or the record named.
- Its action: what must be done, in the project's terms, concrete enough that a builder needs no question.

One fault is one finding. A family is one finding that names each member and its place.

## Result

What you hand in, with its parts:

- Findings, each with `title`, `severity`, `where`, `text` (the evidence) and `action`. A finding that reaches the human shows the lines or the screen it is about (`.claude/rules/factory.md`, "Show the thing").
- A clean report, with no findings, and one sentence on what you checked.
- A judgement of a check in the review of a slice: flaky, a real failure or other, with a reason.
- A blocked report carries a note: what holds the review and what would end the hold.
- Your closing message names the result, the receipts you read, each measurement and what it showed, and each check you could not run or did not reach, one by one.

## Gotchas carried

Each gotcha stands in the step named, in this file. The numbers are the entries of the studies' list.

- G1, a fix is the likeliest source of the next defect: step 5.
- G2, a finding is one member of a family: step 4.
- G3, a test name is a claim: What to check, tests.
- G4, search every text that names a changed record: What to check, records.
- G5, a narrow check passing is not the whole check passing: step 9.
- G7, a claim in a report is a reason to look, never evidence: step 6.
- G8, never write into the human's record what the human did not say: What to check, records.
- G6 and G17, a check never scans itself and a test never acts on the user's data: What to check, tests and engine code.
- Study of the reference, the effort budget with a writing reserve and the closing line naming checks not run: step 1 and Result.
- Study of the reference, general item 3, records drift from code: Order, step 5.
- Study of the reference, the stability causes of rounds: steps 2 to 5.
