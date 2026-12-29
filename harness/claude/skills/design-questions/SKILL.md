---
name: design-questions
description: Questions worth asking the human while a design grows, in four rounds: the product and its people, how it behaves and looks, how the code is made, how it runs. Load it when an intent starts and before each stage of a design is drafted, to pick the few whose answer changes what gets built. Knowledge to read, not steps to follow.
---

# Questions worth asking while a design grows

The answers decide what gets built. What nobody asked, the session decides alone, and the person finds out when it is built. The list is open: when this product needs a question that is not here, ask it. The options named are examples and no menu. How the work is cut, checked, landed and paid for is in `ways-to-build`.

## How to use it

- **Pick.** For a new product go through the whole list, for a change through the parts it touches. Ask what only the person can answer and what changes the result. Of every other question you can say why not: the request says it, the code shows it, a rule settles it, or it does not matter here.
- **In rounds,** each before its part is drafted, because an answer settles later questions and opens new ones. A round takes the person about ten minutes, so a page holds eight questions at most: count them before you publish. The ninth and each after it is a later round or your own pick, which the article names as yours. When a round has nothing to ask, say so in one line and why. No round is skipped in silence.
- **Where.** More than about three questions go on a question page (`questions.md` of the factory skill). The round on how the code is made gets a page of its own when other rounds have questions too, and no round is swallowed by another. None stands open on the design page.
- **After every set of their answers,** also one they typed in the chat, say in one line what happens now and the time until you say the next thing: "I check my choices against your words, about five minutes."
- **A small job** gets none of these. A first try that will be thrown away needs what the first version is for, and little else.
- **In the words of their world.** Explain a term in one plain sentence in the question itself, in general and for this project: "Domain-driven design cuts the code by the subjects of the business, each with a firm border. Here that would be `boats`, `lessons` and `bills`."
- **Two to four options that fit this project,** each with what it costs later, and your pick with its reason. "Not known yet" and "not needed" are options where they are true, so that nobody has to invent something.
- **A question that hangs on an answer** stands on the same page as a follow-up of that option, not on a second page and not as "if yes, which?" in the first. The four rounds stay: a follow-up asks the detail of one pick, and a round what you can ask only once its part is known.
- **More than one pick** where several can be true at once: which folders, which languages, which screens first. One pick where they exclude each other.
- **One question asks one thing.** Where a question holds four, parts of it stay without an answer and nobody notices. Give a limit in money or time as steps that start low, or as a free answer. Say why a way that they may expect is not among the options.
- **Show the thing in the option:** the folder tree, the same ten lines written both ways, a sketch of the screen, one real command with its output, three real names.
- **Where code exists, read it first.** Its ways are the answer unless they hurt. Then ask whether to keep them, and show the place where it hurts.
- **Read the answers against each other** and against the request. A vague one ("it depends", "a bit of both") or two that disagree get one more question before you draft.
- **An answer that holds for later work too** is proposed as a rule (`bf rule propose`), so that nobody asks again.
- **When the person is away,** or did not answer, take your pick, but never one that goes against their words: that one is asked. On the design page it stands as your own choice with the other option, like all you decided without asking. One question is left out of this: who reviews the code. Without their own answer nothing is recorded, and every merge waits for their yes.

A question that shows the thing, for a tool that books the boats of a sailing school:

```
What is the code cut by?

A) By subject: all about boats in one folder [my pick]    B) By layer: all storage in one folder
   boats/    rules.py  store.py  screen.py                   rules/    boats.py  lessons.py
   lessons/  rules.py  store.py  screen.py                   storage/  boats.py  lessons.py
                                                             screens/  boats.py  lessons.py

My pick is A: you add a subject far more often than you change how things are stored.
A costs a little repeated code. B spreads each new subject over three folders.
```

## Round one: the product and its people

**What it is for**
- Which problem does it solve, for whom, and how do they get by today?
- Why now?
- How will the person know that it worked? One or two things they can see or count.
- What does this already? Use it, buy it, build on it or build anew, and why?
- What must it do as well as the others, and what does it do that they do not?
- Is it for the person alone, for a few they know or for strangers? Does it earn money, and how?
- Who else has a say or must agree?

**The first version**
- What is the smallest version that is already useful?
- What must be in, what would be nice, and what is left out on purpose? What would bring that back in?
- What is built first: the riskiest part, the most useful one, or a thin way through everything that proves that the parts fit?
- Is it a try, a first version for a few, or something many depend on? What that means for quality, speed and tokens is under "What comes first?" in `ways-to-build`.
- Is there a date, a budget or something by others that it waits for?
- What worries the person most about it?
- What do they have already that it can use: a machine, an account, a mailbox, somebody who helps?

**People and what they do**
- Who uses it, who runs it, and who is only affected by it?
- What does each want to get done, from start to end, with or without a screen?
- How often, and how many of them at once?
- May they do different things? Who gives and takes rights?
- Which languages, countries and devices? Who cannot see, hear or use a mouse?

