---
name: design-architecture
description: Craft knowledge for the architecture stage of a design: the method, the parts of the components, decisions and targets, and how the code is laid out, written, split and tested. Load it when you want it, when you draft or change components, decisions or targets; nothing here is a rule you must follow.
---

# The architecture stage

The architecture says which parts the product has, what each part may use, how its code is laid out and written, and which numbers the build must meet. Threats of this stage are drafted with `threat-model`; markets and legal records with `legal-design`.

## The code itself

Components alone do not tell a builder where a file goes or how an error is written. What is not settled here every builder settles again in their own way, and no page can show it to the human. This is what there is to settle, in whatever records and order suit the project, by the human's answers where they were asked. A small change settles only what it touches. What you leave open you write down as open, with who decides it.

- **What is there already.** Where code exists, open several files of each kind before you draft, not only the list of folders. Say which of its ways stay and which change and why, each with a file where you saw it. A way that stays needs one sentence and an example, and no rejected options.
- **The folder tree as it will be,** down to the files that matter, each with a few words on what it holds. Where code exists, the tree of today stands beside it, and a new project shows its tree alone.
- **What goes where, and what may use what.** Say it so that somebody with a new file knows its folder: "A new supplier format is one file in `readers/`. A reader never opens the database." Settle a case that could go in two places. Say what holds the rule: the compiler, a check, or only the eye of a reviewer.
- **When a file or a module is split, and when not.** Name a sign that can be seen, such as a second reason to change it, a half that others use alone, or a number of lines: "A reader is split when it reads two formats, and not because it is long."
- **How the code is written.** Names; errors (who raises one, who catches it, what the person reads, which exit code or status, what happens with one that nobody foresaw); state (who holds it and who may change it); comments (what deserves one). "Clean" and "readable" decide nothing. A few real lines in the project's language show more than the rules do:

  ```python
  # The supplier sends 0 for "not known", never for "free".
  def price_of(row: Row) -> Price:
      if row.cents == 0:
          raise UnknownPrice(row.line)  # main.py prints "Line 12 has no price." and ends with 2
      return Price(row.cents)
  ```

- **The approach and the patterns.** For each: what it means in general, for a reader who never heard its name; why it fits this job; where it stands in the tree; what it costs. "Ports and adapters: the core says what it needs, and small files at the edge know how to get it. Here the rules for late fees never learn that the loans lie in SQLite, so they are tested without a database. It costs one more file for each source." Leave out a pattern that solves nothing here. When you go without one that a reader would expect, say why.
- **What data is kept, and in which form.** Show one real entry: a row, a file, a message. Say where it lies, who writes it, what tells two entries apart, how long it stays, and what happens to the old ones when the form changes.
- **What is held while slow work runs.** For each use case with slow or outside work, such as the network, another program, a large file, a request body or a wait for a person, say what scarce and shared thing is held while it runs (a database connection or transaction, a lock, a place in a pool), best nothing. Where something must be held, say how many such steps can run at once, the time limit of each, and what a caller gets when every place is taken.
- **How it is tested.** Which kind of test covers which part, where the tests stand, what is real in them and what is stood in for, and one test by its name with what it proves.

Put trees and lines of code into the part `code:` of a record, which keeps the spaces.

## Method

1. Read the approved requirements. Before you draft, put to the human (through the main session) each choice that changes the result and that you cannot decide yourself, each with what it is in plain words, the problem and the options with a reason each, your pick marked. Rounds three and four of `design-questions` list what is worth asking about the code and how it runs. Draft against your picks, and mark each choice nobody was asked about as yours, with the other option.
2. Record the decision about heavy tests first, before every other decision of the stage: which tests are heavy and so wait for a place on the machine, and which suite a unit's check does not run. Then propose the project's layers in one decision with `layers`, the layer names in order. With no such decision the components use `interface`, `application`, `domain` and `infrastructure`.
3. Draft the components. Each has one `layer` from the list, a `depends_on` (an empty list when it uses no other component) and the requirements it serves. A component depends on another only when its code, tests or scripts use the other's code or files at build, test or run time. Naming another component in text an agent reads is no dependency. A component depends on its own layer or an inner one, and the dependencies make no cycle. (This catches the missing lists, the cycles and the layering that sent architectures back.)
4. Write one decision that names the files nearly every unit will append to, such as the composition root, the strings files and the registries, and the pattern that keeps units apart on them. Examples of a pattern: one unit owns the file and the others add their entries as files of their own that the owner's file reads; or one early unit adds every line the later units need. Give each such file one owner or one pattern, never leave it to the units. (This catches the conflicts that came back round after round when units landed on a shared file.)
5. For each decision, name the options you rejected and why, in one sentence each. Where there was nothing to choose, write no decision record, and where the human or another record already settled it, link to that.
6. Draft the targets. A target has a number and says how it is measured. State every timing target relative to a calibration run on the same machine, as a multiple of what a named calibration run takes there, never as a raw wall-clock limit. (This catches the timing tests that failed under load in each run.) Do not design non-functional needs per unit; the intent's targets say them once. A large refactoring starts with a check that fails when today's figures get worse, for example the number of import cycles or the length of the longest file. After it come small steps, and none of them changes what the product does.
7. Check the stage against itself: every component serves a requirement, every requirement is served by a component or a decision, every threat names a protected part that exists, every mitigation appears in a component, a decision or a check, and every folder of the tree belongs to a component. Where a threat has no mitigation in the design, add it to the component that can carry it.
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
- the points of "The code itself" that the change touches, each decided and shown, or written down as open;
- targets, each with a number and how it is measured, timing targets relative to a calibration run;
- coverage: the components, decisions and threats in the set, or one decision that architecture and threats are not affected.

A blocked report carries a note: what holds the work and what would end the hold, in plain words.

Report to whoever asked you, and close with each call you made without asking and the other option.

What the human is to read or decide shows the thing itself, in the record or finding that reaches them (`.claude/rules/factory.md`, "Show the thing").
