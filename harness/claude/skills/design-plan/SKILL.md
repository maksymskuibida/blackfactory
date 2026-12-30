---
name: design-plan
description: Craft knowledge for the plan stage of a design: how to turn a design into units that run side by side, checks that can prove, and milestones that cut the work into slices. Load it when you want it, when you draft or change units, checks or milestones; nothing here is a rule you must follow.
---

# The plan stage

The plan turns the design into units (pieces of work one builder takes) that run side by side, checks that can run and prove, and milestones that cut the work into slices. The order of parallel work comes from `depends_on`, so the plan has no delivery calendar, team allocation or work packages of its own.

## Method

1. Read the approved design. Put to the human (through the main session) each question that changes the result, such as a budget cap or a step only the human can do. Do not ask where a milestone stops: propose it, and the design page asks.
2. Read the project's standing targets before you draft, if it has any, for example the width of the parallel work or the points of the largest unit, and measure the plan against each. They are the human's, so you meet them and never move or waive one. Measure again after each round of edits until every standing target is met.
3. Draft units of at most 8 points that own disjoint files. Give a unit the repository it is in when the workspace has several, with `files` relative to that repository.
4. Give each `depends_on` entry its reason in the unit's `text`: what the unit needs from the other, such as a file the other writes or a command whose behaviour the other changes. A unit with no such reason depends on nothing. Naming another unit's file or command in text an agent reads is no reason. The aim is width: as many units as possible run side by side. (This catches the plans the human sent back for too few parallel units and for wrong dependencies.)
5. Name each unit's tests by the names of its own test files or tests, so that its check runs only those and the whole suite runs once at the milestone's close.
6. For each journey, name the unit that owns each step (its screen, command, call, mail or file) and the unit that wires the place where the person starts, in the text of those units and in the plan's verdict decision below. A journey with no wiring owner is a hole the plan has not yet closed. (This catches the screens and commands that join components together and that no unit owned.)
7. Draft each check with its exact command and the IDs it proves. Read the command against the files it scans, so it never matches its own pattern or the file that holds it. Read it against the tools of the system it runs on: the options of `mktemp`, `sed`, `ps`, `lsof` and `date` differ between macOS and Linux, a shell feature may be missing from the shell on the target, and git prints localised text. A test or a command check runs without a window, so ask the human (through the main session) how a visual thing is tested without one. A scan that can never find anything, or can never fail, proves nothing: say what a failing run would show. (This catches the checks that could not pass or prove.) Over several repositories a check runs in each repository's copy, or once above them for a command that spans repositories.
8. Draft the handoffs the design needs: what one part passes to another, such as a file one unit writes for a later stage. Each handoff is proved by a check that belongs to a unit or a milestone, and one with no such check is a hole. Then draft the milestones: what each proves, the checks it runs, and whether it stops (with the reason in one sentence, and the step a person must take when one must). A milestone either stops and waits for the human or has no stop. Stack them in plan order. A milestone's checks must cover everything its units' checks cover: normally the project's full suite, plus any unit check command the suite does not run, because a fix after the milestone reruns only the milestone's own checks and anything left out is never proved again. Leaving something out is an exception only the human grants, when they ask for it or approve it in answer to an explicit question that names what would be left out; put that answer in the milestone's `text`, and never decide it yourself. Give each a sentence that begins `The reviewer measures`, with the exact command of a cheap measure.
9. Write one verdict decision: every designed ID of the intent or change with its verdict, covered by a unit, deferred with its reason, or not applicable with its reason. No ID goes without a verdict. Every designed part has a unit, a check and a milestone, and no two units own the same file.
10. In a change to an approved design, add no new milestone: put the new units on the existing milestone they run before.
11. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the project names that document's file in its text.
12. Run the consistency script after every edit and before you report, as `design-consistency` says.

You design only: you run no suite and time nothing. Name a fact you lack in your report.

## Result

What you hand in:

- units with `files`, their milestone, `depends_on` (each entry with its reason in the unit's text) and their named tests;
- handoffs, each with its contract and each proved by a check of a unit or a milestone;
- checks with the exact command, the IDs each proves and what a failing run would show;
- milestones with what each proves, whether it stops and why, and the reviewer's measures;
- per journey, the owner of each step and the unit that wires the place where the person starts;
- the verdict decision, one verdict per designed ID;
- a measurement of the plan with every standing target met;
- coverage: the units, checks and milestones in the set, or one decision that the plan is not affected.

A blocked report carries a note: what holds the work and what would end the hold, in plain words.

Report to whoever asked you, and close with each call you made without asking and the other option.

What the human is to read or decide shows the thing itself, in the record or finding that reaches them (`.claude/rules/factory.md`, "Show the thing").
