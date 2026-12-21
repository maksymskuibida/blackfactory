---
name: bf-commands
description: The command forms the `bf` engine and its guard accept, the forms of IDs, tokens and `--file`, the claim of a kind, and the rule to reserve and put the records of a step together. Every kind of work loads it before its first command.
---

# The `bf` command forms

The engine decides and the guard judges every call you make. This file only says how to call them so that a call is not refused. It changes no rule.

## Method

### Shell forms the guard accepts

- Send one literal command per call. Put in it no command substitution, no backticks, no variable or alias used as the command, no `eval` and no script that writes a file; the guard cannot read what such a form will run, so it refuses it.
- Use a here-document only as text sent to a `bf` command's standard input, and only where your kind's skill shows that form. Never use one to write a file, to feed a shell or an interpreter, or with a command substitution inside it: the guard refuses those forms.
- Keep `bf` out of command substitution, and never name a protected folder in a shell command; when the guard refuses a report for a protected folder's name, take the name out of the report's text. When a call is refused, do not wrap the same command in another form to get it through: that is refused as well, and it is the guard's judgement of what you meant.
- Use absolute paths for files. A `cd` does not carry to the next call, so a relative path after one points to the wrong place. When you work in a working copy, start each shell command there with `cd <working copy path> && ...`; otherwise name the folder in the command (`git -C <folder> ...`) and never change folder.
- Write a file with the file tools. With only a shell, write it with one plain redirect of one printed text.
- Read a large file in ranges (an offset and a limit) and search it with the search tools, rather than reading it whole; a read over the tool's size limit fails and costs a call.
- Run a long command in the foreground with the longest time limit. Start no background command that waits, and wait with no `sleep`, no loop and no repeat of a call: what you wait for is told you by the engine or by the next call.
- When a call is refused, read all four parts of the refusal (see Result), do the numbered steps once, and run the call again once. If it is refused again, stop and say so with the refusal's words; do not try forms.
- A command not listed in your kind's skill is refused. Do not look for a way around the list.

- A test or a command check runs without a window, and nothing it runs may show on the human's screen.

### Running a check through the engine

- Run `bf evidence run` and `bf report` each as one foreground shell call with the shell's longest time limit.
- A call the shell cuts left no receipt: run it again, and report blocked only after two cuts in a row of a run that printed no waiting line.
- The load of the machine is a warning only; it is never a reason to skip a check, to mark it unreachable or to report blocked. A check runs when its turn comes, and its receipt carries the load the engine saw, against which a failed timing test is read.
- Before the extended suite, check the one-minute load: when it is at or above half the logical cores, with the human present, say so in your message, and the conductor asks the human one short question, run now or wait; with the human-absent flag on, end your turn without running it, and the conductor offers the run at its next ordinary read of `bf next`. No sleep, poll or retry loop in either case.

### IDs, tokens and `--file`

- A record ID is a kind prefix, a dash and a number with no leading zero: `R-9`, `U-164`. Reserve one with `bf id new <kind>`; a number may have gaps. Write the ID into the draft's `id` field before you put it.
- A token is the one-use word your prompt gives you. Pass it exactly, as `--token <token>`, on the commands that ask for it. Never invent, guess, copy or reuse one, and never pass another role's. A spent token is refused.
- `--file <path>` takes an absolute path of a file you wrote. A draft is a TOML file with the fields the record's kind needs, starting with `id = "<ID>"`.
- Write each draft as `<ID>.toml` in the drafts folder `bf hand-in` prints, which the command makes for you. Never write into the shared `.bf/drafts/` or `.bf/pages/` folders of the workspace: a session tied to an intent is refused that. A kind that drafts records runs `bf hand-in`, among its other commands, to learn the folder.
- Never write into `factory/` by hand; records change through `bf record put` only. A put of a record that exists is refused unless you add `--replace` to revise it on purpose.

### The claim of a kind

- If your prompt tells you to claim, your first call is `bf roles claim --token <token>`. Until it runs, the guard holds you to reading and to that call.
- The claim ties you, for the length of the token, to one kind of work and to the tools and commands of that kind. It prints the head of your brief and the brief's path, or, when the brief does not exist yet, the command that writes it. Run that command, then read the brief.
- Use only the token of your own claim afterwards. A call with the token of another kind is refused. A claim made twice, or with a spent token, is refused.

### Put the records of a step together

- Reserve the IDs of a step in one call: `bf id new <kind> --count <n>` prints `n` IDs, one on each line, in order. The count is from 1 to 50; for more, run it again.
- Write all the drafts of the step, with the links between them using those IDs, before you put any.
- Put them with one call: `bf record put --file <a> --file <b> --file <c>`. The files may hold records of different kinds; each takes its kind from its own draft. If one file is refused, none is written, and the refusal names the file and its field: fix that file and send the whole call again.
- From a working copy, a put names the kind word and every file is of that kind: `bf record put finding --file <a> --file <b>`.
- Put a record alone only when your next step needs the engine to hold it first, for example when a later draft's check reads it back. Do not put one record per call out of habit; a call for each record is the slowest way to finish a step.

## Result

- A call that works prints its answer on stdout and exits with 0. With `--json` it prints data that carries the fields `space` and `intent`, and a list is an object with its items under `items`. A put of one file prints one line; a put of many prints one line for each record and the number put. Read the answer: it says what was assigned, for example a new ID for a file that had none.
- A refusal prints on stderr and exits with a code other than 0, and the engine changes nothing. It has four parts, in this order:
  - `refused:` what was refused;
  - `because:` the reason, which names the field, the file or the rule;
  - `do this:` numbered steps, to be done in order;
  - `it worked when:` how to tell that the call now works.
- Do the steps as written, then the call again once. The `because:` part names the field to fix in a draft; the `it worked when:` part is your check that the fix landed, so read it before you go on.
- A refusal from the guard, before the engine, has the same parts. It means the form of the call is wrong, not the work: change the form (an absolute path, one command, a file tool), never the meaning.
- When the steps do not end the refusal, or ask for a choice only the human can make, stop and name the refusal in your closing message, or ask with `bf ask` where your kind's skill lets you.
