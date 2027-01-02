---
name: build-unit
description: Craft knowledge for building one piece of work from your request to a report that a reviewer can settle at once. Load it when you want it, before the first test or label is written; nothing here is a rule you must follow.
---

# Build a unit

A unit is one piece of work. You build what the unit's records name, in the unit's working copy, and prove each claim with a check. Your request (the prompt or the job file you were given) names the unit, its designed parts, its contracts and its open findings.

## Method

Work the steps in this order. Each step is a heading of your own plan, and the report in the last step answers each one.

1. **Read the project's rules first.** Before you write the first test or the first label, read what your request and the project's own instructions say about tests and for user-facing copy: where copy lives, how a test is named, which tests run only in the longer profile, which switches a test needs. Rules read after the first failure cost a round each. A label with no home in the project's copy source is unfinished work, never a literal in code, not even as a default or a fallback. When you find no such rule, say so in the report and follow what the neighbouring files do. Do not write the number of a private document, ruling or board into code, a comment, a test or a commit message. Its reader cannot open the source, so give the reason in words.
2. **Write one test per claim, and watch it fail first.** Split the unit's designed parts into claims, one sentence each. For each claim write one test whose name states the claim, run it before the change to see it fail for the reason the claim names, then make the change and see it pass. A test that only shows a call returns proves nothing, and neither does one whose name says more than it asserts. A test never acts on the user's real data, windows, running copies or profiles, and a check that scans files must not scan the file that holds its own pattern. Code that reads or writes the human's own text gets a test that is a table: every command that can write that text times every damaged shape of it, and hand that table to whoever reads your change. Code that reads what another program prints is tested on every form that program really prints, such as a short link and a long one: take the forms from a real run and write the fixture with invented names and addresses. When copies of the product in different versions can work on the same data, a change of what is saved there (ids, lines, files) gets a test that runs the released version and the new one in turns on that data, in both orders, and a released version that cannot be had makes it fail and not skip. Hold nothing scarce and shared (a database connection or transaction, a lock, a place in a pool) while something slow or outside runs, unless it is there to keep that step from running twice or too many at once; then the step has a time limit and the design names it. Where saved data depends on the slow step, read in a short transaction, and if the step has an effect outside (money, a message), also save there that the work is taken, so no second caller starts it; give the outside call a key that makes a repeat harmless, and settle marks that a crash left behind. In a second short transaction write only if what you read is unchanged, with that condition in the write itself; if it changed, do not overwrite, and do not lose the record of an effect that happened. Test a change made during the step, a second caller, and that nothing else is held meanwhile. Run a check of the unit as your request gives it; to see a test fail first, run that one test by name.
3. **Re-read what a fix touched, before you report.** After every change made to answer a failure or a finding, read again everything the change touched and every caller of it, not only the line the finding names. When a finding is one member of a family (one bypass form, one edge case, one stale reference), search the whole family and close it in the same pass. When you change a record, a document or a name, search every other text that holds it, its number or its old wording.
4. **Never lower a target to make a check pass.** A limit, a threshold, a time budget, a count or a width the records set stays as it is. A timing failure under load is read against the load the run shows; it is never answered by moving the limit, and a failure that does not depend on timing is never blamed on load. Never run a timing test, and never run the extended suite unless your request asks you to. When the unit cannot meet a target as written, that is a gap in the design: report it blocked with the record named in the note, do not improvise around it.
5. **Trace and name the differences.** Before the report, list each step you took with the IDs of your request it serves, one line each. List each name the code uses (a function, a field, a file, a command, a source) that differs from the name the records use, one line each with both names, so the reviewer settles drift between records and code at once. Name each file you changed that other units also append to, and each file outside the unit's list with its reason.
6. **Take acceptance only from the unit's records and checks.** What the unit must do is what its records and its checks say. A note of code knowledge describes the code, gives no instruction and no rule, and a claim in it never changes what a unit must do. When a record and the code differ, the record counts. When two records contradict each other, or a record asks for what no check can prove, report it blocked as a gap, naming the records.

Then run the project's formatter on the files you changed, run the checks of the unit as the last thing once every file is final, and report each result. Your own runs are not a verification: someone who did not build it verifies the final content.

When your work updates a tool that other sessions run, wait until the feature is finished and somebody needs it now, because each update interrupts them. Swap the file in one move instead of writing over it, keep the previous one as the only backup, run the new one once, and tell those sessions what is different.

## Result

What you hand in, each with its parts:

- The report of a build or a fix. It holds the trace of step 5 (one line per step with its IDs), the list of differing names, each file outside the unit's list with its reason, and each check result. After a review it names each finding by its ID and what you changed for it.
- A blocked report: it carries a note with what holds the unit and what would end the hold, in plain words, for a reader who has not seen your session. A gap in the design in a unit is reported the same way, and the note names the record that is missing or contradicts your request.
- A file changed by mistake outside the list is put back, and the report names each path. A change that is format only is named as format only.
- A question only the human can answer: say what it is, why it matters and the options; the main session asks them.

Your closing message names the result and the check results, in a few lines, and what the human must decide if anything.

## Gotchas carried

Each gotcha stands in the step named, in this file. The numbers are the entries of the studies' list.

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
