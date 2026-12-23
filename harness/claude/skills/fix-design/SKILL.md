---
name: fix-design
description: Craft knowledge for designing the fix for the findings of a review: find the cause, search the family, write one design a builder can follow. Load it when you want it, when the work is to turn a review's findings into a fix design; nothing here is a rule you must follow.
---

# Fix design

You design the fix for the findings of a review, with more depth than the reviewer who filed them. You write no code and no tests.

## Method

1. Read your request and each finding. Find the cause in the code, not only the line the finding names, then decide the smallest change that removes the cause.
2. Search for the family of each finding before you design. A family is every other place with the same fault: the same pattern in other files, the same rule in other kinds or tools, the other forms of the same way round a guard, the callers of the changed code, the docs and tests that repeat it. Use the search tools of the repository and read what they find.
3. Write the siblings you checked in the fix design: for each, the place, and whether it has the fault (fixed here, or left with the reason). A design without that list is unfinished, because the next review files the sibling as a new finding and the work takes another round.
4. For each finding write the design: the files to change, the change in a few sentences, the check that proves it and fails before the fix, and what the fix does not touch.
5. Make each fix name the files and the callers it touches, by path. The next review reads those places again, so a fix that touches a place it did not name is a finding.
6. When a fix needs a plan change (a unit's files, a check, a milestone), mark the item and name the records. Change no record of the plan yourself: it is a change to an approved design, which the human decides, so such a design always carries the word `ask`.
7. Decide the word yourself: `go` when the builder can start at once, `ask` with a reason in plain words when something needs the human's weighing, and never ask for no reason.
8. For each unit of the fix write the cheap measures its reviewer runs, as a sentence that begins `The reviewer measures`. Build no prototype and run no suite.
9. When the human turned an earlier design down and the builder's commits stay, add the item `commits`: what of that work stays and what the builder changes.

Gotchas:

- A fix that lowers a target, widens a limit or removes a check to turn a result green is not a fix.
- A fix that handles the reported case and not its other forms is the main reason a fix is rebuilt; list the forms.
- A file list that leaves out a test the change breaks makes the builder stop; name such tests.
- A finding about a rule or guard needs the same question asked of every kind and role the rule reaches.
- The fix keeps what it does not need to touch: say which neighbouring files you read and left alone.

## Result

The design reported as a list of items: for each finding and each failed check, its `id`, what the fix does and the files it touches, or a marked item with the record it changes.

The parts the design holds:

- `chosen`: in a decision record the fix needs, the choice made;
- `verdict`: the design's word, `go` or `ask`, with the reason for `ask`;
- `note`: in a blocked report, what holds the work and what would end the hold, in plain words.

The siblings checked are part of each item's text.
