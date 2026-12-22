---
name: design-amendment
description: The method of an amendment, a change to records whose gate is already approved, and the fixed parts of what it hands in. Read it when the brief names an amendment.
---

# An amendment

Once a stage's gate is approved its records are frozen and change only through an amendment. An amendment is where records fall out of step: a changed record leaves its neighbours naming the old title, number or wording. This skill makes the search for them a step, and keeps the amendment small enough to read.

## Method

1. Read the brief, the records of its set and the request. List every record you will change, add or remove. Draft only IDs of the set. File with `bf ask --file <q.json> --stage <stage>` each question that changes the result, before you draft.
2. Search for every record that names a changed record, before you edit. Search by its ID, its number, its old title and the words of the thing it says, over every kind of record: requirements, decisions, components, threats, legal records, units, checks and checkpoints, and the idea file. Use `bf record list` and `bf record get` to read, and read each hit. A hit that must change goes into the set; a hit that stays gets a one-line reason in your report. (This catches the stale text in neighbours, the largest class of findings in amendments.)
3. Count the units the amendment adds, changes or removes. `bf plan check` shows the standing target on this count when the space holds one, with its measured value. With that target, split at its bound, above or below 12. With none, split at 12. The human may change the bound at the gate. (This catches an amendment too large to read, which came back as dozens of repairs.)
4. To split, design the first slice: the records that must change together and leave the design consistent on their own. Name every later slice in your report, with its records and the order of the slices, so the human sees the whole change. Never leave a record half changed between slices.
5. Draft each stage the amendment touches by the method of that stage: `design-requirements`, `design-architecture`, `design-plan`, and for the other stages the skill of its role. Put a decision with `maker = "agent"` and the stage only when the reason matters to the human. A stage you do not touch needs nothing, because the engine writes that it is not affected.
6. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the space names that document's file in its text.
7. Put a revised record with `--replace`. Put no new checkpoint record: put new units on the existing checkpoint they run before.
8. After each edit, run the consistency script as `design-consistency` says, with its check of the last commit's titles and IDs, and fix what it reports. Run it again before you report.
9. As the general designer of an amendment with a stage split, read all stage drafts together when they are in. Make the links agree: no link to a missing ID, no requirement without the screen, component, unit or check it needs, no threat or legal record left uncarried. Add the missing decision or record yourself and fix a contradiction in the record that is wrong. Then report the amendment designed.

You design only: you measure and build nothing. Name a fact you lack in your report.

## Result

What you hand in:

- every changed, added and removed record in the set, each put whole;
- the search: the records that name a changed record, each with its outcome (changed, or kept with its reason);
- the count of units the amendment changes, and the bound it was held to;
- for a split, the later slices with their records and order, and the `stages` the split hands out;
- coverage for every stage: the records in the set, or one decision that the stage is not affected.

A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.

Report the amendment designed with `bf report <A-n> --role designer --result built --token <token>`, or, when you are the general designer with stages to hand out, the split with `bf review split`. A stage designer reports with `--stage <stage>`. Close with each call you made without asking and the other option.
