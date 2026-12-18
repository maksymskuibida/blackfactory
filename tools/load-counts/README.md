# Load counts

Counts how many loads, replays, scans, parses and content hashes each engine command does on the
large fixture (the size of a real 28 MB first intent), so every step of the speed work has a before
and an after.

```sh
tools/load-counts/run.sh --base 9d9d763    # main at that commit, with only the load counters added
tools/load-counts/run.sh --base 60515a6
tools/load-counts/run.sh --here            # the content of this working copy, no patch
tools/load-counts/run.sh --dry-run --base 9d9d763   # print the steps and the temporary paths only
```

Each run:

1. makes a `git clone --local` of this repository under a temporary folder (`--base` only),
   checks out the commit and applies `counters-<commit>.patch`, the load counters alone;
2. builds `bf` with the `test_seam` feature;
3. writes the fixture, the form `large` (the first intent's content as an ordinary intent named
   `large`, a name every engine accepts, with a run, unit U-1 started and the human-absent flag on),
   through `write_to(dir, Form::Large)` of `crates/bf/tests/support/large_fixture.rs`, run as one
   ignored test with `BF_FIXTURE_OUT`;
4. prepares, not counted, one copy: the session `load-counts-1` is tied to `large` with the engine's
   own commands (the prompt hook with the words "Use the intent large.", then
   `bf intent use large --quote "Use the intent large."` with `BF_SESSION` set);
5. prepares, not counted, a second copy with the flag released: an ordinary turn ("Go on.") marks the
   session returning, then a turn with the release words of the engine's strings
   (`absent.release_word`); the tool checks by the replayed state (`bf status` shows
   no human-absent line) that the flag is off, and fails naming the step if it is not;
6. runs each command below on its own fresh copy of the prepared copy, cold (first run) and warm
   (second run), with `BF_TEST_LOAD_STATS`, so no command's writes reach another's counts;
7. prints one table of counts per command, with its exit code and the first line of its answer, and
   removes the temporary folder.

Nothing runs in a live workspace: every command has its own state folder and an empty account home
under the temporary folder.

## The answer expected of each command

The tool fails, naming the command, when an answer is not the one in this table, so a receipt never
holds the counts of a refusal or of an early return. A refusal is exit 2, or a first line that
starts `refused:`.

| Command | Expected |
|---|---|
| `bf status`, `bf next`, `bf progress` | exit 0, a first line that is not a refusal |
| `bf brief U-1 --role builder` | exit 0, the first line names the brief file it wrote, and the file exists |
| `bf guard`, one Bash call of `bf status` | exit 0, no deny in the answer |
| `bf human-turn`, "Go on." | exit 0, one more `human.turn` event in the intent's log |
| `bf hook start` | here: an answer with the human-absent line as added context; at a base commit: the named early return |
| `bf hook permission` | here: an answer that denies, with the words of `hooks.permission.denied`; at a base commit: the early return |
| `bf hook elicitation` | here: an answer (the empty decline); at a base commit: the early return |
| `bf hook idle` | exit 0, no answer; here one more journal line and a counter above zero; at a base commit none of these |
| `bf hook ask-answer`, an ordinary question | exit 0, no answer; here a counter above zero; at a base commit every counter zero |
| `bf hook stop` | here: cold a turn back naming a step of `bf next`, warm exit 0 and no answer; at a base commit: the early return |
| `bf guard`, flag released | exit 0, no deny |
| `bf human-turn`, flag released | exit 0, one more `human.turn` event, the flag still off |

Each hook gets its own payload: its own `hook_event_name`, the session id, a transcript path under the
copy, and what its branch reads.

A new base commit needs its own `counters-<commit>.patch`: the diff of the `crates/bf/src` files of
the counters change against that commit.


## The six hook events at a base commit and on the content in hand

`cmd_hook` (`crates/bf/src/cli/hook.rs`) opens the project with `Project::discover`, which has no
intent in hand on a workspace with no flat first intent. So at a base commit (9d9d763, 60515a6) the
hook events `start`, `permission`, `elicitation`, `idle`, `ask-answer` and `stop` end at once on the
form `large`, before any load, even with the session tied and the flag on. The baseline keeps that as
their answer, and the tool expects it and names it in each of their rows:

    branch: early return: no intent in hand (cmd_hook, Project::discover)

At a base commit the tool fails, naming the hook, unless the hook gives exit 0, no answer, every
counter at zero, no new event in the intent's log and no new journal line.

On the content in hand (`--here`) the hooks open the session's tied intent (unit U-274). The tool then
expects the answer of real work named in the table, with a counter above zero, and an early return
(every counter zero and no answer) fails naming the hook. So `--here` counts are taken only after
U-274 has landed: the first at the close of checkpoint K-22.

Comparing a step's after with its before:

    tools/load-counts/run.sh --compare before.txt after.txt

prints each command's counters before, after and the change. A hook row whose before is the named early
return and whose after is real work prints `branch changed: early return before, real work after` and no
gain, since the two are not like for like. Every later comparison is of real work with real work. The
stop hook answered from the cache (D-211 step 4) has a before and an after of real work on the form
`large`; R-116 acceptance 2 (check X-406 of U-258) and the budget test (C-62) prove its gain too.

`LOAD_COUNTS_KEEP=1` keeps the temporary folder, for debugging a failure.

## Counters with no counting site yet

`file_fact_walks` is counted: once per look of the workspace's files in force
(`spacefiles::look_inner`), at the bases through the patches and on the content in hand through the
engine. Three counters have no counting site at 9d9d763, at 60515a6 or at the close of K-22, so their
zero is no measurement and is not to be read as one:

- `stat_walks`: the stat walk of the record and receipt folders comes with the state cache of U-210
  (K-23), which counts one per walk.
- `log_bytes_closed` (in both places, the intent's log and the workspace log): the read of closed log
  parts comes with U-207 (K-23), whose reads count through C-47.
- `hold_events_parsed` (and its `_max`): the marked lock holds come with U-208 (K-23), which records the
  events parsed inside each hold. `hold_begin` and `hold_end` are called only by the counters' own test
  until then.

A `--base` run prints one line under its tables that names them.

## The answers of one real run at 9d9d763

`tools/load-counts/run.sh --base 9d9d763`, exit 0. Each row is cold and warm; the exit code is 0 in
both. The first line of the answer is the same cold and warm in every row. An empty answer is shown
as `(empty)`.

| Command | Exit | First line of the answer |
|---|---|---|
| `bf status` | 0 | `space: default  intent: large` |
| `bf next` | 0 | `space: default  intent: large` |
| `bf brief U-1 --role builder` | 0 | the path `<copy>/workspace/.bf/intents/default/large/briefs/U-1-builder.md` |
| `bf progress` | 0 | `default/large · ▶ U-1 building` |
| `bf guard`, Bash call of `bf status` | 0 | `{}` (an allow) |
| `bf human-turn`, "Go on." | 0 | `{` (the first line of a JSON answer; one more `human.turn` event) |
| `bf hook start` | 0 | (empty), early return |
| `bf hook permission` | 0 | (empty), early return |
| `bf hook elicitation` | 0 | (empty), early return |
| `bf hook idle` | 0 | (empty), early return |
| `bf hook ask-answer` | 0 | (empty), early return |
| `bf hook stop` | 0 | (empty), early return |
| `bf guard`, flag released | 0 | `{}` (an allow) |
| `bf human-turn`, flag released | 0 | (empty); one more `human.turn` event, flag still off |
