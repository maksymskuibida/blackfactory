# The verification of record

One command runs every script of this folder's parent against one engine and keeps everything it saw.

```
git worktree add --detach ../old main            # an engine of the old flow, for the journey of an old run
(cd ../old && cargo build --bin bf)
CARGO_TARGET_DIR=../plain cargo build -p bf --bin bf     # the engine under test, in a folder that no test run uses
BF=$PWD/../plain/debug/bf LV_OLD_BF=$PWD/../old/target/debug/bf LV_OLD_HARNESS=$PWD/../old/harness/claude \
  tools/light-verify/record/run.sh /path/to/a/new/folder
```

- `run.sh` runs the parts, prints one line for each and writes `summary.txt`. The output of a part is `<part>.txt`, its transcripts lie in the folder of its name.
- `page.sh` takes a design with code, a picture and options through a gate, builds its page and reads it in a browser (`page.js`).
- `texts.sh` looks for the sentences that live only in the installed instructions. It shows that they are there, not that a session acts on them.

What it cannot show: a session of the harness with its real hooks, macOS, and the move of a large run.
