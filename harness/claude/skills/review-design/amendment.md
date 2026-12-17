# Review of an amendment

Read `SKILL.md` of this folder first. This part is the solo review of a whole amendment: the records it adds, changes or removes, and the records that name them. A stage review that the solo review asks for works by the part of its stage (requirements, architecture, legal or plan) over the amendment's records, and asks for no further review.

## What to check

- Judge every stage the amendment touches by the rules of that stage's part, over the amendment's set only.
- Stage coverage: every stage the change reaches has a record that covers it, or a decision that says the stage is not affected and why.
- Links between records: every record that names a changed record, a removed record or an old title of a changed record was searched for and updated. Read the impact lines of the ledger the brief gives and the script's output, then search for what they cannot see: a record that names the change in words and not by ID.
- The size: the amendment changes at most 12 units, or the standing target of the space when it names another number. A larger one is split, and the split is checked by the agreement part.
- What the amendment leaves unproved: a changed behaviour with no check, a changed check that no longer proves its claim, a unit whose files moved.
- Screens: an amendment that touches screens is judged here. Each new or changed screen has its full states (empty, loading, error, filled, and partial and success where they apply), what each control does in each state, a keyboard path, a journey that starts from the app's real start, and a board for every new or changed state. A screen with none of these is a finding.
- Every claim about code is read in the code.

## Order

1. The output of the consistency script.
2. The methods of the stages the amendment touches, as the brief names them.
3. The human's answers to the amendment's questions.
4. Each changed record, before and after, one ID at a time, then the stage decisions and the impact lines.
5. The approved records of the stages before that the set links to.

## Commands

- The commands of `SKILL.md`.
- When a stage is large or specialised, file one finding that names the stage review you ask for. Ask once for a stage. The request holds approval until a review of that stage exists at the current records.

## A finding holds

- The record ID of the change, and the record or stage it leaves out of step.
- The action: the record to update, the stage to cover, the check to add, the split to make.
- One stale mention across many records is one finding that lists the records.
- High or medium only when approving the amendment would leave the records in disagreement or a changed behaviour unproved.
