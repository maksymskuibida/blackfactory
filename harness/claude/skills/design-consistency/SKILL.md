---
name: design-consistency
description: A script that finds records of one design that disagree with each other (broken links, missing dependencies, cycles, long titles, stale quotes), and how to read what it reports. Load it when you want it, after you edit records or before you review them; nothing here is a rule you must follow.
---

# Design consistency

Records go out of step after an edit: a link names an ID that is gone, a component lists no dependencies, two units wait on each other, a title grows past its limit, a record still quotes the old title of another. The script finds these in one pass, so you do not hunt for them by eye.

## When to run it

- After an edit of a record, before you edit the next one.
- Before you report your work, and fix what it names first.
- As a design reviewer, run it before you read anything else and read its lines to know what is already reported; file none of them.

## How to run it

The script reads the records as JSON on standard input, or from a file with `--in <file>`: an object whose `items` is a list of records (each with `id`, `kind`, `title` and its other fields), or the plain list.

```
python3 .claude/skills/design-consistency/scripts/consistency.py --in records.json
```

The records of the one flow are text (`- ID | kind | One sentence.`), so write them out as JSON first, with a few lines of your own. When you cannot, the table below still works as a checklist to read by eye.

`--repo <checkout>` adds the two checks that read the last commit with `git show`. They need `space` and `intent` in the JSON and the records kept as `.toml` files in the folder layout of the earlier flow, so leave `--repo` off otherwise and search for old titles and removed IDs by hand. The script only reads: it writes no file, makes no network call and opens no window. It uses the system `python3` and nothing else.

## How to read the output

One line per fault, and nothing at all when the records agree. It exits with 0 when it has read the records, whatever it reports, and with 2 when it cannot read them.

| First word | What it says | What you do |
|---|---|---|
| `missing-link` | A record links, delivers, depends on, proves, follows (`after`), checks, or names a unit or handoff end by an ID that does not exist. | Correct the ID or add the record. |
| `no-depends` | A component states no `depends_on`. | State it, with an empty list when the component uses no other. |
| `cycle` | Components, or units, depend on each other in a ring, shown as `A -> B -> A`. | Break the ring: move the shared part into a third record or drop one dependency. |
| `long-title` | A title is longer than `TITLE_MAX`, 140 characters. | Shorten the title and keep the detail in the text. |
| `old-title` | Any prose field of a record (text, acceptance, options, mitigations and the like) still quotes the title another record had at the last commit. | Change the quote to the new title. |
| `gone-id` | Any prose field of a record (text, acceptance, options, mitigations and the like) names an ID that was in the last commit and is gone now. | Remove the mention or point it at the record that replaced it. |

A `long-title` line on a record you did not write is not yours to fix. A finding's title is set by its author.

## Before you change a record that others name

Search every kind of record for its ID, its number, its old title and the words of the thing, not only the kind you expect. Keep one change small enough to read, and never leave a record half changed.

## After the fixes

Run it again. Report only when it prints nothing for the records you touched, or say which lines you left and why. A line you left is a call you state in your report, not one you hide.
