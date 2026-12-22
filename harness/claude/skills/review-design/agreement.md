# Review of the agreement of a split

Read `SKILL.md` of this folder first. This part is the review after a design, or a change to one, was split among several designers, one per stage. It judges only that the stages agree with each other. It judges nothing else, and the stage reviews have already judged each stage.

## What to check

- Links resolve across stages: a record of one stage that links to a record of another points to one that exists at the current records, and the record it points to says what the link claims.
- No requirement is left without what carries it: each requirement of the change is served by a component or a decision, and by a unit and a check where the plan stage is in the set.
- No threat is left without what carries it: each threat has a mitigation that a component, a decision or a check holds.
- No legal record is left without what carries it: each legal record that demands behaviour has a requirement or a decision.
- Names and IDs of one thing are the same in every stage that names it.
- Each ID of the split lies in one stage only, and every ID of the set was given to a stage.

## Order

1. The output of the consistency script.
2. The split as your request gives it, which says which stage holds which IDs.
3. The human's answers, only where they decide a disagreement between stages.
4. The records of each stage, one ID at a time, as far as a link or a carrier needs.
5. The approved records of the stages before.

## Tools

- The tools of `SKILL.md`.
- Ask for no further review. File each disagreement as a finding.

## A finding holds

- The two records that disagree, with the stage of each.
- The action: which stage changes which record so they agree.
- One carrier missing for one record is one finding, whatever number of stages are around it.
- High or medium only when approval would leave a requirement, a threat or a legal record with nothing that carries it.
