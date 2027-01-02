---
name: ways-to-build
description: Questions to answer before a build starts, with the usual options and what each costs, and what to look for while a build runs. Load it when a build is about to start, or when a running build feels slow. Knowledge to read, not steps to follow.
---

# Ways to build

Nobody has to follow this. It lists questions and the usual answers so that you can think about them. You decide which ones matter for this project and this person, and the options below are examples, not a menu. What to ask about the product itself, its code and how it runs is in `design-questions`.

## The point

Before a build starts, think about how the work will be delivered. Weigh the ways that fit this project, decide, and show the person at the design gate what you chose and what the others cost in waiting. Ask only what you cannot decide from the project itself, such as what may be spent.

## Questions and usual options

- **How does work land?** A pull request for each task. A pull request for each stage. One trunk branch that workers move forward themselves, with one pull request at the end. No pull request at all. The price: every pull request pays for its checks and its waiting again. A trunk pays once, and finds a broken join later. Another way: authors write and run only the cheap check, and one keeper compiles and tests the sum of what landed. The keeper fixes what is small and sends the rest back with the failing test's name and output. A verifier and a review stay apart from the authors and the keeper. You gain one compile for many pieces. The price: an author learns of a mistake later, and one session stays free for the keeping. Do not ask when one author builds or a compile is cheap.
  - In each round the keeper also runs a type check for every target the product is built for, because code behind a switch for another target is not compiled by an ordinary build.
  - Give each piece its lane when you order it: the hard core or a small change. A landing that holds both is split, and somebody reads a hard-core part while it is still on its branch.
  - Where several workers share a trunk, build the joined result first and move the trunk only when that compiles. Git can merge two changes without a conflict and still leave code that does not build.
  - One full check on the exact commit that becomes the trunk can replace a check on every branch and another one after landing. The reading of a hard-core part on its branch stays.
  - Shortly before a release, a branch for fixes alone keeps the release calm while new work carries on elsewhere. Whatever is fixed there also goes back to the trunk.
  - Close the list of what a release takes at one moment, and let what is found later wait for the next release, unless it loses or exposes something. A list that stays open holds up all that is finished.
  - A fault found just before a release is tried on the version in use too. When that one has it as well, holding the release back only keeps the older version in use.
  - Whether a merge onto the main branch waits for the person is a rule of the project and no part of the way of building: `who-reviews.md` of the `factory` skill.
  - While the person is still choosing what to fix in a piece, it does not move towards landing: no push for that and no pull request. Passed checks do not speak for them. Saving the work on a private branch is still fine.
- **What is checked, and when?** On each change, at each landing, at a gate, at the end. Is a check on a remote machine a gate that work waits for, or a reading that nobody waits for? A check of twenty minutes that fails four times in ten, put in front of every piece, costs more than the work. What to decide on how heavy the checks are, with the usual pick, is in the `factory` skill.
  - Ask of each check which step it guards. Trying the result on a copy can begin before the checks are through; publishing, installing or moving data cannot be taken back and needs every one of them.
  - A product for more than one platform is tested on all of them from early on. A fault that only one platform shows is cheap to mend then and dear at the end.
  - For a step that runs once, another round of polish may not pay. Consider how much harm the known faults can do and whether a smaller scope avoids them. This rests on little experience, so weigh it.
- **Who builds?** Subagents inside one session, several sessions, or one session together with the person. A session of its own is for work a person wants to watch or steer. Width comes from subagents. An app may run only a few sessions at once.
  - Pages and texts seldom need your model: write a brief and hand them to a cheaper agent. A copy of yourself costs what you cost, so keep it for work that cannot be done without the whole conversation.
- **How wide?** How many things at once, and what does the machine carry? Ask the person about their machine. Do not guess, and do not guard it tighter than they ask.
- **What does the person want to see on the way?** Only the design gate and the result, or working pieces at gates in between.
- **Public or private?** Text that must stay private is checked before it reaches a public place. How often does the work go there?
  - Whatever goes to a public place is first checked for leaks by someone who did not write it. That goes for a merge and a one-line fix too, and it takes in the commit messages and the history. The author's own search is not that check.

