# Amendments

Once a stage's gate is approved its records are frozen: they change only through an amendment. `bf amend open [--repair] <ID>... --title "<one sentence>"` opens one; write the title in plain words from the human's request, and change it with `bf amend title <A-n> "<sentence>"`. Only one amendment is open at a time: `bf amend open` is refused while one is open. Change the open one with `bf amend revise <ID>...` (it keeps its ID, needs narrowing again and a new human message before approval) or drop it with `bf amend withdraw <A-n> --reason "<why>"`.

A plan repair (a check's command, a unit's files or order, moving a unit, or `bf amend checkpoint before|after|split <K> <U>...`, or `bf amend checkpoint merge <K> <K+1>`, which joins a checkpoint that has not started into the one before it and goes to the human, never the judge) needs no designer and no review. Any other amendment goes through these steps, each started without stopping or asking:
1. The general designer first: `bf roles token <A-n> designer`, then `bf brief <A-n> --role designer`. It designs the whole amendment, or reports a split into stages with `bf review split`.
2. After a split, each stage designer named: `bf review token --subject <A-n> --stage <stage> --role <role>`, then `bf review brief <stage> --subject <A-n> --role <role>`. The general designer then reconciles the drafts.
3. The review runs in the shape the design took: one review for each stage of a split, then the review that the stages agree; for a design with no split, the solo reviewer (`bf review token amendment --subject <A-n>`), and any stage review it asks for. Rounds, parking, accepting and releasing are as in the design review of `design-stages.md`, with the amendment ID.
4. Narrow it (`bf amend narrow --file <f>`). Render the amendment page (`bf render amendment <A-n> --template .claude/skills/factory/page.html --out .bf/pages/amendment-<A-n>.html`) and publish it before you ask (rule 11 of `SKILL.md`; how is in `asking.md`), then read the finding picks and notes on it with the artifact db. Put the designer's calls made without asking, each with the other option, before the human, and only the human's words approve it: `bf amend approve --quote "<their words>"`. The human may lift the designer rule for one stage or one amendment in their own words: `bf roles lift <stage|A-n> --quote "<their words>"`.

In an amendment that adds a checkpoint, the designer never puts a new checkpoint record: it puts the new units on the existing checkpoint they go before, and you then run `bf amend checkpoint before <K> <the new units>`, which creates the checkpoint in its place and renumbers the later ones. If a checkpoint record was put anyway, move it with `bf amend checkpoint before|after <K> <that checkpoint>` (it keeps its units) or take it out with `bf record remove <K>` once no record names it. To change a held operation, `bf amend checkpoint clear` drops them all and `--replace` on a new one holds only that one; narrow again after any of these.

In a narrowing, `keep` lists the IDs that stay in the amendment, so their units go back to work and their changed checks need new receipts. An ID left out of `keep` is dropped and needs a reason in the `reasons` map of the narrowing file.

`waive` lists IDs that need no new proof, each with a reason: the waiver stands in for the receipt when the checkpoint closes. A waived ID must also be in `keep` or be named by the amendment, and with the human present the judge cannot pass a repair that waives an ID.

A check's command changes through a plan repair that names the check: `bf amend open --repair <X-n>`, then `bf record put check --file <f> --replace` with the new `command`, then narrow it, and approve it with the human's yes (or the judge's pass).

An amendment names its new records: a record that does not exist yet is named in `bf amend open` like any other, and is put while the amendment waits for the human.

A kept record that must change goes in this order, the order the engine accepts: `bf amend revise` naming the IDs it names now and every record that changed, put the records, narrow, the human's yes, approve.

After the engine of U-111 is installed, open the plan repair D-127 names: `bf amend open --repair <the unit of U-74 and U-75>`, then `bf amend checkpoint merge <the checkpoint of U-74> <the checkpoint of U-75>`.

## After `bf amend approve`

The steps after an approved amendment, in this order:
1. Commit the factory's records (`git commit -m "<what the amendment changed>"` in the project folder or the workspace, never in a code repository of a workspace; in a workspace add only your intent's folder `factory/spaces/<space>/intents/<intent>/` and the workspace log `factory/spaces/log/events.jsonl` by name, never `git add -A`). The step right after `bf amend approve` is the commit of the factory's records; you neither judge whether to commit nor ask the human.
2. Follow `bf next`: it offers exactly the re-opened work.
3. Tell the human in one line what the amendment re-opened, as `bf next` shows it, not as you judge it.

When a designer or a design reviewer names a fact it lacks, start an investigator for that one question and pass its report on. Never ask a designer to measure, build or test (D-111).
