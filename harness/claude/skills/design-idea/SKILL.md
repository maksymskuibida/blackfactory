---
name: design-idea
description: The method of the idea stage and the fixed parts of the idea it hands in. Read it when you draft the idea record and the idea file of a run.
---

# The idea stage

The idea stage turns the human's words into one record the human can say go or stop to. This skill keeps the idea method as it was and adds no step.

## Method

1. Read the human's description and every answer to the stage's questions. Before you draft, file with `bf ask --file <q.json> --stage idea` each question that changes the result and that you cannot decide yourself: the inputs to a go or stop call, the markets the product faces, and what v1 leaves out. Give each question a `title`, a `context`, a `kind` (single, multi or text) and options that carry `key`, `text`, `proposed` and `why`, and draft against your proposals. Never ask what you can decide, and never ask in chat.
2. Put what you wrote in two places: one idea record `I` and the idea file `factory/idea.md`. Both hold the same parts, in the same words:
   - the problem the product solves;
   - the user it is for;
   - the success measures, each one something that can be measured;
   - what v1 leaves out;
   - the risks;
   - where the product faces a market, a first market and legal pass: which markets, and what in the product the law or the market's rules touch.
3. Put a source tag on every claim: `[desc]` for the human's own words, `[Q3]` (the question's number) for an answer, `[assumption]` for what you supposed. Name each assumption that the go decision rests on, so the human sees what the go stands on. Keep the human's words apart from your reading of them, and never write into the idea what the human did not say.
4. Write one decision record `D` for each scope call: what is in, what is out and why. A decision that rests on the human's answer links the question.
5. Write the idea file where the drafts folder says, as `bf-commands` explains, and take it in with `bf hand-in idea --file <that file>`. Never write into `factory/` yourself.
6. Wording: Keep each record's title to one short sentence and put the detail in its text. Write each item (an acceptance line, an option, a reason) as one sentence. A record that rests on a knowledge document of the space names that document's file in its text.
7. Run the consistency script after every edit and before you report, as `design-consistency` says, and fix what it reports.

You design only: you do not measure, build or test anything. When the idea needs a fact that nothing you can read gives, name the gap in your report and write the claim as an assumption.

## Result

What you hand in, and what the engine checks for each part:

- one idea record `I`, with its parts: problem, user, success measures, what v1 leaves out, risks, and a first market and legal pass where the product faces a market (a product with no market says so in one sentence);
- a source tag on every claim, in the record and in the file;
- one decision record `D` for each scope call, with its `chosen` part;
- when the product faces a market, the markets record, with its `markets` part;
- the idea file `factory/idea.md`, taken in with `bf hand-in idea --file`.

The review of this stage reads the same four things: every claim has a tag, the assumptions the go rests on are named, each success measure can be measured, and scope, what v1 leaves out and the risks are stated and do not contradict each other.

A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.

Report it with `bf report design --role designer --result built --token <token>`, and in the closing message list each call you made without asking, each with the other option.
