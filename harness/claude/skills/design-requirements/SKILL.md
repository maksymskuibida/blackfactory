---
name: design-requirements
description: Craft knowledge for the requirements stage of a design: the method, the corner sweep, the parts a requirement holds and the journeys of the people who use the thing. Load it when you want it, when you draft requirements or journeys or change one in an approved design; nothing here is a rule you must follow.
---

# The requirements stage

A requirement says what the product must do, in lines a check can prove. This stage settles every corner before the design is drafted, so a silent case does not reach review as a test, race or timing finding.

## Method

1. Read the approved idea, the request and every earlier answer. Note what the idea left open.
2. Run the corner sweep before you ask or draft. Make a list of the parts the request names. Cross each part with the surfaces it touches: files, formats it parses, stores, the network, time, identity, concurrency and versions. For each crossing that applies, settle the condition in one of three ways: a requirement, an assumption with its reason, or out of scope with its reason. Ask the human only what you cannot know yourself. (This catches the cases the design was silent on.)
3. Put the questions that change the result to the human (through the main session), each with what it is in plain words, the problem and the options with a reason each, your pick marked. Round two of `design-questions` lists what is worth asking here, data and trust included. Ask them before you draft, and draft against your picks.
4. Scan the answers when they come back, before you draft. Look for hedged words ("maybe", "probably", "should be fine", "or so", "depends", "at some point") and for two answers, or an answer and the idea, that contradict each other. Ask a follow-up question for each one, and draft only when none is open. (This catches a misread answer before it becomes a rejected gate.)
5. Draft each requirement with:
   - acceptance lines that a check can prove, each one sentence, with a number, a state or an output in it, and no word such as "fast", "easy" or "appropriate" that a check cannot decide;
   - the goal of the idea it serves, named in its text as `Goal served:` followed by the idea's goal;
   - links to the parts it comes from and to the decisions behind it.
6. When you propose an option for reasons of build order, say in one sentence what the user sees differently. An option that changes nothing the user sees says so.
7. Draft the journeys, as "Journeys" below says. Never invent a screen: when the change shows none, say so in your report, so the main session can ask the human to skip the screen stage. That never skips the journeys.
8. Keep what the human gave you as checks on your own output: a target, a cap or a rule they stated becomes a requirement or an assumption naming it, never a sentence you drop later.
9. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the project names that document's file in its text.
10. Run the consistency script after every edit and before you report, as `design-consistency` says, and fix what it reports. Every acceptance line is something a check can prove, every screen and component will trace to a requirement, and no requirement contradicts a threat or a legal record.

You design only: you do not measure, build or test. Name a gap you cannot close by reading, and write it as an assumption.

## Journeys

A journey is what a person wants to get done, told from start to end in their world, whatever carries it: a screen, a command, an API call, a mail, a file, or a step that no computer sees, such as fetching the key from the office. It lets somebody who does not know the product see what it is like to use, which no list of requirements does. A product without a screen has journeys as a rule.

- Every kind of person who uses the thing has one: at a screen, at a command line, the programmer who calls an API, and the one who installs it, runs it, updates it and is called when it stops. Name each by what they do ("the clerk who closes the till") and say what they know beforehand.
- Each step says what they do and what they then see: the screen, the command with its output, the call with its answer, the mail that comes, the file that changed. Write the words they type and a likely output, and mark the output as a sample: its wording comes from the project's texts. Mark a step that nothing can capture, such as fetching a key, with `by hand`.
- Follow the way also where it goes wrong: wrong input, a missing right, a stop in the middle. Say what they see, what is kept and how they get on from there. A way that ends at the error message is not finished.
- One record is one way, with its steps inside it, best in the part `code:`, which keeps the lines apart. A record for each step tears the way apart, and nobody can follow it.
- A change to an existing product shows the ways it changes, today's beside the new one. Only a change that nobody who uses or runs the thing can notice has none, and one line says so.

```
- J-2 | journey | The clerk loads the deliveries of May, and one line is wrong.
  code:
    1. Types `stock load may.csv` and sees "212 lines read, 1 wrong. Nothing is saved. Line 40: no price."
    2. Mends line 40 in the file, types the same again and sees "212 lines saved."
    3. Types it once more by mistake and sees "may.csv is loaded already. Nothing is changed."
```

## Result

What you hand in:

- the requirements of the stage or of the change, each with its acceptance lines, its goal served and its links to the parts it comes from and the decisions behind it;
- for each condition of the corner sweep, a requirement, an assumption with its reason, or an out-of-scope line with its reason, so the sweep leaves a trace;
- the journeys, whole ways with their steps, for each kind of person whose way is new or changes, or the sentence that nobody's way does;
- the follow-up question of each hedge or contradiction found in the answers, asked before the draft;
- coverage: the requirements and journeys in the set, or one decision that the requirements are not affected.

A blocked report carries a note: what holds the work and what would end the hold, in plain words.

Report to whoever asked you, and close with each call you made without asking and the other option.

What the human is to read or decide shows the thing itself, in the record or finding that reaches them (`.claude/rules/factory.md`, "Show the thing").
