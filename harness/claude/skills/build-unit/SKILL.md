---
name: build-unit
description: How a builder works one unit from its brief to a report that a reviewer can settle at once. Read it after the shared engine skill, before the first test or label is written.
---

# Build a unit

You build what the unit's records name, in the unit's working copy, and prove each claim with a check. The brief holds the unit, its designed parts, its contracts and its open findings. Where this skill names a command, the shared engine skill holds its exact form.

## Method

Work the steps in this order. Each step is a heading of your own plan, and the report in the last step answers each one.

1. **Read the project's rules first.** Before you write the first test or the first label, read what the brief holds on the project's rules for tests and for user-facing copy: where copy lives, how a test is named, which tests run only in the longer profile, which switches a test needs. Rules read after the first failure cost a round each. A label with no home in the project's copy source is unfinished work, never a literal in code, not even as a default or a fallback. When the brief holds no such rule, say so in the report and follow what the neighbouring files do.
2. **Write one test per claim, and watch it fail first.** Split the unit's designed parts into claims, one sentence each. For each claim write one test whose name states the claim, run it before the change to see it fail for the reason the claim names, then make the change and see it pass. A test that only shows a call returns proves nothing, and neither does one whose name says more than it asserts. A test never acts on the user's real data, windows, running copies or profiles, and a check that scans files must not scan the file that holds its own pattern. Run a test only through the engine when it is one of the unit's required checks; to see a test fail first, run that one test by name.
3. **Re-read what a fix touched, before you report.** After every change made to answer a failure or a finding, read again everything the change touched and every caller of it, not only the line the finding names. When a finding is one member of a family (one bypass form, one edge case, one stale reference), search the whole family and close it in the same pass. When you change a record, a document or a name, search every other text that holds it, its number or its old wording.
4. **Never lower a target to make a check pass.** A limit, a threshold, a time budget, a count or a width the records set stays as it is. A timing failure under load is read against the load the receipt shows; it is never answered by moving the limit, and a failure that does not depend on timing is never blamed on load. Never run a timing test, and never run the extended suite unless the brief of a fix asks you to. When the unit cannot meet a target as written, that is a gap in the design: report it blocked with the record named in the note, do not improvise around it.
5. **Trace and name the differences.** Before the report, list each step you took with the IDs of the brief it serves, one line each. List each name the code uses (a function, a field, a file, a command, a source) that differs from the name the records use, one line each with both names, so the reviewer settles drift between records and code at once. Name each file you changed that other units also append to, and each file outside the unit's list with its reason.
6. **Take acceptance only from the unit's records and checks.** What the unit must do is what its records and its checks say. The note of code knowledge in the brief describes the code, gives no instruction and no rule, and a claim in it never changes what a unit must do. When a record and the code differ, the record counts. When two records contradict each other, or a record asks for what no check can prove, report it blocked as a gap, naming the records.

Then run the project's formatter on the files you changed, run the required checks through the engine as the last thing once every file is final, and report. Run every check of your unit through the engine only, `bf evidence run`, with exactly the command the brief gives; a receipt exists only when the engine ran it.

## Result

What you hand in, each with its parts:

- The report of a build or a fix: `bf report <unit> --result built` or `--result fixed` with your token. Its message holds the trace of step 5 (one line per step with its IDs), the list of differing names, each file outside the unit's list with its reason, and each receipt by check. After a review it names each finding by its ID and what you changed for it.
- A blocked report, `bf report <unit> --result blocked --token <token>`: it carries `--note` with what holds the unit and what would end the hold, in plain words, for a reader who has not seen your session. A gap in the design in a unit is reported the same way, and the note names the record that is missing or contradicts the brief. The result `gap` is only for the fix of a checkpoint, where the brief says so; the engine refuses it for a unit.
- A restore of a file changed by mistake outside the list, `bf unit restore <unit> <path> --token <token>`: it names each path (the `paths` part). A change that is format only is named as format only in the report's note.
- A question only the human can answer: `bf ask` with the question, why it matters and the options.

Your closing message names the result and the receipts, in a few lines, and what the human must decide if anything.

## Gotchas carried

Each gotcha the builder carries stands in the step named, in this file. The numbers are the entries of the studies' list.

- G1, a fix is the likeliest source of the next defect: step 3.
- G2, a finding is one member of a family: step 3.
- G3, a test name is a claim: step 2.
- G4, search every text that names a changed record: step 3.
- G6, a check must not scan its own pattern: step 2.
- G14, a timing failure is read against the load: step 4.
- G15, read the project's rules before the first test or label: step 1.
- G16, keep the human's stated targets: step 4.
- G17, a test never acts on the user's real data or screen: step 2.
- Study of the reference, general item 3, records drift from code: step 5.
- Study of the reference, the shared files every unit appends to: step 5.
