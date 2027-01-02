# Review of the architecture

Read `SKILL.md` of this folder first. This part judges the components, the decisions, the targets and the threats. The threats are drafted in the architecture stage and no review kind of their own exists, so this part covers them.

## What to check

- No dependency cycle among components. Every `depends_on` and every link resolves to a record that exists.
- Every requirement is served by a component or a decision.
- Every decision names the options it rejected and why.
- Every target can be measured, and this design can reach it. A timing target is stated relative to a calibration run on the same machine, never as a bare number of seconds.
- The files that several units will change are named, and the pattern that keeps the units apart is stated. A shared file with no owner is a finding.
- The code itself: the folder tree, what goes where, when a file is split, how the code is written, the patterns, the kept data and the tests are each decided with an example, or written down as open with who decides. A change that touches none of them needs none. A subject that is silent is a finding.
- For each step that waits on something slow or outside, the design says what is held while it waits, how many such steps can run at once, and what stops working when every place is taken.
- The reach of a failure: for each component, what stops working when it fails, and whether the design says so.
- A claim about code is read in the code, with the file and function named.
- Threats cover each requirement that handles data, money, identity or the network, each permission or grant a component takes, and each test copy that shares an identity with the real thing.
- Each threat has what it protects, the attack and the mitigation, and a mitigation points to a component, a decision or a check that carries it.

## Order

1. The output of the consistency script.
2. The architecture method as your request names it (`design-architecture`) and, for the threats, `threat-model`.
3. The human's answers to the stage's questions.
4. The components, decisions, targets and threats, one ID at a time.
5. The approved requirements and journeys they serve.

## Tools

- The tools of `SKILL.md`.
- To check a cycle, follow `depends_on` from record to record, starting at a record the script did not already name. The script reports the cycles it finds: file nothing it reports.

## A finding holds

- The record ID, the claim that does not hold and what holds against it: the file and function, the missing link, the cycle's path.
- The action that fixes it: the record to add, the dependency to remove or the target to restate.
- One missing grant threat is one finding, not one per file the grant touches.
- High or medium only when units built on this design would conflict, loop or miss a threat.
