---
name: design-architecture
description: Craft knowledge for the architecture stage of a design: the method and the parts of the components, decisions and targets. Load it when you want it, when you draft or change components, decisions or targets; nothing here is a rule you must follow.
---

# The architecture stage

The architecture says which parts the product has, what each part may use, and which numbers the build must meet. Threats of this stage are drafted with `threat-model`; markets and legal records with `legal-design`.

## Method

1. Read the approved requirements. Before you draft, put to the human (through the main session) each choice that changes the result and that you cannot decide yourself, each with what it is in plain words, the problem and the options with a reason each, your pick marked. Draft against your picks.
2. Record the decision about heavy tests first, before every other decision of the stage: which tests are heavy and so wait for a place on the machine, and which suite a unit's check does not run. Then propose the project's layers in one decision with `layers`, the layer names in order. With no such decision the components use `interface`, `application`, `domain` and `infrastructure`.
3. Draft the components. Each has one `layer` from the list, a `depends_on` (an empty list when it uses no other component) and the requirements it serves. A component depends on another only when its code, tests or scripts use the other's code or files at build, test or run time. Naming another component in text an agent reads is no dependency. A component depends on its own layer or an inner one, and the dependencies make no cycle. (This catches the missing lists, the cycles and the layering that sent architectures back.)
4. Write one decision that names the files nearly every unit will append to, such as the composition root, the strings files and the registries, and the pattern that keeps units apart on them. Examples of a pattern: one unit owns the file and the others add their entries as files of their own that the owner's file reads; or one early unit adds every line the later units need. Give each such file one owner or one pattern, never leave it to the units. (This catches the conflicts that came back round after round when units landed on a shared file.)
5. For each decision, name the options you rejected and why, in one sentence each. Where there was nothing to choose, write no decision record, and where the human or another record already settled it, link to that.
6. Draft the targets. A target has a number and says how it is measured. State every timing target relative to a calibration run on the same machine, as a multiple of what a named calibration run takes there, never as a raw wall-clock limit. (This catches the timing tests that failed under load in each run.) Do not design non-functional needs per unit; the intent's targets say them once. A large refactoring starts with a check that fails when today's figures get worse, for example the number of import cycles or the length of the longest file. After it come small steps, and none of them changes what the product does.
7. Check the stage against itself: every component serves a requirement, every requirement is served by a component or a decision, every threat names a protected part that exists, and every mitigation appears in a component, a decision or a check. Where a threat has no mitigation in the design, add it to the component that can carry it.
8. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the project names that document's file in its text.
9. Run the consistency script after every edit and before you report, as `design-consistency` says, and fix what it reports.

You design only: you measure nothing and build no prototype. When a target needs a fact that no receipt or reading of the code gives, name the gap in your report.

Tell the human when no threat was recorded for a part that handles secrets or outside input.

## Result

What you hand in:

- the heavy tests decision, and the layers decision when the project has its own layers;
- components, each with `depends_on`, `layer` and the requirements it serves;
- the decision on the shared files and the pattern that keeps units apart;
- decisions, each with its `chosen` option, its rejected options and why;
- targets, each with a number and how it is measured, timing targets relative to a calibration run;
- coverage: the components, decisions and threats in the set, or one decision that architecture and threats are not affected.

A blocked report carries a note: what holds the work and what would end the hold, in plain words.

Report to whoever asked you, and close with each call you made without asking and the other option.

What the human is to read or decide shows the thing itself, in the record or finding that reaches them (`.claude/rules/factory.md`, "Show the thing").
