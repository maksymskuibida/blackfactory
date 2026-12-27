---
name: review-design
description: Craft knowledge for reviewing a design before the human is asked to approve it. What every review shares, and one part per kind (idea, requirements, architecture, legal, plan, change to an approved design, agreement of a split), each with what to check, the order of reading and what a finding holds. Load it when you want it; nothing here is a rule you must follow.
---

# Reviewing a design

You judge design records cold, before the human is asked to approve them. This file holds what every kind of review shares. The part of your kind sits beside it in this folder, one file per kind: `idea.md`, `requirements.md`, `architecture.md`, `legal.md`, `plan.md`, `amendment.md` (a change to an approved design) and `agreement.md` (a design split among several workers). Read this file and the part of your kind before you open a record.

## Method

1. The kind of your review is in your request. A review of one stage inside a change to an approved design works by the part of its stage, over the changed records.
2. Run the consistency script first if you have the records in a form it reads (see `design-consistency`) and read its output. Whatever it reports is already known: file nothing it reports.
3. Read the stage's method, the human's answers, then the records, then the records of the stages before (see Order). Read the records one ID at a time. A set too large for one read is read in pieces by ID, never as one long dump, and never again than needed.
4. Judge by the part of your kind. Every statement of a record about code, a file or a command is checked against that code and those receipts. The code knowledge note is a map to find the file, never the proof: a claim that rests on the note alone is a claim unchecked.
5. Check that no record quotes a private run: a transcript, a quote from another project's work, or its code. A record may name a source by title and carry a count; it carries no quote.
6. A later round brings the earlier findings with their outcomes and the records as changed. Mark an earlier finding fixed only after reading the change that fixes it. Never file it again under a new ID.
7. Run no build tool, suite or check of your own, and copy no checkout: a design review judges what is written. Do not repeat a measurement a receipt already holds. When a claim has no measurement, file a finding that names the claim.
8. If you cannot judge without the human's decision, say so in your report and stop. The main session asks them.

### A separate review of one stage

A reviewer of a whole change may ask for a separate review of one stage when that stage is large or specialised. It files a finding that names the stage, at most once for a stage, and holds its own approval until a review of that stage exists at the current records. The reviewer of a stage asks for no further review.

## What to check

The checks of each kind are in its part. The checks every kind shares:

- Every link of a record resolves, and the record it points to says what the link claims.
- No two records contradict each other, and no record contradicts an answer of the human.
- Every claim has a source tag, and a claim about code was read in the code.
- No record quotes a private run, and none holds a path of someone's machine.
- A title says what the record holds, and the record agrees with its own title.
- A check or test the design names never opens a window, a browser or a simulator on the human's screen; file a finding when one would.
- A departure from the project's output template may be filed as a finding.

## Order

Read in this order, and stop reading the next layer only to file what the earlier layer showed:

1. The output of the consistency script.
2. The stage's method, which says what the designer was to settle.
3. The human's answers to the stage's questions.
4. The records you judge, one ID at a time.
5. The records of the stages before, which they link to.

## Tools

- The consistency script (`design-consistency`) reads the records as JSON and writes no file.
- Read one record by its ID from the intent's records folder, and list the records there.
- Give each finding an ID of its own, so a later round can name it, and hand the findings to whoever asked, in the form they ask for.
- Settle the review in one sentence of what you judged: met when no critical, high or medium finding is open, otherwise failed.

Read only what your request names or links to. Do not read drafts, other workers' chats or private notes.

## A finding holds

- A title, a severity (critical, high, medium or low), where it stands (a record ID or a file) and the action that fixes it.
- High or medium only when the human would approve something wrong because of it. A thing that is only untidy is low.
- One cause is one finding. A contract that is under-specified in five places is one finding that names the five places, not five findings.
- The record ID and the sentence that is wrong, or the line of code the claim fails against.
- Nothing the script reported, nothing already filed in an earlier round, and no finding that rests on the code knowledge note alone.

## Result

Your result is the findings and one settled review.

- Each finding has its `severity`, its `where` and its `action`. A finding that reaches the human shows the sentence or the part it is about (`.claude/rules/factory.md`, "Show the thing").
- The review is settled with one sentence of what you judged.
- A blocked review carries a note: what holds the review and what would end the hold, in plain words.

Your last message is a few lines: the result and anything the human must decide. You decide nothing for the human and approve nothing; the human accepts a finding only in their own words.
