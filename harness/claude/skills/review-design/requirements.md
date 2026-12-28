# Review of the requirements

Read `SKILL.md` of this folder first. This part judges the requirement records of the design, or of the requirements stage of a change to an approved design, with the journeys that go with them.

## What to check

- Every acceptance line can be tested: a reader can say what to run or look at, and what result passes. A line with "appropriate", "fast" or "as needed" and no number is a finding.
- Every corner is settled: an empty input, a failure of what the requirement relies on, a second user or a second run at once, a limit, and an order of events the requirement leaves open. A corner the record is silent on is a finding.
- No requirement contradicts another, a threat record or a legal record.
- The requirements cover the idea and what it keeps in scope. Each requirement serves a goal and names the goal.
- A requirement names the user-visible effect of a build-order option the human chose, where an option was chosen.
- Every answer of the human to a question of the stage is carried by a requirement or a decision, and none is read against what the human said.
- Each kind of person who uses or runs the thing has a journey from start to end, also without a screen and also when something goes wrong. A set without one is a finding, unless a line says that nobody can notice the change.
- A journey step marked `by hand` that a capture could show, such as a mail or a changed file, is a finding.
- Each requirement that handles data, money, identity or the network has a threat in the architecture stage, and each that a market makes binding has a legal record.

## Order

1. The output of the consistency script.
2. The requirements method as your request names it (`design-requirements`).
3. The human's answers to the stage's questions.
4. The requirement records, one ID at a time, then their journeys.
5. The idea and the decisions the requirements link to.

## Tools

- The tools of `SKILL.md`.
- In a change to an approved design, read each changed record before and after; judge only the changed set and what it touches.

## A finding holds

- The requirement ID and the acceptance line, or the corner it does not settle.
- The action: the test the line should state, the corner to settle, or the record it must agree with.
- One under-specified line is one finding even when it shows in several requirements: name each in the one finding.
- High or medium only when a builder could meet the line as written and still ship the wrong thing.
