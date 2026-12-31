# Gate design

version: 1
name: gate-design-converter-4a5760a5
intro: This is the design gate design, round 1. What you approve is kept exactly as it stands here. 3 of 4 lines are your approved words, unchanged. 1 line was rewritten, and a closed section below shows it beside the words it stands for.
gate-question: Do you approve what this page lists as promises?
fact.id: Id
fact.was: Approved text
fact.was-part: Approved, detail
fact.before: Text before
fact.now: Text now
fact.now-part: Now, detail
fact.why: Why
fact.who: Who
fact.cost: Cost of a redo
fact.found: From a message of yours
fact.added: New here, in no text you approved
fact.message: Your message
fact.first-text: First text
fact.second-text: Second text
fact.said: Quoted by the session as yours, not checked

## Open list
note: These are the changes and decisions that wait for your word. A yes to this gate keeps all of them as they stand here and closes them. If you want one of them otherwise, say that instead of a yes.

- D-1 | decision | A reader failed A-2, a part of the move of default/unitconv, and the main session lets it stand. The reader said: It names no exit code.
  why: The approved text names no exit code either.
  who: bf oldrun clear
  undo: Ask to redo this entry: the fail counts again, and the move is not done before A-2 is mended and read.
  cost: One item is written and read again.
- D-2 | decision | Approved files of the old run default/unitconv, or files that may be, that no branch of the project has: 1. Places: 1, each behind a fold of its own that names the files by folder. `bf oldrun outside default/unitconv --all` names the files in the terminal.
  why: Whoever takes the old working copies away loses these files, and the move of default/unitconv ends the old run. Your answer holds for each working copy, clone or folder named here as a whole, also for files that come there later, but not for a main checkout of the project. Nothing is deleted by it.
  who: bf oldrun outside-ask
  undo: Ask to redo this entry: the files you want are brought to a main branch before the move is done.
  cost: A few files are committed. After the working copies are gone the files cannot be brought back.
  fold: Files in /tmp/bf-gen/0.1.3-half/moved/project, not committed there: 1
    In notes/ (1):
    notes/units.md
  fold: Not listed, only counted
    Other uncommitted files in /tmp/bf-gen/0.1.3-half/moved/project: 190. No approved record names their path, so look at them before you take it away.
- RF-727539cc | rules | These rule files were taken as accepted as they stand: factory/policy.toml. From now on a change of them needs your words.
  Keep leaves each of these files as it stands.

## Rewritten lines (1)
note: Promises with such lines: 1. Lines that say one text in other words: 1.
note: These lines of the promises are not your approved words. Under each stand the approved words that it is to say the same as.

- lines.A-1 | rewritten | A-1 says 1 line in other words.
  old: 1. The last decimal is rounded half up.
    R-1
    2
    1-2
    open

## Checks
note: No check is registered.


## 1. Promises

- A-1 | promise | A result has three decimals. [R-1 1]
  1. The last decimal is rounded half up. [R-1 2]
  2. A result under 0.001 is written in full. [R-1 3]
  old: What you approved as R-1 (A result has three decimals) on 2026-12-31
    R-1
    1-3
    1-3
- A-2 | promise | An unknown unit is refused. [R-2 1]
  see: A-1
  old: What you approved as R-2 (An unknown unit is refused) on 2026-12-31
    R-2
    1
    1

## 2. Background

- B-1 | idea | A small unit converter for lengths and masses, listed in notes/units.md. [I-1 all]
  from: I-1
  old: What you approved as I-1 (A small unit converter) on 2026-12-31
    I-1
    1-2
    1-2

## 3. What was said

- W-1 | answer | Asked how many decimals, they picked three decimals and wrote: enough for a kitchen scale.
  from: Q-1
- W-2 | rule | Accepted: Errors go to the error stream.
  from: P-1
- W-3 | rule | Declined: Every number is a float.
  from: P-2
- W-4 | rule | Written by hand: Names of units are lower case.
  from: by-hand-project-ee6ba4b6

## Texts that the entries point at

- text.I-1 | text | I-1
  more: 1 (title): A small unit converter
    2 (text): Lengths and masses, listed in notes/units.md.
- text.R-1 | text | R-1
  more: 1 (title): A result has three decimals
    2 (text): It is rounded half up.
    3 (text): A result under 0.001 is written in full.
- text.R-2 | text | R-2
  more: 1 (title): An unknown unit is refused
