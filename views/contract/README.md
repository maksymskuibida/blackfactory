# The view contract

`bf view <kind> [id] --json` prints one JSON object. The page template (`views/templates/page.html`) renders any kind of it. The machine-readable form is [`view.schema.json`](view.schema.json); this file says what each field means and what the page does with it.

Version 1 is fixed: fields may be added (marked *optional addition* below), never renamed or removed. Every field except `contract`, `kind`, `id`, `page.title` and `sections` may be absent, and the page must still render.

## Top level

| Field | Meaning |
|---|---|
| `contract` | Always `1`. |
| `kind` | `index`, `gate`, `questions`, `ledger`, `plan`, `run`, `checkpoint` or `coverage`; `workspace`, `space` and `rules` are *optional additions* (D-42) for the three levels of pages: the workspace, one space and the rules of a space; `report` is an *optional addition* for a written report that is not produced by the engine (it renders like any other kind). All kinds use the same layout; the kind decides which blocks the engine puts in. `index` is a list of pages with no filter bar. |
| `id` | Stable id of the page, for example `architecture-r2`. It is the key for everything the page stores, so keep it the same across rebuilds of the same page. |
| `project`, `built_at` | Shown in the footer. |
| `space`, `intent` | *Optional additions (D-42).* The space and the intent the page belongs to. A page of a space leaves out `intent`; a page of the workspace leaves out both. |
| `page` | The header card: see below. |
| `sections` | Cards in reading order. Each holds optional `blocks` above its `rows`. |
| `records` | Raw records, drawn once in one collapsed block at the end. Nothing else repeats them. |
| `questions` | Question cards, drawn after the sections. |
| `answer` | `prompt` is the sentence in the strip at the end. `how` is where the decision is given; today always `chat`. |

## `page`

`crumbs` (the last one is the current page), `crumb_hrefs` (*optional addition*, a link per crumb), `status` (`text` and a `tone` of `wait` amber, `ok` green or `info` blue), `title`, `lede` (one sentence), `facts` (tiles with `label`, `value`, `sub`), `round`, and two *optional additions* (D-42): `context`, the strip under the crumbs, a list of `{label, value, tone}` for the space, the intent and the intent's state (an item with an empty label or value is not drawn), and `context_label`, its accessible name.

`round` is `{n, prev, changed, new, removed}`. The page draws "Round 2 compared with round 1: 2 changed, 3 new, 1 removed" and each count is a button that shows only the changed rows. It counts the rows itself; the numbers in `round` are used only when no row carries a round mark.

## `rows`

A row is one line that opens in place.

| Field | Meaning |
|---|---|
| `id` | Mono id. Any id in this page's rows that appears in text becomes a link to that row. |
| `title` | One sentence that states the point, not only the topic. `**bold**`, `` `code` `` and a plain `https://` address (made a link) work. Never cut in the data: the page wraps it. |
| `label` | How costly the row is to get wrong (`critical`, `high`, `medium`, `low`) or how central it is (`core`, `main`, `minor`). Section headers count them. |
| `look_first` | An outlined "Look first" tag. |
| `needs_you` | The row carries a "Needs you" tag and counts in the bar's "decisions left". |
| `round` | `new`, `changed` or `removed`. A changed or new row has a coloured left edge and tint; a removed row is struck through. |
| `round_note` | Why it changed. Shown as "Changed in v2: ..." above the body. |
| `tags` | *Optional addition (D-42).* A list of `{text, tone}` beside the one tag a row has today; `tone` is `wait`, `ok`, `info` or `none`. A tag with empty text is not drawn, and the tone is never the only sign: the text says it. Any kind of entry is drawn from its `title` and its tags; the template holds no list of kinds. |
| `handled` | `{tone: ok|accepted|open, text}`, a tag such as "Fixed". |
| `body` | Blocks (below). |
| `refs` | Linked ids as chips with a tooltip. A chip whose label is an id on this page links to that row even with no `target`. |
| `refs_label` | *Optional addition.* The word before the chips; default "Linked". Use "Proves" on a check or checkpoint that lists the ids it proves. |
| `picks` | Buttons for the viewer's lean on this row. Nothing is ever preselected. The pick document may carry a `note`, a reason typed beside the pick and shared like it. |
| `note` | *Optional addition.* `false` hides the "Add a note" control. |
| `href`, `meta` | *Optional additions, kind `index`.* The page a row opens and a muted text on the right. |

