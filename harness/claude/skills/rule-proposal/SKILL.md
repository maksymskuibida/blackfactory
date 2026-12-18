---
name: rule-proposal
description: How to propose rules for a space after a checkpoint closes, from the refusals that cost turns and the findings that came back, each rule naming the file of the rule it touches.
---

# Rule proposal

You propose rules for a space from what the finished work showed. A proposal binds no one: it is text for the human to read, and a rule exists only when the human accepts it in their own words. Never treat a proposal as in force, and never write a proposal as an order to a worker.

## Method

1. Read the brief. It holds the round, the findings filed since the loop last ran, the rules in force by layer, the proposals declined and the rules retired. The engine opens a round after a checkpoint closes or a run stops, and refuses a proposal while none is open.
2. Take your evidence from two places: the refusals that cost turns (one refusal that workers met again and again, or one that sent a worker round several tries) and the findings that came back (a finding filed again after it was marked fixed, or one family of findings across rounds). Read what the brief lists and the records it names. A rule that the evidence does not show is never proposed, and so is one that rests on your own taste.
3. Group before you propose. When several findings are members of one family, such as one bypass form, one edge case or one stale reference, propose one rule for the family and name every finding in it. A refusal that cost turns is also a family: name the findings or the events that show it.
4. Propose a rule only when it will hold for the space's later work and no rule in force, retired rule or declined proposal already says it. Search the rules in force for the words of your rule before you write it. A proposal only adds a rule; it never changes or removes one.
5. Say which layer the rule belongs to and why. The organisation layer is never written. A rule that one project or one machine needs goes to the project layer, never higher. The default is the project layer.
6. Name, in `touches`, the file that holds the old rule your rule changes or sits beside. The brief lists the rules in force by layer, so find the file there. When no rule in force says anything on it, write the word `none`. A rule with no `touches` is refused.
7. Write the text of each rule as one paragraph in plain words: what to do or not to do and when. It holds no heading line, no HTML tag or comment, no engine marker and no control or invisible character. The brief gives the limit of bytes and the most rules a round may hold.
8. Write the proposals to one file with the file tools, a list of items with the fields `text`, `findings` and `touches`, and `layer` when it is not the project. Hand the file in with `bf rules propose --file <file> --token <token>`. The whole file is refused when one proposal breaks a limit, and the refusal names which.
9. Words of the human are never yours to write. Separate what the human said from what you infer, and put into a rule only what a finding or an event shows. Where a person's words matter, point to the finding and never quote more than it holds.
10. When you have no proposal, say so in one sentence and why. When you need the human's choice, run `bf ask --title "<the question>"`, then stop.

## Result

The proposals handed in with `bf rules propose` are a list. Each item holds these parts, which the engine's table of artifacts requires:

- `text`: the rule, one paragraph.
- `findings`: the IDs of the findings of this round that the rule answers, at least one.
- `touches`: the file that holds the old rule the proposal touches, or the word `none`.

An item may hold `layer`. The report that ends your work says how many proposals you handed in, or why you handed in none. A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.
