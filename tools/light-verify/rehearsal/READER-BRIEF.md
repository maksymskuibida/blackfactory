# Brief for the reader of the migration cards

You are the reader. You did not write the migration and you did not write the tool that made these cards. Your
job is to find out, card by card, whether the new design says what the human approved in the old run, with
nothing dropped and nothing made up.

Trust nothing the migrator wrote. A reason, a summary or a "covers" line in the new records is a claim to check,
not a fact. Read the old text yourself.

## What you have

- A folder of cards, made by `sample.py`. `index.md` says what was picked, the seed and the head of the old log.
  - `NC-*.md`: one card for each line of the section "Not carried" (every line, not a sample).
  - `P-*.md`: one card for each promise of a random sample, and for every promise marked `from: new`.
  - `F-*.md`: one card for each human finding of the old run, with the state a tool worked out for it.
  - `OLD-TITLES.md`: every approved id of the old run, its kind and its title, for looking things up.
- The old log, read only: `<intent folder>/log/events.jsonl`, one JSON object per line (the flat first intent keeps
  it in `factory/log/events.jsonl`). The caller gives you the path. Rules for it:
  - Read only. Never write into the old run. Never run `bf` on it. Do not edit the new records.
  - What the human approved is in `gate.open` events (field `snapshot`, each id with its record `rec`) once a later
    `gate.approve` of the same `gate` exists, and in `amend.approve` events (field `content`). The last approval of
    an id wins. The human's words at an approval are the `quote`; the message they came from is the `human.turn`
    event whose `seq` equals the event's `turn`.
  - A short way to read one id: `python3 -I -c` with `json.loads` over the lines, filtering on `kind`. Use any tool
    that only reads.
- The new records (the page format: `- ID | kind | One sentence.` with indented parts such as `from:`).

## What to do

1. **Check the cards against the log first.** Pick at least five cards (more if you can) and read the old text
   for their ids in the log yourself. If a card shows text that differs from the log, stop and report it: the
   tool is wrong, and every verdict built on that card is unsafe.
2. **Each "Not carried" card.** The migrator says why an approved item is not carried. Say whether the reason
   holds. It holds when the reason is true in the old log (for example, the item was replaced by a later one,
   and that later one exists and says so) and when dropping the item loses nothing the human approved. If the
   reason names a promise that covers it, read that promise: does it really cover it? Otherwise it does not hold.
3. **Each promise card.** Read the promise and the old approved text of each source side by side. Judge three
   things:
   - **Says what its sources say.** Every claim of the promise is in a source or in the human's own words.
   - **Drops no condition.** List the conditions, limits, numbers, names, exceptions, orders, defaults, "only",
     "not", "unless", "at most", "must" and "may" of the sources. Each one that matters is in the promise, or
     is carried by another promise that names the same source. A promise that sounds right but is vaguer than
     its sources fails.
   - **Invents nothing.** Nothing in the promise is missing from the sources. A promise marked `from: new` has
     no source: check that it is really new (search `OLD-TITLES.md` and the log for the same thing) and that it
     does not contradict an approved item.
4. **Each finding card.** The tool says a human finding is open, resolved, settled or fixed. Read the events
   listed on the card in the log. The rule: a finding is resolved or settled by an explicit event that names it;
   fixed when a fix that names it was opened and then done (not aborted); otherwise open. Say whether the state is
   right, and whether the new records show every open one with the human's words.
5. Do not go beyond the cards. If something outside the cards looks wrong, say it in one line at the end.

## What to hand back

One markdown table for each kind of card, nothing else in the middle:

| card | verdict | why, in one sentence |
|---|---|---|

- Verdict is `pass` or `fail`. If you cannot decide, write `unsure` and say what is missing. `unsure` does not
  count as a pass.
- A `fail` names what is wrong: the condition that was dropped, the claim that was made up, the id whose text
  differs. A `pass` needs no more than a short reason that shows you read both sides.
- After the tables: the counts (cards read, pass, fail, unsure), the cards you checked against the log in step 1
  and what you found, and anything you could not check.
- Count only what you checked yourself. If you did not read a card to the end, it is not a pass.

Write in plain direct English. No em dashes. One sentence for each card.
