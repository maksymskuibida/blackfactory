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
3. writes the fixture, the form with the first intent already moved into its folder, through
   `write_to` of `crates/bf/tests/support/large_fixture.rs`, run as one ignored test with
   `BF_FIXTURE_OUT`;
4. runs `bf status`, `bf next`, `bf brief`, `bf progress`, every hook and the guard, each on its own
   copy of the fixture, cold (first run) and warm (second run), with `BF_TEST_LOAD_STATS`;
5. prints one table of counts per command and removes the temporary folder.

Nothing runs in a live workspace: every command has its own state folder and an empty account home
under the temporary folder. The fixture has no run and no units, so `bf brief` refuses; the counts
of its refusal are the ones printed.

A new base commit needs its own `counters-<commit>.patch`: the diff of the `crates/bf/src` files of
the counters change against that commit.

Each table starts with the first line of the command's answer, so a command that refused shows
why. Where `bf` refuses the fixture's intent name (`first` is a reserved name of the default
space in the engines of 9d9d763 and 60515a6), the counts are those of the refusal.

Known limits, until the fixture and the engines agree on an intent name:

- `bf brief` needs a unit of a started run, and the fixture has none, so it always refuses.
- Every hook and the guard get a payload with a session id that is tied to no intent. Tying a
  session needs an intent name the engine accepts, and `first` is reserved, so a hook can only
  measure its early exit until the name is freed or the fixture names its intent otherwise.
