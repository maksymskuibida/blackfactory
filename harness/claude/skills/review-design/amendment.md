# Review of a change to an approved design

Read `SKILL.md` of this folder first. This part is the review of a whole change to an approved design by one reviewer: the records it adds, changes or removes, and the records that name them. A separate review of one stage that this review asks for works by the part of its stage (requirements, architecture, legal or plan) over the changed records, and asks for no further review.

## What to check

- Judge every stage the change touches by the rules of that stage's part, over the changed set only.
- Stage coverage: every stage the change reaches has a record that covers it, or a decision that says the stage is not affected and why.
- Links between records: every record that names a changed record, a removed record or an old title of a changed record was searched for and updated. Read the list of impacts you were given, if any, and the script's output, then search for what they cannot see: a record that names the change in words and not by ID.
- The size: the change touches at most 12 units, or the project's own number when it names another. A larger one is split, and the split is checked by the agreement part.
- What the change leaves unproved: a changed behaviour with no check, a changed check that no longer proves its claim, a unit whose files moved.
- Screens: a change that touches screens is judged here. Each new or changed screen has its full states (empty, loading, error, filled, and partial and success where they apply), what each control does in each state, a keyboard path, a journey that starts from the app's real start, and a board for every new or changed state. A screen with none of these is a finding.
- Journeys: each way of a person that the change touches is a journey from start to end, with or without a screen, or a line says that nobody can notice the change.
- Every claim about code is read in the code.

## Order

1. The output of the consistency script.
2. The methods of the stages the change touches, as your request names them.
3. The human's answers to the change's questions.
4. Each changed record, before and after, one ID at a time, then the stage decisions and the impact lines.
5. The approved records of the stages before that the set links to.

## Tools

- The tools of `SKILL.md`.
- When a stage is large or specialised, file one finding that names the stage review you ask for. Ask once for a stage. Hold the approval until a review of that stage exists at the current records.

## A finding holds

- The record ID of the change, and the record or stage it leaves out of step.
- The action: the record to update, the stage to cover, the check to add, the split to make.
- One stale mention across many records is one finding that lists the records.
- High or medium only when approving the change would leave the records in disagreement or a changed behaviour unproved.
