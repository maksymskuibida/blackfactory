# The security pass

Read it when you record a pass or when a pass finds something. The engine only reminds of a pass and refuses nothing for want of one. An open finding that came after the page of the final gate was opened holds the human's yes back until it is mended or set aside.

## When and who

- Each finished intent (a new project, an added feature or a change) should get at least one security pass, on its latest content.
- A repository whose files are the ones from the start of the intent needs no pass, and each repository is judged for itself.
- For a small change do it yourself: a short look at the difference and one command are enough.
- For more, have an agent or a cold auditor look (`audit-security`).
- For a big project or feature, a security look at design time (`threat-model`) can be useful and is not required.

## Recording it

- Record a pass with nothing open with `bf check security clean --saw "<one line on what was looked at>"`.
- When somebody else looked, add `--did agent` or `--did session`.
- The pass stands on the files of the checkout it was recorded in, so for work in a worktree run it there or give `--dir NAME=PATH`.
- Strongly recommended: after a later edit, look and record again, and leave a pass on older content only when recording on the latest content is a problem.

## Open findings

- Record each finding that is still open with its own `bf check security open --saw "<what was found>"`, which gives it an id such as `S-3fa29c`.
- Say in `--saw` what was found, so that the fix has something to work from.
- Fix an open finding, which is the default: fix it yourself or with a job for a worker, then record a new pass on the new content.
- You may also ask the human how to go on.
- You may also set it aside for later with `bf check security aside S-3fa29c --why "<why>"`, adding `--quote "<their words>"` when they said so.
- Suggest setting aside to the human before you do it.
- Never set a critical finding aside.
- When one finding is fixed, also one that was set aside, mark it with `bf check security fixed S-3fa29c --why "<what fixed it>"`, which takes the place of no new pass on the new content.
- Only you, the main session, set one aside or mark one as fixed: an agent, a session under another or a machine without the key reports it to you instead. One exception: a session under another sets one aside on words that the human typed there, with `--quote`.
- With `--quote`, quote the words that answer this finding. Record the finding first, then ask with its id: the engine refuses words that are older, or that neither name the finding nor answer a question about it.
- Ask "May S-3fa29c wait?", so that a yes lets it wait. A bare no such as "No." does not, and a bare yes to "Shall I fix it now?" is the order to fix it.
- The page of the final gate keeps naming a finding that was set aside for later until you mark it as fixed, and `bf decision list` keeps both decisions.
- A `clean` pass closes every open finding of the repositories that it covers, so record one only when each of them is fixed or set aside.

## Where it shows

- The page of the final gate says how the pass stands.
- `bf gate open`, `bf status` and `bf next` remind of it.
- An open finding is named in `bf next` and `bf status` from the moment it is recorded.
