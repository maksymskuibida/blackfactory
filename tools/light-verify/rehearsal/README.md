# Rehearsal of the migration of an old run

The engine moves no old run any more: v0.1.5 is the last one that does, so give these tools that engine.

Tools to rehearse the migration on COPIES of stopped old runs, and to check the result with code that shares
nothing with the engine or with the migrator. All of them read; none writes outside its scratch folder
(`$VERIFY_SCRATCH`, default `${XDG_CACHE_HOME:-$HOME/.cache}/bf-light-verify/run`).

| File | What it does |
|---|---|
| `copy-run.sh SOURCE_FACTORY DEST` | Copies one old run's `factory/` folder to `DEST/factory`, never a `.bf` folder, with sha256 manifests of the original before and after. Refuses a live run (see the header of the script). |
| `verify-untouched.sh SOURCE DEST` | Proves the original is byte for byte as it was copied. `--copy DEST [--expect-untouched PATH]` lists what changed in the copy and proves a path did not. |
| `coverage.py OLD_FACTORY INTENT NEW_RECORDS [--ledger FILE] [--json]` | Reads the old log and the new records; lists every gap; exit 1 on any gap, 2 on unreadable input. |
| `sample.py OLD_FACTORY INTENT NEW_RECORDS OUT_DIR [-n 25] [--seed 1]` | Writes the cards a reader compares: every "Not carried" line, a seeded sample of promises, every `from: new` promise, every human finding. |
| `READER-BRIEF.md` | The brief for the agent that reads the cards. |
| `selftest.py`, `copytest.sh` | Tests of the above on an invented run, with broken migrations that must be caught. |
| `complete-migration.py` | Writes a mechanically complete, worthless migration, to show `coverage.py` can pass on a real log. |
| `oldlog.py`, `lib.sh` | The shared reader of old logs and new records; shell helpers. Constants (the name of the `from:` part, the "Not carried" section, the ledger words) are at the top of `oldlog.py`. |

The intent is `name`, `space/name`, or `first` for the flat first intent (its log is `factory/log/events.jsonl`).
Run Python with `python3 -I`.

What `coverage.py` expects of the new records:

- A promise (kind `promise`, or a kind named by the head line `approve:`) names the old ids it stands on, in the
  brackets behind its lines (`[R-12 1-2]`, `[R-12 field why]`, `[R-12 all]`) or in a part `from:`, or says `from: new`.
  `[by D-3]`, `see:` and `pins:` name no source.
- Approved ids of the meaning kinds (idea, requirement, decision, component, threat, target, markets, legal,
  journey, screen, and the idea file) are each a source, or a line in a section whose name holds
  "Not carried" (item id = the old id, the sentence says why). The brackets of any item keep an idea, a markets or a
  legal text.
- It goes by ids and not by units: that each unit of an id is named is what `bf oldrun check` sees.
- The human's answers (by `Q-n`), accepted and declined rules (by id), and open human findings (by `K-n:rN.M` or
  `rN.M`) appear by id, or by six words in a row of the human's own words.
- A ledger (`ledger.md` beside the records folder, or `--ledger`, or a `ledger*.md` in the folder) lists units and
  checkpoints under sections or items that say built, in flight or left (ids written out, or as ranges such as
  `U-1..U-9`), and states the counts of units, checks, checkpoints, hand-overs and plan settings the old log approved.
