# Roles

Four roles do the work: the implementer, the reviewer, the verifier and the judge. Each role file claims a kind of work first (`bf roles claim --token <token>`), reads the brief, then the skills its brief lists. `bf roles list` names the 17 kinds and their limits; the engine's directive names the kind, its model and its effort.

| Role | Kinds |
|---|---|
| implementer | builder, designer, uiux-designer, fix-designer, knowledge-writer, security-expert, lawyer, rule-proposer |
| reviewer | reviewer, design-reviewer, security-auditor, legal-auditor |
| verifier | verifier, uiux-verifier |
| judge | repair-judge, findings-judge, release-judge |

Each kind has a skill of its own that holds its method, and the brief names it. `bf roles token <unit|design> <kind>` issues the kind's token and `bf brief <unit|design> --role <kind>` writes its brief. A design-stage kind works on the subject `design` and has no working copy: it works in the main checkout. Start a worker on the model its directive names, with the brief path, its working copy, the limits and its token. An advisor has no directive and no token: read its tier in `bf policy` and relay its answer word for word with its model.

**Tokens.** You only pass each token to the agent of its kind. Never settle a check, attach an outcome, file a review or file a report with a token, in any role's name; the one exception is the report you file for a worker under a budget cap, relaying its own result and findings unchanged. The engine cannot tell you from a worker here, so this rule rests on you alone.
