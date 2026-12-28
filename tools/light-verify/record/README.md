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
- `article.sh` builds two versions of an article with the kit and uses them in a browser as a reader would (`article.js`), with a stand-in for the page's database and without one.
- `unread.sh` builds articles and gate pages and looks in a browser, on a phone and wide, at what leaves the page once it is read, what never does and how it comes back (`unread.js`).
- `compare.sh` builds the article that a yes was given on and the next ones, and reads in a browser what the kit marks since that yes and since the last look (`compare.js`).
- `answers.sh` puts the same questions on a question page and in an article and answers both in a browser (`answers.js`), with stand-ins for the database and for sending.
- `example.sh` opens an article that takes answers, and one with the buttons of its gate, and both show examples to try (`example.js`): an honest one, and one that tries to press, send, store, load and lead the page away.
- `press.sh` builds an article with the buttons of its gate and the report of a reader and presses them in a browser (`press.js`), with notes that go along with a no, also more than one message holds, and a stand-in for sending.
- `lines.sh` builds pages from data that tries to add a line of its own to what a page sends, and sends from each in a browser (`lines.js`).
- `texts.sh` looks for the sentences that live only in the installed instructions. It shows that they are there, not that a session acts on them.

What it cannot show: a session of the harness with its real hooks, macOS, and the move of a large run.
