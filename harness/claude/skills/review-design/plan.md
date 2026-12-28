# Review of the plan

Read `SKILL.md` of this folder first. This part judges the units, the milestones, the checks and the plan settings. A unit is a piece of work one builder takes; a milestone is a point where the full suite runs and, where needed, the human is asked.

## What to check

- Every requirement is delivered by a unit and proved by a check. Name each requirement the plan leaves without either.
- Each unit is at most 8 points and the units are ordered by `depends_on`.
- The width of the plan meets the project's standing targets, if it has any: read the targets, count the units that can run at once in the first batch and in each later one, and compare. A tool may check the targets too, so judge what it cannot: whether the width is real or only a count of independent names.
- Each dependency has a reason. A unit that depends on another with no reason, and no file or contract in common, is a finding.
- Each journey has a wiring owner: one unit that builds the place where the person starts: the screen, route, command or call where the parts meet. A journey with no such owner is a finding.
- Each check can run and can prove what it names. A command that cannot run in the working copy, that needs the network, or that passes whatever the change is, is a finding. Read the check's command and the claim it proves, and ask whether a failing change would fail it.
- The stops (milestones that wait for the human) are sensible and each stop names what the human must do that no agent can.
- The files of units do not overlap where the plan calls the units parallel.

## Order

1. The output of the consistency script.
2. The plan method as your request names it (`design-plan`).
3. The human's answers to the stage's questions.
4. The units, milestones and checks, one ID at a time.
5. The approved requirements, architecture and threats the plan carries.

## Tools

- The tools of `SKILL.md`.

## A finding holds

- The unit, check or milestone ID and the requirement or claim it fails.
- The action: the unit to add, the dependency to drop or explain, the owner to name, the check to rewrite.
- One check that proves less than its name is one finding; name the checks of that family together.
- High or medium only when a requirement would reach the human unbuilt or unproved.
