# Comparing two engines

A change that moves code must change nothing that the engine does. These seven scripts run the engine of before and the
engine of after on the same things and name the first place where they differ.

```bash
tools/compare/build.sh COMMIT /tmp/old       # the engine of a branch or a commit
tools/compare/build.sh . /tmp/new            # the working copy as it is
tools/compare/a_same_log.py /tmp/old /tmp/new
```

| Script | What must be equal |
|---|---|
| `a_same_log.py` | Every log, head, quick copy and transcript of the journeys and refusals of `tools/light-verify` and of `more-commands.sh`, what each call did to the disk, and what each engine reads in the projects of the other |
| `b_same_guard.py` | The answer of the guard to 50,000 lines, and the passes it files, byte for byte |
| `c_same_standing.py` | The folded state and the standing of generated logs, whole and damaged |
| `d_same_sync.py` | What a sync says and leaves when machines parted, a log is cut or a seal is foreign, and what the next sync makes of one that was killed at any step |
| `e_same_message.py` | Which message of the human a decision takes, which log a message goes to, and every refusal |
| `f_same_paths.py` | What some ten thousand paths are: a file of the factory and of which kind, a rule file, a space, a job, a word of a command. And which flow wrote a log |
| `g_same_shell.py` | Every command, word, redirect, text and subshell that the reader of shell lines finds in 60,000 lines |

- Each prints `EQUAL` or `DIFFERENT` with what it compared, and ends with 1 for a difference. A run that compared too little ends with a difference too.
- Both engines run at the same place, one after the other, with the same clock. What is random (tokens, ids, seals over them) gets a number in the order in which it appears, so two runs are equal when the same things stand in the same places.
- `a_same_log.py` takes about three minutes on four processors, each of the others about one, and `f_same_paths.py` and `g_same_shell.py` a few seconds. `d_same_sync.py` kills a sync at 12 steps of a case, and with `--kills 0` at every step that changes something, which takes longer.
- `--seed N` makes other cases, `--work FOLDER` keeps what was made, and `--help` lists the rest.
- `b_same_guard.py` also asks on purpose what chance seldom makes: links, `~NAME`, `$HOME`, `git -C`, the classes `[!x]` and `[^x]`, the word patterns of the hook table, and other letter case. A run in which a kind is hardly ever refused, or hardly ever let through, ends with a difference.
- `b_same_guard.py --lets-go FILE` is for a step that takes a rule out of the guard. FILE names each form that goes and a part of the refusal that goes with it. A call may then go from refused to allowed only when it was refused for that reason, when the old guard allows the rest of it, and when the old guard lets `cat` read what the form took out, so that no key goes along. Every other difference fails, and so does a form that let nothing go. A few calls of each form are printed for the reader.
- `more-commands.sh` also sets a main branch back and lets the human take a cut log, so a lock that is not taken there, or a note of the main branch that goes back, shows.
- `c_same_standing.py --logs FOLDER` also reads the projects that `a_same_log.py --work FOLDER` left.
- `build.sh` also builds `crates/bf/examples/compare_probe.rs`, which prints what the engine itself does not. An engine from before it gets a copy. Where an old engine lacks what the program uses, the build says so.
- What a call did to the disk is compared in order, with the locks it took and let go and the files it synced, in `a`, `d` and `e`.
- Linux with a C compiler, git and Python 3.11 are needed. `killpoint.c` sets the clock of git and ends a sync at a chosen step.

**Not compared:**

- What two calls of the engine at the same moment do to each other. That each takes and lets go of the same locks at the same places is compared.
- A loss of power. A killed sync leaves what it wrote. That the same files are synced to the disk is compared.
- The order of a list of seals or ids that the engine keeps sorted, because the order is as random as they are.
- `scan secrets` beyond its refusal without the tool, and of the runs of the earlier flow: asking for a reading (`oldrun ask`), a verdict on one (`oldrun read`) and a move that ends well (`oldrun done`). `oldrun clear` runs, but with no reading to clear. `old-run.sh` runs the first three when `LV_OLD_BF` names an engine of the earlier flow and `LV_OLD_HARNESS` its harness, and `a_same_log.py` passes neither on.
- The texts inside the program file, which one script lists. Its own checks of them count: they stand in its transcript.
- How long anything takes, numbers of processes, the length of a log as a quick copy notes it, the caches of the state folder beyond that they are there, macOS, and a release build outside `a_same_log.py`.
