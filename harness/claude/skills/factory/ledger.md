# The ledger and the states

The panel beside the chat shows the human where each session stands. It reads two kinds of text files in the intent's folder, and each file has one writer.

- **The main session** writes `ledger.md`.
- **A session that works on a job** writes `states/NAME`, with the name of its job, while it works. `bf job show NAME` prints the path. When the work is over, the hand-back takes its place.

What the engine knows it shows without you: gates, what waits for the human, what is left to do, the jobs and their hand-backs, the last run of each check, the cleanup list. Write only what it cannot know: what you do now, what comes next, and why something is stuck.

## The smallest useful file

```
# The invoice total is one cent off
now: Running the tests of the invoice page
```

## A fuller one

```
# Seat booking for the reading room
now: Reading the sign-in work before it lands
next: Put the seat map and the sign-in together
progress: 3 of 7

## Build
- Visitors see which seats are free.
  state: running
  who: seat-map
- S-3 | step | A reminder goes out one hour before.
  state: blocked
  since: 11:20
  why: The test mail server refuses every message.

## For you
- How long is a seat held when nobody comes?
  waits: you
  pick: 15 minutes
  link: https://example.org/questions answer on the page

## Done
draw: folded
- The page that lists the rooms.
```

## The words the panel knows

Every one of them is optional. Names, order and number of everything else are yours.

| Word | Where | What the human sees |
|---|---|---|
| `now:` | head | The large line on top |
| `next:` | head | The line below it |
| `progress:` | head, item | A bar for `3 of 7`, `3/7` or `60%` |
| `state:` | head, item | A coloured tag with your own word in it |
| `tone:` | head, item | The colour, when the guess is wrong: `good`, `busy`, `wait`, `bad` or `plain` |
| `who:`, `since:`, `at:` | item | Small print under the sentence |
| `link:` | item | An address, then the name to show for it |
| `waits: you` | item | The item stands on top under "Waits for you", with all its parts and its link |
| `draw: folded` | first line of a section | The section is closed until they press it |

- Any other part, such as `why:`, waits behind "Details", with the id and the kind.
- The colour comes from the most worrying word the panel knows in `state:`. Red: blocked, failed, failing, broken, stuck, error. Amber: waiting, waits, paused, held, late. Blue: running, building, working, started, reviewing, testing, reading. Green: done, finished, passed, merged, landed, approved, fixed, answered, closed. Any other word is grey, and so is a state with "no", "not" or "never" in it.
- A section shows its first 30 items and opens the next ones on a press, and past 300 in one file the human is sent to the file. What waits for them and what is blocked or failed is always shown.
- Nothing is refused. A line with no form the panel knows, or with another word for `draw:` or `tone:`, stands there as you wrote it.

## When to write

- Change `now:` when you turn to something else, and the state of an item in the step in which it changes.
- Write these files with a file tool such as Edit or Write. The engine does not see who wrote a file through the shell: a state written that way brings no reminder, and the panel does not know it as this session's.
- After two turns of work on an unchanged text you hear of it once, at the start of a turn. It holds nothing up.
- A text that says something runs or is blocked, in its head or in an item, is shown as old after an hour, or when its session worked on after it. So say `state: done` or `state: waiting for ...` when that is how it stands.
- A phone draws no panel, and a cloud session not every time. When the human may be reading there, end the last message of your turn with one line of where the work stands: what you do now, and what waits for them with its link.
- Take a time from the clock, or leave it out.
