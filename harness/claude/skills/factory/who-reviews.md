# Who reviews the code

Every project with a code repository gets one answer to this, and the answer decides whether a merge waits for the human. It is asked once, in round three of `design-questions`, and it is a rule of the project: later intents read it and do not ask again. The human changes it at any time with a sentence.

**Until they have answered, every merge waits for their yes.** Only their own answer counts:

- When they are away or leave the question open, record nothing. Your pick is no answer here, and it does not go onto the design page as a choice of yours.
- A yes to a design gate is no answer to this question, whatever the page says.
- A small job does not ask it. Ask for that merge alone, as `small-work.md` says.

## The question

Each option says what it costs their time, in figures that fit this project. Never call an option by its number or place, name it: the page puts the advised one first. On a question page the options stand like this, because what Done sends is read as typed:

```
- 1 | question | Who reviews the code of this project?
  context: To review is to read new code before it counts. A merge brings it onto the main branch, the version that counts. Checks are tests that run by themselves, and green means that all of them passed. The design and the final result come to you in any case.
  options: The whole code reviewed by me before a merge, an hour of my reading for a large one | A named part reviewed by me before a merge, a shorter read for a merge that touches it, the rest by agents | The whole code reviewed by agents, the merge by the session on green checks, 0 minutes of my reading [advised]
  advice: Agents review all of it.
  reason: The tool is small, nothing in it touches money, and you said that you will not read code.
```

When a merge puts the product live by itself, the option for agents alone says so in its own words, because the standing yes covers a deploy only when the picked text names it: `The whole code reviewed by agents, the merge by the session on green checks, the deploy that follows it too, 0 minutes of my reading`.

Mark the pick that fits this project and give the reason from it: what a mistake costs here, and how much code the human wants to read.

"A named part" opens the next question on the same page, which paths, as a follow-up with several picks. Take them from the real tree of this project, or for a new one from the tree you propose, each with its reason, and mark the ones you advise. The page adds Other, for a path you did not think of:

```
- 2 | question | Which paths are read by you before a merge?
  follows: 1 | A named part
  several: yes
  context: Every path that you leave out is reviewed by agents.
  advice: The marked ones.
  reason: They hold rules, money and what others build on, and they change rarely.
  option: src/rules [advised]
    why: The rules for late fees.
  option: src/pay [advised]
    why: Money.
  option: migrations [advised]
    why: The shape of the kept data.
  option: api/openapi.yaml [advised]
    why: What others build on.
  option: src/screens
    why: What members see. It also comes to you in the final result.
```

Name in the context what no option holds and why, such as `src/generated`, which a tool writes. In the chat ask the same as a list, right after their answer. Where one option stands for several paths, name them in the text of the option itself, because the answer carries that text and never a block below it.

## Record it

1. Write the rule into the project's instruction file, or another rule file, with the paths and the commands below when there are paths.
2. Ask the judge in the same turn with the words they sent: `bf verdict ask --rule <path> --quote "<their answer>"`. For named paths quote the message that names them: Done sends each on a line of its own. It is their answer, so do not ask them to say it again.
3. The rule counts only once the judge has answered that they asked for it. Until then every merge waits.
4. Do not put it into "The way of building": a session may change that section by itself, and this one only the human changes.

In a workspace the rule names the repository it is for.

## What each answer asks of you

**The human reviews everything.** Each pull request waits for their yes.

**The human reviews named paths.** Before each merge compare the changed files with the paths by command, never by eye. Fetch the main branch first. COMMIT is the exact commit that will be merged, the head of the pull request, and no later push:

```
top="$(git rev-parse --show-toplevel)"
git -C "$top" diff --no-renames --ignore-submodules=none --name-only origin/main...COMMIT -- src/rules src/pay migrations api/openapi.yaml tests/promises
git -C "$top" diff --no-renames --ignore-submodules=none --name-only origin/main...COMMIT -- . ':(exclude)src/rules' ':(exclude)src/pay' ':(exclude)migrations' ':(exclude)api/openapi.yaml' ':(exclude)tests/promises' ':(exclude)src/generated' ':(exclude)src/wiring'
```

- The first prints what is theirs. When it prints anything, the pull request waits for their yes.
- The second prints what fits no line. Ask once whose it is, and until they answer it is theirs. Their answer goes into the rule.
- Printing nothing counts only when the command succeeded. When the fetch or one of the two ended with an error, or `origin/main` or COMMIT is missing, the pull request waits.
- They run from the top folder, because a path is read from the folder a command runs in, and from a subfolder both can print nothing.
- When both succeeded and printed nothing, the pull request merges as under "Agents review everything".
- Cut the work so that their paths and the others do not share a pull request where that is possible.

**Agents review everything.** The answer is a standing yes to merge this project's pull requests onto its main branch when all checks are green, with no further question.

- Green means that at least one check exists, and that all of them ran and passed on the exact commit that is merged. No check, a skipped one or one that still runs is not green.
- An agent who did not write the code reviews it, and an open finding holds the merge.

The standing yes does not cover, and you ask as before for:

- a change that switches off or weakens a check;
- anything outside the approved design. A small fix that changes nothing an approved design decided is covered;
- a way around a protection of the branch;
- a release, and a deploy that a merge starts, unless the text of the option they picked named the deploy;
- a change of this rule.

The design gate and the final gate stay as they are, whatever the answer is.
