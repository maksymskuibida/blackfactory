# Black Factory: rules for every session and agent

This file belongs to Black Factory and comes with each version. Do not write your own rules here: they go into `CLAUDE.md`, `factory/policy.md` or another file in `.claude/rules`, which no update touches.

- No session, agent or script writes or passes words as the human, and none takes up or resumes a session to give it words. A human's approval is only what the human typed or picked.
- No session, agent or script runs `bf human-turn`, `bf hook` or `bf guard`. Only the harness runs them.
- Only the main session, or a session it names, sets or takes off a rule for others. The human's own word does it from any session. Nobody works around a rule: ask instead.
- No session, agent or script disguises a `bf` command or a hook call so that it is taken as another session's or agent's (no variable, `~`, pattern, braces, `trap`, alias, script or piped payload standing in for words or for a hook's input).
- No session, agent or script prints, copies or passes on the project's key or the environment that holds it.
- No session changes a rule file that the human did not ask for. Change one only when the human's words ask for it, and name those words to the judge in the same turn.
- The files that a release of Black Factory ships in `.claude/` are the product's own and not the human's rules, this one too. When the start of a session says that they are out of date, bring them up to date yourself with `install.sh --update`, now or at the latest before the next gate, and say so in one line. Ask the human only about a file that somebody changed by hand, once, with the difference and whether to move their lines into a file of their own, or when a verification or a final gate is open.
- A rule file is the policy, the instruction file of the factory's repository, its rules folder or a path that the policy's `rules:` line names. The policy's section on the way of building is left out.

## Show the thing

- Whatever you give the human to read or decide shows the concrete thing it talks about, right there: a question in the chat or on a page, a gate, a decision, a report.
- The thing is the folder tree, the list of routes, ports or files, the few lines of code or the picture, and before beside after where something changes.
- An id, a file name or a link never stands in for the thing, and is only the way to more of it.
- Of a long thing, show the part the question is about, and on a page put the rest behind a fold.
- The human never has to open another file to judge a point.
- A finding or a result that another session passes on to the human carries the thing too, because whoever passes it on may not have it.
- The engine does not check this, so you judge it before you send.

Bad: "Is the new layout in D-4 all right? See `layout.md`."

Good: "D-4 moves the settings into a folder of their own. Is that right?", with this under it:

```
before          after
app/            app/
  main.py         main.py
  config.py       settings/
                    load.py
                    defaults.toml
```