## Round two: how it behaves and looks

**Behaviour**
- Which things does it deal with, and what is each called? Which states can one be in, and who moves it on?
- Which rules of the business hold: limits, prices, deadlines, who comes first?
- What happens when it goes wrong in the middle: tell them, undo, try again, ask somebody?
- What about wrong input, the same action twice, two people at once, the empty start, a very large amount?
- What can be taken back, and for how long? Is a deleted thing gone?
- Who is told of what, and how: on the screen, by mail, by a message, not at all?
- What may it do by itself, and what only after a person said yes?

**Look and feel, where there is a screen**
- What do they see first, and what is the most common way through?
- Is there a brand, a design system or a product it should feel like?
- Where an interaction has more than one good shape: which one, shown as sketches?
- What does each screen show while it loads, when it is empty and after an error?
- Phone, desktop or both? A dark look? Which level of accessibility?
- In which tone does it talk?

**Without a screen**
- What does a command, a route, a mail or a file look like to the person who uses it? Show one real call with its answer.
- What does an error say, and what can they do with it?

**Data and trust** (the questions of `threat-model` and `legal-design` belong here)
- What is kept, where, for how long, and who owns it?
- What of it is private, and who must never see it?
- How do people prove who they are?
- What would hurt most: lost data, leaked data, wrong data or an hour of standstill?
- Which laws or contracts apply: personal data, payments, health, children, tax, the licences of what is used?
- How does old data come in, and how does a person get theirs out?

**Other systems**
- What must it talk to, and what happens when that is slow, down or changed?
- Who else will build on it, and what may they rely on after a new version?

**How good it must be**
- How fast must what feel, with how much data and how many people? In numbers, or "as fast as what it replaces".
- How long may it be down, and how much work may be lost?
- What may it cost to run in a month?
- Must it work without a network?

## Round three: how the code is made

This round is the easiest to wave through, because few people ask about code by themselves. Somebody will read it, change it and hand it on. So a new project with code is asked before the architecture is drafted at least what the code is cut by (the tree), how it is written (the same ten lines, shown both ways) and who reviews it, unless the request, the code or a rule answers it.

**The kind of structure**
- One program or several? One repository or several? One plain program is the usual start.
- What is the code cut by: by feature, by technical layer, or by subject of the business with firm borders (domain-driven design)? The last pays where the business has many rules, and is a burden in a small tool.
- Does the core know about storage and the network, or do they plug into it from outside (ports and adapters)?
- Do the parts call each other, or send each other events?
- Which patterns are used on purpose, and which are not wanted here?
- Of what will there be a second one: a store, a country, a kind of user? Only that is built to be extended.

**Folders and files**
- The folder tree: as it will be for new work, before beside after where code exists.
- Into which folder does each kind of new thing go?
- When is a file or a module split: by size, by a second reason to change, by a second user of it?
- Where does shared code live, and what must a thing have before it may go there? What may import what?
- Where do generated files, settings and test data live?

**Names**
- One word for one thing, in the code as on the screen: which words?
- How are files, types, functions, tables, routes and events named? Full words or short ones?
- Which language are names and comments in?

**How the code is written**
- Which language and version, which framework, and what does the person know well enough to read?
- Who decides about a new dependency, and which licences are fine?
- Which formatter and lint rules? Does a warning stop the build? How strict are the types?
- How is an error written: thrown, returned or wrapped, and where does it become a message for a person?
- Functions and plain data, or objects? May data change after it is made?
- When is a comment wanted, and what must be documented?
- How is work that runs at the same time written, where there is any?
- What does a line of the log hold, and what may never stand in one?
- One finished file of each kind as the pattern: "The rest like this?"

**Who reviews the code** (asked once in every project with a code repository, but not for a small job)
- Does the person review all of it, named parts of it, or none, with agents for the rest? `who-reviews.md` of the factory skill has the wording, what each answer leads to and how it becomes a rule.
- After "named parts", as its follow-up with several picks: which paths, proposed from the real tree with a reason each?

**Storage and tests**
- Which store, and why not the simplest one, such as a file? How does the shape of the data change later, with old data in it?
- What must be proven, and at which level: small tests of rules, tests through the whole thing, both?
- Tests before the code, beside it or after a first version? Real parts or stand-ins for storage and outside services?
- Where do tests live, how are they named, and which of them will the person read?

## Round four: how it runs

- Where does it run, who starts it and who pays for it? Which accounts are there already?
- How does a new version reach people: by hand, by itself, to a few first? Who says yes to it?
- How does one go back to the version before?
- Is there a place to try it before it is real, and with which data?
- Where do keys and passwords live?
- How does a person learn that it is broken, who is told, and what do they look at first?
- A backup of what, how often, and has anybody tried to bring it back?
- What happens when many more people come than expected?
- Who looks after it in a year?
