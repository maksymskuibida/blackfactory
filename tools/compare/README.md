# Comparing two engines

A change that moves code must change nothing that the engine does. These eleven scripts run the engine of before and the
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
| `h_same_append.py` | What one command that writes lines does to the disk, and in which order, when messages wait, a log is torn or damaged, lines of another machine stand in it or a file cannot be written. And what the next commands make of it when it was killed at any step |
| `i_same_reader.py` | What the commands of a session say and leave on a machine that lacks the key, or lost its state folder, with whole and with damaged logs |
| `j_same_cache.py` | What the commands of a session say and leave when the two engines take turns on the caches of one state folder, and the shape of those caches |
| `k_same_typed.py` | Which messages count as typed by the human, by what the transcripts in no folder, one or several say, while they grow, are replaced and go. And that the new engine opens them less often than it would without what it keeps |

- Each prints `EQUAL` or `DIFFERENT` with what it compared, and ends with 1 for a difference. A run that compared too little ends with a difference too.
- Both engines run at the same place, one after the other, with the same clock. What is random (tokens, ids, seals over them) gets a number in the order in which it appears, so two runs are equal when the same things stand in the same places.
- `a_same_log.py` takes about three minutes on four processors, each of the others about one, and `f_same_paths.py`, `g_same_shell.py` and `j_same_cache.py` a few seconds. `d_same_sync.py` kills a sync at 12 steps of a case, and with `--kills 0` at every step that changes something, which takes longer.
- `h_same_append.py` kills the command at 4 steps of a case and takes about three minutes. With `--kills 0` it kills it at every step that changes something, about 13 minutes.
- `--seed N` makes other cases, `--work FOLDER` keeps what was made, and `--help` lists the rest.
- `b_same_guard.py` also asks on purpose what chance seldom makes: links, `~NAME`, `$HOME`, `git -C`, the classes `[!x]` and `[^x]`, the word patterns of the hook table, and other letter case. A run in which a kind is hardly ever refused, or hardly ever let through, ends with a difference.
- `b_same_guard.py --lets-go FILE` is for a step that takes a rule out of the guard. FILE names each form that goes and a part of the refusal that goes with it. Take a part that only this refusal has: a wide one lets other refusals go unseen. A call may then go from refused to allowed only when it was refused for that reason, when the old guard allows the rest of it, and when the old guard lets `cat` read what the form took out, so that no key goes along. Every other difference fails, and so does a form that let nothing go. A few calls of each form are printed for the reader.
- `--asks-once` is for a step that asks git less often. It ignores only the exact repeat of a question within one call of
  the engine, in both engines alike, and only of the closed list in `fixed_question` of `killpoint.c`: each only reads, and no
  commit and no fetch changes its answer. The person can change their ignore setting at any time, so a repeat of that question
  counts too as soon as a lock, a write, a fetch or a commit stands between the two. The first time counts, and so does every other call. The run prints how many
  steps it ignored of each engine and of which kind. Without it each call that is gone is a difference.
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
