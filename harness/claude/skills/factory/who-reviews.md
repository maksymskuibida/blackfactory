# Who reviews the code

Every project with a code repository gets one answer to this, and the answer decides whether a merge waits for the human. It is asked once, in round three of `design-questions`, and it is a rule of the project: later intents read it and do not ask again. The human changes it at any time with a sentence.

**Until they have answered, every merge waits for their yes.** Only their own answer counts:

- When they are away or leave the question open, record nothing. Your pick is no answer here, and it does not go onto the design page as a choice of yours.
- A yes to a design gate is no answer to this question, whatever the page says.
- A small job does not ask it. Ask for that merge alone, as `small-work.md` says.

## The question

Say in it what each answer means for their time. On a question page the options stand in these words, because what Done sends is read as typed:

```
- 1 | question | Who reviews the code of this project?
  context: To review is to read new code before it counts. A merge brings it onto the main branch, the version that counts. Checks are tests that run by themselves, and green means that all of them passed. The design and the final result come to you in any case.
  options: The whole code reviewed by me before a merge | A named part reviewed by me before a merge, the rest by agents | The whole code reviewed by agents, the merge by the session on green checks [advised]
  advice: Agents review all of it.
  reason: The tool is small, nothing in it touches money, and you said that you will not read code.
```

When a merge puts the product live by itself, the option of the third answer says so in its own words, because the standing yes covers a deploy only when the picked text names it: `The whole code reviewed by agents, the merge by the session on green checks, the deploy that follows it too`.

Mark the pick that fits this project and give the reason from it: what a mistake costs here, and how much code the human wants to read.

After "a named part" ask at once which paths, in the next version of the page or in the chat, or on the same page where the tree is known. Propose a set from the real tree of this project, or for a new one from the tree you propose, each path with its reason, as one option beside others:

```
yours     src/rules/          the rules for late fees
          src/pay/            money
          migrations/         the shape of the kept data
          api/openapi.yaml    what others build on
          tests/promises/     the tests that prove what you approved
agents    src/generated/      written by a tool
          src/wiring/         plumbing with no rule in it
```

Name the paths in the text of the option itself, because the answer carries that text and never the block below it: `The paths src/rules + src/pay + migrations + api/openapi.yaml + tests/promises for me, the rest for agents`.

## Record it

1. Write the rule into the project's instruction file, or another rule file, with the paths and the commands below when there are paths.
2. Ask the judge in the same turn with the words they sent: `bf verdict ask --rule <path> --quote "<their answer>"`. For named paths quote the message that names them. It is their answer, so do not ask them to say it again.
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
