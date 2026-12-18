---
name: design-architecture
description: The method of the architecture stage and the fixed parts of the components, decisions and targets it hands in. Read it when you draft or change components, decisions or targets.
---

# The architecture stage

The architecture says which parts the product has, what each part may use, and which numbers the build must meet. Threats of this stage are drafted by the security expert, with `threat-model`; markets and legal records by `legal-design`.

## Method

1. Read the approved requirements. File with `bf ask --file <q.json> --stage architecture` each choice that changes the result and that you cannot decide yourself, each with a `title`, a `context`, a `kind` and options that carry `key`, `text`, `proposed` and `why`, before you draft. Draft against your proposals.
2. Record the decision about heavy tests first, before every other decision of the stage: which tests are heavy and so wait for a place on the machine, and which suite a unit's check does not run. Then propose the project's layers in one decision with `layers`, the layer names in order. With no such decision the components use `interface`, `application`, `domain` and `infrastructure`.
3. Draft the components. Each has one `layer` from the list, a `depends_on` (an empty list when it uses no other component) and the requirements it serves. A component depends on another only when its code, tests or scripts use the other's code or files at build, test or run time. Naming another component in text an agent reads is no dependency. A component depends on its own layer or an inner one, and the dependencies make no cycle. (This catches the missing lists, the cycles and the layering that sent architectures back.)
4. Write one decision that names the files nearly every unit will append to, such as the composition root, the strings files and the registries, and the pattern that keeps units apart on them. Examples of a pattern: one unit owns the file and the others add their entries as files of their own that the owner's file reads; or one early unit adds every line the later units need. Give each such file one owner or one pattern, never leave it to the units. (This catches the conflicts that came back wave after wave when units landed on a shared file.)
5. For each decision, name the options you rejected and why, in one sentence each.
6. Draft the targets. A target has a number and says how it is measured. State every timing target relative to a calibration run on the same machine, as a multiple of what a named calibration run takes there, never as a raw wall-clock limit. (This catches the timing tests that failed under load in each run.) Do not design non-functional needs per unit; the intent's targets say them once.
7. Check the stage against itself: every component serves a requirement, every requirement is served by a component or a decision, every threat names a protected part that exists, and every mitigation appears in a component, a decision or a check. Where a threat has no mitigation in the design, add it to the component that can carry it.
8. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the space names that document's file in its text.
9. Run the consistency script after every edit and before you report, as `design-consistency` says, and fix what it reports.

You design only: you measure nothing and build no prototype. When a target needs a fact that no receipt or reading of the code gives, name the gap in your report.

## Result

What you hand in:

- the heavy tests decision, and the layers decision when the project has its own layers;
- components, each with `depends_on`, `layer` and the requirements it serves;
- the decision on the shared files and the pattern that keeps units apart;
- decisions, each with its `chosen` option, its rejected options and why;
- targets, each with a number and how it is measured, timing targets relative to a calibration run;
- coverage: the components, decisions and threats in the set, or one decision that architecture and threats are not affected.

A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.

Report with `bf report design --role designer --result built --token <token>`; as a stage designer of an amendment, `bf report <A-n> --stage architecture --role designer --result built --token <token>`. Close with each call you made without asking and the other option.