Evidence outcome: `passed`, `failed` or `unreachable`. Absent means passed when `exit` is 0 and failed when `exit` is another number. A failed check is drawn red; an unreachable one (the check could not run, which says nothing about the thing checked) is drawn dashed in amber with "Could not run:" and its `reason`. Never send `unreachable` for a check that ran and failed.

Body blocks: `text`, `list`, `was` (the previous wording, label optional), `table`, `code` (*optional addition* `wrap`: wrap long lines), `note` (*optional addition (D-42)*: `{label, text}`, a marked note; an empty label is not drawn), `evidence` (check, command, exit code, commit, time, output tail, and *optional additions* `outcome` and `reason`), `image` (a path relative to the page).

## Section blocks

Drawn above the rows of a section, each `{"type": ...}`:

- `criteria`: groups of items with a verdict `holds`, `fails`, `partly` or `na`. A tally bar and a coloured dot per item.
- `layers`: boxed layers, one may carry `emphasis`. `flows` holds one `[down, up]` pair of texts between each two layers; an empty text leaves that arrow out.
- `steps`: a numbered strip. `human: true` marks the step that is yours.
- `waves`: columns of units with a state (`planned`, `ready`, `running`, `landed`, `parked`) and points. `edges` become "after U-1" lines, so nothing needs fixed positions.
- `coverage`: requirement, unit, checkpoint, check count and a state (`proven`, `planned`, `gap`). The page sorts gaps first, then planned, then proven, and with more than 12 rows shows every gap plus the first rows up to 12 and folds the rest behind "Show N more". The tally above always counts all rows.
- `meter`: a labelled bar.

All of these reflow to one column at phone width. Wide tables and code scroll inside their own box.

## Questions

`{id, title, context, kind, options, answer}` with kind `single`, `multi` or `text`. Options are `{key, text, proposed, why}`. A proposed option is tagged and its `why` shows in a box with a Choose button; it is never chosen for the viewer. Every single and multi question also shows "Other" after its own options (the template draws it; set `other: false` on the question to turn it off). Choosing Other opens a text field for the person's own answer, and the question counts as answered with Other only when that text is not empty. In a single question Other replaces the listed options; in a multi question it can be combined with them. The saved answer lists the reserved key `other` in `choices` and holds the text in a field `other`; `answer.other` in the data shows it filled in. Every question has a note box. Single and multi questions are required (set `optional: true` to relax), text questions are optional (set `required: true` to require). When any question is required the bar shows a Done button that unlocks once all required ones are answered. The page only records Done; the viewer tells the agent in chat.

## Page rules the template follows

1. The decision is given in chat, never on the page. The page is for reading, read marks, picks and notes.
2. Every row has its own read mark, tied to a hash of the row's `title` plus the text of its `body` and nothing else. Change a word and that row is unread again; change a label, a note or a round mark and it is not. The hash is `cyrb53(title + "\n" + body leaf strings joined by "\n")` in base 36, where leaf strings are every string or number inside `body`, in order, leaving out `type` and `path` keys.
3. A change between rounds is shown in place, in every view. Nothing is drawn twice.
4. The bar has one filter, "Unread only", over all sections. It is on when the page opens, so read rows are hidden; the bar counts them and its Show button brings them back. "Needs you" is a tag on a row, not a block.
5. A mark is set only with the row's read dot, the "Mark read" button, "Mark this section read" or "Mark all read". Opening a row does not mark it.
6. Every page has the one sticky bar of `parts/common-bar.html`: what the page is, how far the read has come, the filter, the save status and the theme switch. It is one row of 56 px on a desktop and two rows of 104 px on a phone. Nothing is wider than a 390 px screen except inside its own scroll box.

## What the page stores, and where

Published as an artifact with the `db` and `user` capabilities, the page keeps:

