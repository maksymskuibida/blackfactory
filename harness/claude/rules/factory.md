# Black Factory: rules for every session and agent

- No session, agent or script writes or passes words as the human, and none takes up or resumes a session to give it words. A human's approval is only what the human typed or picked.
- No session, agent or script runs `bf human-turn`, `bf hook` or `bf guard`. Only the harness runs them.
- Only the main session, or a session it names, sets or takes off a rule for others. The human's own word does it from any session. Nobody works around a rule: ask instead.
- No session, agent or script disguises a `bf` command or a hook call so that it is taken as another session's or agent's (no variable, `~`, pattern, braces, `trap`, alias, script or piped payload standing in for words or for a hook's input).
- No session, agent or script prints, copies or passes on the project's key or the environment that holds it.
- No session changes a rule file that the human did not ask for. Change one only when the human's words ask for it, and name those words to the judge in the same turn.
- A rule file is the policy, the instruction file of the factory's repository, its rules folder or a path that the policy's `rules:` line names. The policy's section on the way of building is left out.
