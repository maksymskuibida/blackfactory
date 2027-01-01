# The verification of record

One command runs every script of this folder's parent against one engine and keeps everything it saw.

```
CARGO_TARGET_DIR=../plain cargo build -p bf --bin bf     # the engine under test, in a folder that no test run uses
BF=$PWD/../plain/debug/bf \
  tools/light-verify/record/run.sh /path/to/a/new/folder
```

- `run.sh` runs the parts, prints one line for each and writes `summary.txt`. The output of a part is `<part>.txt`, its transcripts lie in the folder of its name.
- The scripts of the pages need node with Playwright. Without it the run is not green, because no page was opened. `VERIFY_BROWSER=/path/to/chrome` opens the pages in a browser that is installed already (`browser.js`). There a frame of its own process is given only to a script that asks for it, as `example.js` does.
- The job `verify-record` of `.github/workflows/ci.yml` runs it on the release engine.
- `page.sh` takes a design with code, a picture and options through a gate, builds its page and reads it in a browser (`page.js`).
- `article.sh` builds two versions of an article with the kit and uses them in a browser as a reader would (`article.js`), with a stand-in for the page's database and without one.
- `unread.sh` builds articles and gate pages and looks in a browser, on a phone and wide, at what leaves the page once it is read, what never does and how it comes back (`unread.js`).
- `compare.sh` builds the article that a yes was given on and the next ones, and reads in a browser what the kit marks since that yes and what each point says of itself (`compare.js`). It also opens the page of a finished work and looks at the one fold of its edits and at the link to the design.
- `versions.sh` builds articles in several versions (`versions.py`) and reads in a browser which word has the colour of which version, what the legend switches, what each point says and the contrast of each colour (`versions.js`). It writes the page data itself.
- `versions-engine.sh` takes four versions of a design through a real gate, the second approved, and reads in a browser that nothing that came after the yes stands as approved.
- `answers.sh` puts the same questions on a question page and in an article and answers both in a browser (`answers.js`), with stand-ins for the database and for sending.
- `example.sh` opens an article that takes answers, and one with the buttons of its gate, and both show examples to try (`example.js`): an honest one, and one that tries to press, send, store, load and lead the page away. It also shows that a pointer or a finger that only passes over an example does not open it, and that a press in one example does not open the other. That part needs full Chromium, and says so when it has only the small shell.
- `press.sh` builds an article with the buttons of its gate and the report of a reader and presses them in a browser (`press.js`), with notes that go along with a no, also more than one message holds, and a stand-in for sending.
- `lines.sh` builds pages from data that tries to add a line of its own to what a page sends, and sends from each in a browser (`lines.js`).
- `texts.sh` looks for the sentences that live only in the installed instructions. It shows that they are there, not that a session acts on them.

What it cannot show: a session of the harness with its real hooks and macOS.
