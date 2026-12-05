# A session outside any intent

The rules, templates and documents of a space change only in a session that the human's own words moved to the space and to no intent (`bf space use <space> --quote "<words>"`), and that carries no conductor mark. A new session starts tied to nothing, so no agent opens such a session by itself. This is the one way to change a space's files.

## In that session

1. Say the first lines of `chat-lines.md`: the space, and that no intent is chosen.
2. Change the files only through the edit copy of the engine (`bf space edit` and its subcommands), never by writing the files in force.
3. Show the whole difference as `bf space edit diff` printed it.
4. Ask for the human's own words, naming the space and the change.
5. Accept the change with `bf space edit accept --quote "<words>"`, or drop it, as a call of this same session and never from a script, so the engine finds the guard's pass.
6. Plain work there, such as reading and answering, needs no command of the engine.

## When a refusal comes

- `cli.refusal.space_edit.no_space`: the session is tied to nothing. Ask for words that name the space with the word space beside it and move there first.
- A refusal because the session moved since the human's last message: show it with its four parts and ask again for words that hold the space's name.
- A session with the conductor mark is refused for good: say so and open a new session as `spaces-intents.md` says.