- **What comes first?** Quality, speed or tokens. The default order is quality, then speed, then tokens. Quality means the result matches what the person asked for and what they approved, or does better where they have real gaps. Speed does not buy lower quality unless the person says so, as for a first version that tries an idea. Tokens move up only on the person's word. Do not ask when the job is small or the request already says.
- **How much usage may the build spend, and how wide may it run?** A small share with one worker at a time, a set cap with a few at once, or as much as speeds the work. More width costs more usage and needs more looking after. Do not ask when the job is small or the request already says.
- **What does a check on a remote machine cost?** Look it up before you ask: is the repository public or private, are minutes paid, does the person have runners of their own. With free minutes, lean on the remote check and push as often as it tells you something. With paid minutes, push less and check once more locally. With runners of their own, ask. In a public repository each push first passes the check for leaks above.
- **When is a whole suite worth its time?** Where catching a mistake now is cheaper than catching it later. Usual places are before a pull request and before a push to one. This is not a rule: when a remote check runs the same suite right after, an extra local run needs a reason.

- **What is off limits, and what must be shown before work is handed back?** Each rule costs one more loop for everyone under it. Usual candidates:
  - nothing beyond what the engine fixes anyway, the usual answer for a small job: it costs nothing and saves no extra look;
  - own tests pass before work lands: a short wait each time, and fewer breaks found by others;
  - a second agent reviews the risky parts: its time and tokens, and a mistake found before it is built on;
  - the interface is checked in a browser or a simulator, with screenshots: a slow step, and you see what a person would see;
  - a security review, or a penetration test, for code that takes input from outside or holds secrets or money: the dearest one, for the costliest misses;
  - a limit on files or modules where two workers could collide, or where a part must not change: some waiting, and no overwritten work;
  - a limit on commands for what cannot be undone, such as a push to a public place, a deploy or a delete: a stop to ask, and nothing lost for good.
  A guard that turns honest work away can cost more than the gap it closes. So name the harm and who would cause it before you build a guard, a check or another mechanism, and see first whether a line of rule is enough or the cause can go.
  Do not ask when the job is small or the request already says.

- **Where does heavy work run?** This machine, sessions on cloud machines, or both. This machine needs room for the builds and leaves the person's other work slower. Cloud sessions need a remote that the records and the code are pushed to, an environment with the engine and the tools, and the person's say on what it costs. Do not ask when the job is small, nothing heavy runs, or the request already says.
  - Every working copy builds into its own folder. When two share one, a test may start the program of the other copy and report on the wrong code.
  - Try a cache or another build setting in one folder and measure it before every copy gets it. A cache that grows needs a size limit, which is better than switching it off.

Every list above is open. Offer the person a way that is not on it when it fits better.

## What the person reads and decides

- Before you ask, read what they have already answered. Put to them only what is still open, and fold the rest away as settled, each point with its source.
- Write a permission they gave for good into the way of building, in their words and with its conditions and limits, and read it before you ask again. It stands in for no approval that the engine asks for.
- A page with hundreds of items needs groups, each folded under a line or two that sums it up. Someone who did not write that summary compares it with what it covers.
- Wait with a new version of a page until they have finished reading: the page may load again and lose what they were writing in a note.
- In a document made without the page tool, mark each line that changed since they read it, and keep the earlier wording.
- A later addition or ruling reaches builders too, so have it compared with the approved design like the first job file, the lines behind a fold included. The gaps go into the file, because a message is soon out of sight.

## While the build runs

Look at it from time to time. A slow place looks like one of these:

- finished work that has not landed;
- the same check failing again and again;
- everybody waiting for one thing;
- a machine with nothing to do;
- a piece that others wait for and that sits uncommitted;
- a check queued behind another;
- a test loop that compiles far more than it tests;
- a machine loaded several times over;
- a disk that shrinks fast.

`watch-examples.md` beside this file has short example checks for some of these, with when each helps and what it costs.

Where a small change has to sit through a long compile, look at what is compiled: the change may need only its own tests, a large test program can become several, and code that nobody calls can go.

When you find one, change the way of working, tell the conductor, write one line in the ledger, and put an important change on the list for the person, with the way back.

When a piece is finished, change its state in the same step everywhere it stands.

The loop on slowness (its steps are in the `factory` skill) keeps its list in `factory/slowness.md`, so that the next lead starts from it. Each line that starts with `- ` is one thing, with its parts between ` | `:

```
- what costs time | the measured time | the cause | what was done | the time after
```

A line is open until its fifth part, the time after, is written. Write `left as it is` there for one that is not worth doing. `bf pulse` prints the open lines, and the engine reads nothing else in the file.

Width: many agents are fine. Hundreds only when the person asks for them or approves them. Processor time and waiting time are usually scarcer than tokens.

## Add what you learned

A project may add its own lessons here: which question paid off, which option cost more than it showed.
