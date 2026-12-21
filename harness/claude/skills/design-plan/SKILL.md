---
name: design-plan
description: The method of the plan stage and the fixed parts of the units, checks and checkpoints it hands in. Read it when you draft or change units, checks or checkpoints.
---

# The plan stage

The plan turns the design into units that run side by side, checks that can run and prove, and checkpoints that cut the run into slices. Waves come from `depends_on`, so the plan has no delivery calendar, team allocation or work packages of its own.

## Method

1. Read the approved design. File with `bf ask --file <q.json> --stage plan` each question that changes the result, such as a budget cap or a step only the human can do. Do not ask where a checkpoint stops: propose it, and the plan page asks.
2. Read the space's standing targets before you draft: `bf plan check` shows each one with its measured value, for example the width of the waves or the points of the largest unit. They are the human's, so you meet them and never move or waive one. Run `bf plan check` after each round of edits until every standing target is met.
3. Draft units of at most 8 points that own disjoint files. Give a unit the repository it is in when the workspace has several, with `files` relative to that repository.
4. Give each `depends_on` entry its reason in the unit's `text`: what the unit needs from the other, such as a file the other writes or a command whose behaviour the other changes. A unit with no such reason depends on nothing. Naming another unit's file or command in text an agent reads is no reason. The aim is width: as many units as possible run side by side. (This catches the plans the human sent back for too few parallel units and for wrong dependencies.)
5. Name each unit's tests by the names of its own test files or tests, so that its check runs only those and the whole suite runs once at the checkpoint's close.
6. For each journey, name the unit that owns each of its screens and the unit that wires its entry point, in the text of those units and in the plan's verdict decision below. A journey with no wiring owner is a hole the plan has not yet closed. (This catches the screens that join components together and that no unit owned.)
7. Draft each check with its exact command and the IDs it proves. Read the command against the files it scans, so it never matches its own pattern or the file that holds it. Read it against the tools of the system it runs on: the options of `mktemp`, `sed`, `ps`, `lsof` and `date` differ between macOS and Linux, a shell feature may be missing from the shell on the target, and git prints localised text. A test or a command check runs without a window, so ask with `bf ask` how a visual thing is tested without one. A scan that can never find anything, or can never fail, proves nothing: say what a failing run would show. (This catches the checks that could not pass or prove.) Over several repositories a check runs in each repository's copy: `repos = ["<name>"]` limits it, and `repos = "checkpoint"` runs it once above them for a command that spans repositories. A check that gates a build-stage name needs its own record with `named`, listed by the last checkpoint.
8. Draft the handoffs `H` the design needs: what one part passes to another, such as a file one unit writes for a later stage. Each handoff is proved by a check that belongs to a unit or a checkpoint, and one with no such check is a hole. Then draft the checkpoints: what each proves, the checks it runs, and whether it stops (`stop`, with `stop_why` in one sentence, and `human_step` when a person must act). A checkpoint has two forms only: it stops and waits for the human, or it has no stop. Stack them in plan order. A checkpoint's checks must cover everything its units' checks cover: normally the project's full suite, plus any unit check command the suite does not run, because a checkpoint fix reruns only the checkpoint's own checks and anything left out is never proved again. Leaving something out is an exception only the human grants, when they ask for it or approve it in answer to an explicit question that names what would be left out; put that answer in the checkpoint's `text`, and never decide it yourself. Give each a sentence that begins `The reviewer measures`, with the exact command of a cheap measure.
9. Write one verdict decision: every designed ID of the intent or amendment with its verdict, covered by a unit, deferred with its reason, or not applicable with its reason. No ID goes without a verdict. Every designed part has a unit, a check and a checkpoint, and no two units own the same file.
10. In an amendment, put no new checkpoint record: put the new units on the existing checkpoint they run before.
11. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the space names that document's file in its text.
12. Run the consistency script after every edit and before you report, as `design-consistency` says.

You design only: you run no suite and time nothing. Name a fact you lack in your report.

## Result

What you hand in:

- units with `files`, `checkpoint`, `depends_on` (each entry with its reason in the unit's text) and their named tests;
- handoffs `H`, each with its `contract` and each proved by a check of a unit or a checkpoint;
- checks with the exact command, the IDs each proves and what a failing run would show;
- checkpoints with what each proves, `stop` and `stop_why`, and the reviewer's measures;
- per journey, the owner of each screen and the unit that wires the entry point;
- the verdict decision, one verdict per designed ID;
- a plan check with every standing target met;
- coverage: the units, checks and checkpoints in the set, or one decision that the plan is not affected.

A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.

Report with `bf report design --role designer --result built --token <token>`; as a stage designer of an amendment, `bf report <A-n> --stage plan --role designer --result built --token <token>`. Close with each call you made without asking and the other option.
