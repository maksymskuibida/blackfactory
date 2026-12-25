# Journey scripts for the light flow

Six scripts (`j1` to `j6`) walk six journeys on a scratch project and check what the engine does at each step.
Five more look at one area each: `tool-hooks.sh` (the hook table), `human-word.sh` (where the human's word may come
from and what it answers), `ordinary-commands.sh` (the guard refuses none of them), `old-run.sh` (a run of the old flow meets this engine) and `other-machine.sh` (a clone
without the key). `old-run.sh` needs an engine of the old flow: `LV_OLD_BF` names the binary and `LV_OLD_HARNESS` its
`harness/claude` folder. Without them it does nothing and says so.

```
BF=/path/to/bf ./run-all.sh        # the fixture's tests, then every script, then the totals
BF=/path/to/bf ./j2-away.sh        # one journey
./run-all.sh --flags               # every spelling that is a guess, with file and line
```

- `fixture/` is the program every journey designs, builds and verifies: a small unit converter with its own tests.
- `lib.sh` makes the scratch project (git, fixture, the harness installer, `bf init`) and holds the helpers. Every engine call goes through `bfx`, `as_agent`, `as_other_session` or `as_verifier`; every guessed flag sits next to a `# FLAG:` comment.
- The human is a hook payload, never a flag: `human_says` and `human_picks` send what Claude Code's hooks send, through the hook command that the installed settings name. Other sessions and agents are the same payload with another id, sent first to the tool hook so the engine learns who speaks.
- Everything is written under `VERIFY_SCRATCH`. `transcript.txt` there records each command, its exit code and the first 40 lines of its output.
- The last line of every script is `PASS n / FAIL m`; the exit code is non-zero when `m` is not 0.
- Run the scripts from inside a Claude Code session, so the engine finds the main session by itself. Elsewhere set `VERIFY_MAIN_SESSION` to an id; the engine may refuse it while other sessions are live.