| What | Where | Who sees it |
|---|---|---|
| Read marks `{marks: {"<section>~<row>": hash}}` | `data/users/<id>/reads-<page id>` | the viewer only |
| Row notes `{notes: {"<section>~<row>": text}}` | `data/users/<id>/notes-<page id>` | the viewer only |
| Question answers `{id, question, choice, choices, other, note, at}` (`choices` may hold the key `other`, its text is in `other`) | `answers/<question id>` | everyone with access |
| "Done" on a form `{id, done, at}` | `answers/done.<page id>` | everyone with access |
| Row picks `{page, row, pick, note, at}` (`note` is optional: a reason given beside the pick, shared like the pick; the findings of a gate page's Review findings section use it) | `picks/<page id>.<row id>` | everyone with access |

Writes are one at a time per document, only after a change, coalesced after a short pause, and never made from a snapshot callback. Loading has a 10 second limit after which the page says the saved data cannot be reached yet. Without the capabilities, or outside an artifact, the same data is kept in the browser's `localStorage` under `bf:<page id>:...`; without that, the page still renders and works for the visit.

Private notes are private: an agent reads them only if the viewer says them in chat. Answers and picks, and the note of a pick, are shared so an agent can read them.

## Values are text

The template draws every value from the data as text, never as markup (TH-16): a title, a note, a tag, a context value or a code block holding `<script>` shows those characters. A link from the data is drawn only when it is a page link, a relative link, or an `http`, `https` or `mailto` address. A block of a type the template has never seen is drawn from its `text`, if it has one.

## The new sections (D-42)

The fix design, the recovery review and the human's requests that checks run again (a `note` in the checkpoint review row, with a `wait` tag while one waits for a new result) on a checkpoint page, the cost on a run page, the tests and the heavy limit on a plan page, the links to other intents on a gate page, the decisions and the questions rows are made of the parts above: rows with `tags`, a `table` for the items of a design, a `meter` for a spend against a cap, `refs` for links, `picks` for a lean and a `note` for the reason of an ask. Every label is the text of a key in `views/contract/strings.json`, carried in the data; an empty text hides its element. The samples `workspace`, `space`, `rules`, `checkpoint-fix`, `run-cost`, `plan-tests` and `gate-links` show each.

## The live map

The `map` page draws from the data baked into it at the last publish, and redraws in place from the rows of its own database collection `map-data` when a push wrote newer ones. The rows are `map-data/head` (`rev`, `live_rev`, `parts`, `covers`) and `map-data/p0` to `p<parts-1>` (`rev`, `i`, `text`, a slice of the page data as JSON), written by the conductor from the files `bf map data` prints. The joined text is the same data `bf view map` prints, so no second shape exists. The page only reads these rows. It subscribes once with a 10 second limit, and keeps the baked data when the database is empty, out of reach or not granted, when a row set is incomplete, when `live_rev` is not the page's own (`MAP_LIVE_REV` in the map part, equal to the engine's), or when its `built_at` is not later than the one shown. The page fields it takes from a push are `checkpoints`, `units`, `edges`, `current`, `held`, `built_at` and the page's `facts`, `lede` and `status`. Values drawn from the rows are text, as everywhere else.

## Held changes on the map and the amendment page

While an amendment holds checkpoint operations, the `map` page draws the plan as it will read after the approval and marks what the operations make or move: the page's `held` block (a banner and a legend entry), a `held` mark on each unit and checkpoint they touch (dashed border and a tag). The `amendment` page lists the records they leave among its changed records, each with a `mark`. Every word comes from the page's strings; the data holds only ids and facts. The samples `map-held` and `amendment-held` show both.

## The schema files

`view.schema.json` holds the shared rows and blocks and refers, by an if and then rule on `kind`, to one file per page kind under `kinds/`. A kind file holds only the blocks of its kind. `amendment` and `map` are *optional addition* kinds, and a row may carry the optional `problems` and `changes`. `v1-required.json` freezes the required lists of the schema before this change; a test fails when a list grows. The schema stays open on purpose (`additionalProperties` true), so a page made by a newer engine still validates.

The kind files are found by their own `$id`, which is the address the shared file's references resolve to (`https://example.invalid/black-factory/kinds/<kind>.schema.json`). A standard validator needs them in a registry keyed by that `$id`; see `views/dev/preview.py --check` and the command in `views/README.md`. A kind file that refers back to the shared schema writes `../view.schema.json#/$defs/row`.

No block is moved into a kind file today. Every block in use (`meter`, `steps`, `was` and the rest) sits in the `bodyBlock` and `sectionBlock` lists of the shared file, which `v1-required.json` freezes by pointer, and moving one would change those pointers. The kind files stay empty until a page kind unit adds a block of its own, and a kind file holds no `required` list.
