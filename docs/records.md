# Records

Everything Claude writes for an intent is a plain text file in one format. The engine reads it and remembers a few things about it. Nothing else about its shape is fixed.

## The format

One text format serves records, page data and the ledger. It is the format of the page template.

```
# A title
approve: decision

## A section
### A group
- A-1 | promise | One sentence that the human is asked to approve.
  state: open
  more: Detail that sits behind a fold.
- A-2 | note | A plain item that is not asked for approval.
```

- A **title** (`# ...`), then **head lines** (`key: value`), then `## section`, `### group` and **items**.
- An item is `- ID | kind | One sentence.` with indented **parts** below it (`name: text`). Sections, groups, kinds and parts are free. A part the engine does not know is kept as text. Part names are lower case.
- An item is a **promise** when its kind is `promise` or a kind that the head line `approve:` names.
- A promise is known by its **id**, and an id is unique in the intent, across all its records. So a promise may move to another file, and a file may be renamed or split, with no effect.
- The **fingerprint** of a promise is a SHA-256 over its id, kind, sentence and all of its parts except `state`, after trimming and collapsing white space. Reordering items or parts does not change a fingerprint.
- The **promise set** of an intent is every promise in every record. Its hash is a SHA-256 over the sorted pairs of id and fingerprint.
- A record that cannot be parsed, or an id used twice, is an input error: the command that needed the records stops and names the file and the line. Nothing else is affected.
- Claude never tells the engine that it edited a record. The engine reads the records again when a gate opens, when a verification starts or is recorded, and for the checklist, and sees what changed.

## Where the files are

`<I>` is the intent's folder: `factory/spaces/<space>/intents/<intent>/`. An intent made before spaces, in the default space, lives directly in `factory/`.

| Path | What | Written by |
|---|---|---|
| `<I>/records/` | The intent's records: data files at any depth, with free names | Claude |
| `<I>/ledger.md` | The ledger, in the same format and a shape Claude picks | Claude |
| `<I>/data/` | Page data of each gate (`gate-NAME.md`), the final page data, `ledger.json` | The engine |
| `<I>/log/events.jsonl` | The intent's log | The engine |
| `factory/policy.md` | The project's policy: the advisor's text | Claude |
| `factory/config.toml`, `factory/workspace.toml` | The project's name and the code repositories of a workspace | `bf init`, `bf repo` |
| The state folder | The key, the log head, tokens, the hook table, the old-run state | The engine, closed to every session |

One copy of the records exists however many checkouts the work uses: the engine follows a git worktree to the main checkout. Every command that reads the records prints their folder.

### `factory/config.toml`

```toml
project = "myproject"
project_id = "3f9c1a7e5b2d4c60"   # names the state folder outside the project
main_branch = "main"
```

### `factory/workspace.toml`

Present in a workspace only. One table per code repository:

```toml
[[repo]]
name = "app"            # letters, digits, - and _
path = "../app"         # absolute, or relative to the workspace folder
main_branch = "main"
```

### The policy

`factory/policy.md` holds the advisor's text: what cannot be undone here, how costly a redo may be before a guess must wait, whether a merge may happen while the human is away, and anything else the project needs said. The engine prints it into the checklist and enforces none of it. An edit never makes a command stop. The engine notices the edit and puts it on the list for the human.

How strict the judge is (`normal` or `strict`) is held by the engine, not by a file. Making it less strict needs the human's word.

## Receipts

Written only by the engine's check runner, sealed with the key in the state folder. A receipt for the final verification carries a free name, the intent, the verification and the repository it ran for, and is tied to no other record.

| Field | Meaning |
|---|---|
| `id` | `rc-00001` |
| `type` | `run`, `attach`, `fail`, `unreachable` or `support` |
| `check` | The free name given with the command |
| `intent`, `verification`, `repo` | What the receipt belongs to. Sealed, so a receipt cannot be moved to another verification |
| `command`, `exit` | The command and its exit code |
| `content_hash` | The hash of the files the command ran on (the folders of the factory and OS junk left out) |
| `output_hash`, `bytes`, `output_tail` | SHA-256 of the full output, its length, and the last bytes |
| `at`, `seconds`, `folder` | When, how long, and where |
| `program`, `sandbox` | The program that ran the command, and `sandbox-exec` or `none` |
| `seal` | HMAC over the key and the fields above |

A receipt counts only if its seal is valid, its exit code is 0 and its `content_hash` equals the content that is being judged.

## The log

One event per line, each with `seq`, `at`, `kind`, `prev` and `h` (an HMAC under the key in the state folder). The first line of an intent's log is `intent.begun` with the version of the event language. A log whose first line is something else, and is not empty, belongs to a run of an earlier engine.

| Kind | Holds |
|---|---|
| `intent.begun` | `format` |
| `gate.opened` | the gate, its kind, the snapshot (id and fingerprint of each promise), the entries shown, the hash of the page data |
| `gate.page` | the gate and the link of its page |
| `word.recorded` | the human turn and every act it carried: gate approval (with the ids left out), changes approved by id, seen, judge mode, absent flag |
| `verdict.given` | the id, both fingerprints, `fix` or `change`, who gave it, one sentence of why |
| `decision.added` | the id, important or note, what, why, how to take it back, what a redo costs |
| `policy.noticed` | the hash of the policy file when a read saw it differ |
| `cleanup.added`, `cleanup.removed`, `cleanup.stays` | the key and, for an added entry, its kind, target, who made it and why |
| `verify.started` | the number, the asker, the token's hash, the content, the promise set, the judge mode |
| `verify.recorded` | the number, the holder, the content, the promise set, and for each promise `pass`, the receipts' state and the sentence |
| `mode.set` | the judge mode |
| `human.turn`, `message.used` | the human's message as the hook recorded it, and its use |

The workspace log, `factory/spaces/log/events.jsonl`, holds the events that belong to no intent: the creations of spaces and intents, the changes to the workspace's shared rules, and `oldrun.started`, `oldrun.done` and `oldrun.aside`.

A decision is valid only when the replayed log accepts it. A `word.recorded` approves something only if its turn is a human turn, recorded after the gate's page link, and not used before. A line that anyone writes by hand into the log counts for nothing.

## Old runs

A run started on an earlier engine has a log whose first line is not `intent.begun`. The new engine never replays it and never changes it, and every command on it answers one sentence. A hook at the end of the main session's turn detects it, and the `migrator` agent writes the run in the new shape in a new intent of the same space, as described in [using.md](using.md). `bf oldrun list` names the old runs that are neither migrated nor set aside. The old records, receipts and log stay where they were, as history.
