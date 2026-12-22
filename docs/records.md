# Records

Every fact the engine keeps is a file. Records are TOML files in `factory/records/`, one per file, named by their ID. They are validated by `bf record put` against the schema of their kind: all required fields present, field types right, no unknown fields, IDs of the right shape. This page lists every kind and every field. For the commands see [engine.md](engine.md).

## IDs

An ID is a prefix, a dash and a number: `R-1`, `TH-12`. The prefix says the kind.

| Prefix | Kind | Designed part? |
|---|---|---|
| `R` | requirement | yes |
| `C` | component | yes |
| `S` | screen | yes |
| `J` | journey | yes |
| `T` | target | yes |
| `TH` | threat | yes |
| `D` | decision | yes |
| `U` | unit | no |
| `H` | handoff | no |
| `K` | checkpoint | no |
| `X` | check | no |
| `F` | finding | no |
| `M` | markets statement | no |
| `L` | legal finding | no |
| `Q` | question | no |
| `I` | idea | no |

A designed part must end up with a unit that delivers it, a check that proves it, a checkpoint that names it, and a passing receipt. `bf ledger check` and `bf plan check` enforce that. Which kinds count as designed parts is set in `factory/policy.toml` under `[ledger] kinds`.

Every record has `id` (string) and `kind` (the kind's name). When `bf record put` is given a file without them it fills them in. `bf id new <kind> --count <n>` reserves `n` IDs of a kind at once (1 to 50), for drafts that link each other; `bf record put` then takes all the drafts in one call, a `--file` for each. To change many records at once, `bf record apply --changes <file.json>` takes one list of `set`, `replace` and whole-record changes, judges each resulting record as a put does and writes the batch in one log append; the form and an example are in [engine.md](engine.md) under `bf record put`.

## Design parts

Requirement, component, screen, journey, target, threat and decision share these fields.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | One sentence that states the part, not just its topic |
| `text` | string | no | Detail, shown folded on pages |
| `label` | string | no | One of `critical`, `high`, `medium`, `low`, `core`, `main`, `minor` |
| `links` | list of designed IDs | no | Other parts this one relates to |

Extra fields by kind:

| Kind | Field | Type | Meaning |
|---|---|---|---|
| requirement | `acceptance` | list of strings | What must be true when it is done |
| target | `measure` | string | The number or limit it is held to |
| threat | `protects` | string | **Required.** What is protected |
| threat | `attack` | string or list of strings | **Required.** How it is attacked. A string, or a non-empty list of strings so each point is its own item |
| threat | `mitigation` | string or list of strings | **Required.** How the design answers it, a string or a non-empty list of strings. The ledger refuses to close while a threat has no check that proves its answer |
| threat | `rejected` | string or list of strings | Optional. What was rejected and why |
| threat | `not_covered` | string or list of strings | Optional. What the threat does not cover; written by the security expert, never computed |
| threat | `severity` | `critical`, `high`, `medium` or `low` | Optional. How serious the threat is, on the scale of a legal finding. The architecture gate page shows it on the threat's card; a threat without one shows none |
| component | `depends_on` | list of `C-` IDs | The components it uses directly, `[]` when none. The architecture gate refuses to open while any of two or more components lacks it |
| component | `layer` | string | Optional. One name of the project's layer list: the `layers` of the one decision that holds it, or else the preset `interface`, `application`, `domain`, `infrastructure`. Checked only when the component is put, so a later revision of the list leaves it valid |
| component | `files` | list of strings | Optional. Paths in the code repository |
| component | `entities` | list of tables | Optional. Each a `name` (required) and a list of strings `fields` |
| decision | `layers` | list of strings | Optional. The project's own layers, in order; at most one decision holds it |
| screen | `states` | list of tables | Optional. Each a `name` (required, unique in the screen), an optional `artboard` path and an optional `steps` list of strings, the interaction plan |
| decision | `chosen` | string | What was chosen |
| decision | `rejected` | string | What was rejected and why |
| decision | `maker` | `human` or `agent` | Who made the call. A call the agent makes by itself is a decision with `maker = "agent"`, not a new kind |
| decision | `stage` | `idea`, `requirements`, `ui`, `architecture`, `plan` or `build` | The stage it was made in. A decision with `maker = "agent"` and a `stage` of `requirements`, `ui`, `architecture` or `plan`, named in an amendment's set, is the **not-affected decision**: one sentence that says the stage is not affected by the amendment, and it covers that stage as records would. It is optional: a stage with no record in the set is taken as not affected and the engine writes that sentence itself |
| decision | `driver` | `web`, `mobile`, `desktop`, `terminal`, `voice` or `api` | Optional. Makes it a **driver decision**: the screen kind with no driver guide that it proposes tools for. A kind with a guide (`web`, `terminal`, `mobile`) is refused. It needs `tools` and, in `chosen`, the steps that drive the kind on the built result. The ui gate approves it |
| decision | `tools` | list of strings | Optional. Only with `driver`: the command-line tools the UI/UX verifier may use on that kind once the ui gate approves the decision |
| screen | `interface` | `web`, `mobile`, `desktop`, `terminal`, `voice` or `api` | The kind of interface the screen is |
| screen | `platform` | string | Optional. The system the screen runs on, for a kind whose driver guide depends on it: a `desktop` screen with `platform = "macos"` is driven by `.claude/ux/drivers/macos.md` (the source is `harness/claude/ux/drivers/macos.md` in this repository; `install.sh` installs it); on any other platform, or with none, it needs a driver decision |
| journey | `steps` | list of strings | The steps of the journey, in order |

```toml
id = "R-1"
kind = "requirement"
title = "A visitor can read the greeting."
acceptance = ["src/hello.txt exists"]
```

## Idea (`I`)

The human's starting idea, as a record. The idea gate shows idea records and also the plain file `factory/idea.md` when it exists (the guard lets the conductor write that one file under `factory/`).

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `text` | string | no | |
| `links` | list of designed IDs | no | |

## Unit (`U`)

A slice of work that one builder does in its own working copy.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | What the unit does |
| `text` | string | no | More detail for the brief |
| `delivers` | list of designed IDs | yes, not empty | The parts this unit builds |
| `files` | list of strings | yes | File scope: paths or folders (`src/a.rs`, `src/ui/`, `src/*.rs`) the unit may change, relative to its repository |
| `repo` | string | one repository: no; several: yes | The repository (a name in `factory/workspace.toml`) the unit changes |
| `checkpoint` | `K-` ID | yes | The checkpoint the unit lands on |
| `depends_on` | list of `U-` or `K-` IDs | no | Units that must land first; a `K-` ID is the checkpoint just before the unit's own |
| `estimate` | integer | no | Story points |
| `tier` | `cheap`, `standard` or `strong` | no | Model tier for the builder, overriding the policy |

A unit's state (`planned`, `ready`, `running`, `review`, `fixing`, `reviewed`, `blocked`, `parked`, `landed`) is not in its record. It is replayed from the run log.

## Handoff (`H`)

Something one unit passes to another.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `from` | `U-` ID | yes | The sender |
| `to` | `U-` ID | yes | The receiver; it must depend on the sender |
| `thing` | string | yes | What is handed over |
| `contract` | string | no | The agreed shape of it |

A handoff is satisfied when the sender has landed and, if one of the sender's own unit checks lists the handoff in `proves`, that check has a passing receipt. `bf plan check` demands that some check lists every handoff in `proves`.

## Checkpoint (`K`)

A point where a set of units has landed and the result is proven.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `text` | string | no | |
| `after` | list of `U-` IDs | yes | The units on it. Each of them names this checkpoint |
| `proves` | list of designed or handoff IDs | yes | What closing it proves. Each ID needs a check among `checks` that proves it |
| `checks` | list of `X-` IDs | no | The checks that run on the checkpoint's working copy |
| `stop` | boolean | no | `true`: the checkpoint stops and waits for the human. `false`: it has no stop. A missing `stop` reads as `false` (no stop), unless the checkpoint has a human step, which always stops. These are the only two forms. The agent proposes it on the plan approval page and approving the plan gate approves it; the human changes it by rejecting the gate with their words |
| `stop_why` | string | yes | One sentence on why the checkpoint stops or has no stop. The plan page shows it next to the proposal |
| `human_step` | string | no | A step only the human can do; it needs an approved `checkpoint-step` gate. A checkpoint with a human step stops |
| `on_human_step` | `stop` | no | Kept for records of an earlier build. There is no carry-on choice any more: a record from an earlier build that says `carry-on` is read as a stop |
| `pull_request` | boolean | no | Whether the checkpoint's branch becomes a pull request |

## Check (`X`)

How one or more parts are proven.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `text` | string | no | |
| `how` | `command`, `agent` or `human` | yes | `command` checks are run by `bf evidence run`. an `agent` check is settled by `bf evidence attach` with a stated outcome (the verifier's token), a `human` check by the checkpoint's gate |
| `command` | string or list of strings | for `how = "command"` | The exact command. `bf evidence run` accepts only this command |
| `proves` | list of designed or handoff IDs | yes | What a passing receipt of this check proves |
| `named` | a name from `bf checks list` | no | Marks the record as the proof of that named check (for example `named = "design-uiux-verification"`). The engine refuses a name it does not know. A required built-stage named check needs such a record, listed by the last checkpoint |
| `scope` | `unit` or `checkpoint` | yes | Where it runs: in a unit's working copy before landing, or in a checkpoint's working copy before closing |
| `unit` | `U-` ID | for `scope = "unit"` | The unit that must pass it before it lands |
| `repos` | `"changed"`, `"checkpoint"` or a list of repository names | no | Where a command check runs in a checkpoint of several repositories. Not set or `"changed"`: in the copy of each repository the checkpoint changes, met only when every run passes. A list: in the copies of the repositories named, each of which the checkpoint must change, or `bf plan check` reports a problem. `"checkpoint"`: once in the checkpoint's folder, for a command that spans repositories. In a checkpoint of one repository all three run in its working copy |

(The record's own kind is `kind = "check"`, so the three ways of proving use the field name `how`.)

## Finding (`F`)

A problem a reviewer found. Findings are created by `bf report ... --result findings`; the ID never changes, and only the outcome changes afterwards.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `unit` | `U-` ID | one of `unit`, `gate` and `amendment` | The unit the finding is about. Required when the finding names neither a `gate` nor an `amendment` |
| `gate` | `idea`, `requirements`, `ui`, `architecture`, `legal` or `plan` | no | Set on a finding of a design review: the review it belongs to. It is a finding of that gate's review, not of a unit |
| `amendment` | `A-` ID | no | Set on a finding of the review of an amendment, with or without a `gate` that names the stage |
| `asks` | `requirements`, `ui`, `architecture`, `legal` or `plan` | no | Set by the solo reviewer of an amendment to ask for a review of that stage: the amendment cannot be approved until a review of the stage exists at the current records |
| `severity` | `critical`, `high`, `medium` or `low` | no | |
| `where` | string | no | File and line |
| `action` | string | no | What must be done |
| `outcome` | `open`, `fixed` or `accepted` | no | Starts as `open`. `bf report --result fixed` sets `fixed`. Only the human's four accept commands set `accepted` (`bf unit accept`, `bf review finding --accept`, `bf checkpoint finding --accept` and `bf checkpoint finding --message --accept`) and the judge's accept, which carries its own reason; a put that would is refused |
| `accept_reason` | string | no | Written by the accept: the reason the human gave for it |
| `follow_up` | record ID | no | Written by the accept: the record the human named to follow the finding up. It names a record the engine holds in the space |
| `pin` | table | no | A place on the mockup or the record: `screen`, `state` and `element`, or `record`, `field` and `phrase`. Every part of the one shape is required; the shapes are not mixed |

### Who writes states and pins

The mockup check and the pins work only when someone takes each step, and each step has an owner. The UI/UX designer writes the `states` of each screen record, each state with the `artboard` path that draws it. The verifiers of the ui and design reviews write a `pin` on each finding that is about a place on the mockup or a phrase in a record. The conductor attaches the canvas snapshot with `bf mockup attach` before the ui gate opens (see [engine](engine.md)). The UI/UX designer also draws each state's board as the file `boards/<artboard>.dc.html`, and the conductor publishes those files to the canvas before it attaches the snapshot; the role files of the designer and the conductor name these steps. If the designer writes no states, the ui gate holds nothing for the mockup check, and if the verifiers write no pins, the pages show no pin.

### Who made a design record

A record of a design stage, or of an amendment that is not a plan repair, is put with the token of the designer the engine issued and `--model <the model the designer ran on>`. The record itself holds no extra field: the engine keeps the maker in a `design.made` event of the run log (the record, the role, the model, and the human's words when the rule was lifted), and the pages show that the designer agent made it and on which model. The model is the agent's own report. See `bf roles` in [engine.md](engine.md).

### The review checks

A design review is a named check (a record with `named = "<name>"` and `how = "agent"`), one for each kind of review. The five names are `idea-review`, `requirements-review`, `architecture-review`, `plan-review` and `amendment-review`. A review's receipt carries `review_kind`, `review_amendment`, `review_round` and `records_hash`, the hash of the records the kind judges, so a change to one of them needs the review again. A design review is settled at its design stage, so a checkpoint that lists one gets no receipt from it: an ID that only design reviews prove is refused by `bf plan check`. The findings of a review are findings (`F`) with a `gate` or an `amendment`. See `bf review` in [engine.md](engine.md).

## Markets statement (`M`)

The markets the product is offered in. The legal checks read it, not prose.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `text` | string | no | |
| `markets` | list of strings | yes | The markets, for example country or region names |
| `links` | list of designed IDs | no | |

## Legal finding (`L`)

A legal problem found by the legal audit. It is a kind of its own because a finding (`F`) belongs to a unit and a legal finding does not.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `text` | string | no | |
| `severity` | `critical`, `high`, `medium` or `low` | no | |
| `market` | string | no | The market it concerns |
| `where` | string | no | File and line |
| `action` | string | no | What must be done |
| `outcome` | `open`, `fixed` or `accepted` | no | |
| `links` | list of designed IDs | no | |

## Question (`Q`)

Asked before a stage's gate.

| Field | Type | Required | Meaning |
|---|---|---|---|
| `title` | string | yes | |
| `context` | string | no | |
| `answer_kind` | `single`, `multi` or `text` | yes | (`kind` in the file given to `bf ask`) |
| `options` | list of tables | no | Each with `key`, `text`, `proposed` (boolean) and `why` |
| `stage` | string | one of `stage` and `unit` | The gate kind it must be answered before |
| `other` | boolean | no | Not set by a caller. Every choice question takes an Other answer (`single` or `multi`), and `bf ask` refuses a question that holds `other` set to `false`; text questions have none. A record from an earlier build that holds `false` is read as taking Other |
| `unit` | string | one of `stage` and `unit` | The unit (or checkpoint) that asked: only it waits for the answer. Set by `bf ask` from a working copy or with `--unit` |
| `answer` | any | set by `bf answer` | The answer as given. For a choice question: `{"choice": "A"}` or `{"choices": ["A", "B"]}`, optionally with `note`; **Other** is `{"choice": "other", "other": "<the human's own answer>"}` (multi: `{"choices": ["A", "other"], "other": "<text>"}`), the text kept in `other`. `other` is a reserved key. Records from earlier builds have no `other` and read as before |
| `answered_at` | string | set by `bf answer` | |
| `answered_turn` | integer | set by `bf answer` | The human turn after the question that the answer rests on |

A question without an `id` in the file given to `bf ask` is numbered by the engine: the file is created only if no file of that number exists, and on a clash the next number is tried. Questions asked at the same moment therefore each keep their own number and file.

## What a role hands in: parts of an artifact

A role hands the engine records, reports, evidence, a note of code knowledge and rule proposals with its token. Each kind of artifact has a row in the engine's artifact table (see "The artifact table and its parts" in [engine.md](engine.md)) that names its required parts, and with the new harness the engine takes the artifact only with every part. The parts of a record are fields of its kind: a requirement needs `acceptance` and a link to a decision (`links` holds a `D-` ID), a unit needs `files`, `checkpoint`, `depends_on` and `tests` or `full_suite`, a finding needs `severity`, `where` (or `pin`) and `action`. The idea is the one record whose parts are sections of its `text`: Problem, Who it is for, Success measures, Left out and Risks.

**The note of code knowledge** is Markdown with seven parts in this order, each a `## ` heading: Purpose and users, Main parts and flows, Build test and run, Conventions, Traps, Proposed behaviours and Coverage. An entry is a `### <name>` heading, unique in its part, with a `Files:` line of backticked paths. A proposed behaviour adds `Pinned by:` (a test, or `none`). A Coverage entry is named by one path and adds `Read:` (`deeply`, `skimmed` or `left out`). The engine keeps the git object id of each file of each entry in `code/<repo>.files.toml` beside the note in the space, and marks an entry stale when a file of it has no id, is gone or has another id.

## Notes for the engine document

These behaviours are built and tested; `docs/engine.md` is to carry them.

- **`bf checkpoint sync`** runs only the command checks that are switched on, as the close does. A check the human switched off is left out, in the sync, in `--resolved` and in the resolver's report. The answer lists the left-out checks in `skipped_checks`.
- **Engine lock.** `bf unit start`, `bf unit land`, `bf checkpoint close`, `bf checkpoint sync` and the resolver's report on an open sync (`bf report <K>`) take a project-wide lock (`.bf/engine.lock`, in the project's `.bf/` folder, not in a file of the state folder) for the whole command. A second one started meanwhile waits its turn, up to three minutes (`BF_LOCK_WAIT_MS` sets the wait in milliseconds), so two units started in one message both go through; only when the wait passes is it refused, cleanly, with "another engine command is running and did not finish in time", and it changes nothing. Numbered records (findings, and records put without an ID) are created with `create_new` and the next number is taken again when another command took the one chosen, so none is lost. The role-token file is changed under its own lock (`.bf/tokens.lock`), and every change to the head that is not an append (where the main branch stands, as `bf checkpoint close`, `bf checkpoint sync`, `bf repo add` and `bf init` record it, and the accepted policy's hash) goes through one function that takes the log's lock, reads the head, changes it and writes it back. A landing whose merge fails puts the checkpoint's working copy back to the tip it had before (`merge --abort`, then `reset --hard`), and only a real conflict is reported as a conflict.
- **`bf doctor`** has a check `checkpoint working copies`: it reports an open checkpoint's working copy that holds changes nobody committed (a sync that is open on purpose is not reported).
- **Role tokens.** The token of a builder, reviewer or verifier stays the same while its unit is held by an open question, until a report spends it.

## Files the engine writes

These are not put with `bf record put`.

### `factory/config.toml`

```toml
project = "myproject"
project_id = "3f9c1a7e5b2d4c60"   # names the state folder outside the project
main_branch = "main"
branch_prefix = "bf/"
```

### `factory/workspace.toml`

Present in a workspace only (see `docs/engine.md`, "Workspaces"). One table per code repository:

```toml
[[repo]]
name = "app"            # letters, digits, - and _
path = "../app"         # absolute, or relative to the workspace folder
main_branch = "main"
```

The log head, kept outside the project, records for each repository the branch watched and the commit the engine last put there or the human accepted; an edit of this file cannot move the watch (`bf doctor` shows the difference, `bf head accept` takes it).

### `factory/checks.json`

A mirror of the project default of the named checks: `{"off": {"<check>": "<reason>"}}`. The run log is the truth; `bf checks set` rewrites the file, and `bf doctor` compares it with the log and reports a missing or differing file.

### `factory/policy.toml`

Only the human edits it. The guard keeps agents away from it.

| Section | Keys | Meaning |
|---|---|---|
| `[limits]` | `max_rounds`, `idle_minutes`, `max_attempts`, `checkpoint_reviews` | Review rounds before parking (3); idle time before a running unit is reported idle (60); a unit is never parked for it; failing check runs and blocked reports in a row before parking (10); reviews a checkpoint may have before it parks with a high or medium finding still open (3) |
| `[tiers]`, `[efforts]` | `conductor`, `designer`, `amender`, `advisor`, `builder`, `reviewer`, `checkpoint_reviewer`, `verifier`, `fix_designer`, `knowledge_writer`, `rule_proposer` | The tier (`cheap`, `standard`, `strong`) and the effort (`low`, `medium`, `high`) of each kind of work; a model may also be named outright for a harness in a `[models.<kind>]` table |
| `[rules]` | `note_bytes` | The size in bytes above which a rule section carries a fixed line with its size and layers (8000) |
| `[context]` | `max_share`, `max_age_seconds` | The share of the context window a conductor's session may fill before the hook adds a note (40 percent), and how old a saved share may be before it is ignored (900 seconds) |
| `[budget]` | `cap`, `unit`, `unknown_limit` | Spending cap (0 = none), its unit, and how many unknown costs a space with a cap may count before it is held (5; it holds nothing in a space with no cap) |
| `[review]` | `required` | A unit needs a clean review before landing |
| `[repo]` | `sync` | How a code repository's main branch is brought in from its remote: `"auto"` (the engine does it with `bf repo sync` when a stage needs the newer commit, default) or `"ask"` (the human's word is taken once, then as `auto`). Any other word reads as `ask`; `bf doctor` and `bf policy diff` name it |
| `[targets]` | `plan_wave_width`, `unit_estimate`, `amendment_units` | The human's standing targets of the space, each a whole number of 1 or more. A plan must have at least `plan_wave_width` units to a wave, no unit with an `estimate` above `unit_estimate`, and an amendment may add, change or remove at most `amendment_units` units. `bf plan check`, the plan gate and `bf amend approve` refuse a plan that misses one. A key that is not one of the three, or a value that is not a whole number above zero, is refused when the file is accepted. Nothing is set by default |
| `[ledger]` | `kinds` | Which record kinds the ledger holds to account |
| `[evidence]` | `tail_bytes`, `max_attach_bytes` | Output kept in a receipt; attachment size limit |
| `[human]` | `sessions`, `approval_words`, `refusal_words`, `transcript_root`, `transcript_match`, `name_same_wait` | Session ids that count as the human's own (empty means any); two word lists that only add a caution beside a decision (English, German, French and Spanish by default), never a refusal; where the harness keeps transcripts (`~/.claude/projects`); `soft` (default: the transcript is noted beside each turn) or `strict` (refuse a turn unless the transcript already ends with the prompt); `name_same_wait` (off by default; on, a decision on a gate of the same kind (the merge's go-ahead is one), a checkpoint sync, or a finding of a parked unit's review with the same id, that waits in more than one intent needs the intent's name in the message; the other finding and release paths do not count yet) |
| `[gates]` | `in_order` | Design gates open in order (idea, requirements, ui, architecture, plan) and only with records behind them (default true) |
| `[roles]` | `tokens` | `bf report` needs the one-use token `bf next` handed out (default true) |
| `[exec]` | `path`, `git`, `sandbox`, `network`, `env` | The `PATH` checks run with and the `git` program, captured at `bf init`; whether checks and git run under the system's sandbox where there is one; whether checks may use the network under it (default no); more environment variable names a check may see. Only the human edits them, and a change takes effect when the human accepts it |
| `[guard]` | `allow`, `protected_extra` | `abstain` (default: the guard says nothing about calls it does not deny) or `allow`; more protected paths |

### `factory/receipts/rc-NNNNN.toml`

Written only by `bf evidence`. Sealed with the key in `.bf/key`.

| Field | Meaning |
|---|---|
| `id` | `rc-00001` |
| `type` | `run`, `attach` (outcome met), `fail`, `unreachable`, or `support` (a file with no outcome: settles nothing) |
| `check` | The check's ID |
| `unit` | The unit, when given |
| `command`, `exit` | For a run: the command and its exit code |
| `content_hash` | The content hash the command ran on (defined in engine.md) |
| `output_hash`, `bytes`, `output_tail` | SHA-256 of the full output, its length, and the last bytes of it |
| `file_hash`, `file_name` | For an attachment: the stored file |
| `reason` | For `fail` and `unreachable`: what the verifier saw or what blocked it; for an `attach` with an outcome, the sentence saying what was looked at |
| `at`, `seconds`, `working_copy` | When, how long, and where |
| `folder` | The folder the command ran in, relative to the project root |
| `folders`, `runs` | For a check run in several repository copies of a checkpoint: the copies, and the receipt of the run in each. The receipt is at the checkpoint's content and its `exit` is 0 only when each run passed. An older receipt without them is valid |
| `program` | The program that ran the command (`/bin/sh`) |
| `sandbox` | `sandbox-exec` if the command ran in the sandbox, `none` if it did not |
| `check_hash` | The hash of the check record at the time; if the record changes, the receipt stops counting |
| `seal` | HMAC over the key and the fields above |

A receipt counts only if its seal is valid, its exit code is 0 (for a run), and its `content_hash` equals the content now in the working copy being judged.

### `factory/log/events.jsonl`

One event per line, each with `seq`, `at`, `kind`, `prev` and `h` (an HMAC under the key in the state folder). Event kinds: `project.init`, `head.accept`, `policy.accept`, `human.turn`, `human.turn.rejected`, `gate.open`, `gate.approve`, `gate.reject`, `testmode.grant`, `run.start`, `run.stop`, `unit.start`, `unit.report`, `unit.land`, `unit.park`, `unit.release`, `gate.skip`, `page.published`, `map.pushed`, `evidence.run`, `evidence.attach`, `evidence.outcome`, `unit.role-report`, `tokens.reset`, `checkpoint.sync`, `checkpoint.sync.open`, `checkpoint.sync.built`, `checkpoint.sync.reviewed`, `checkpoint.sync.block`, `checkpoint.sync.unblock`, `checkpoint.sync.park`, `checkpoint.sync.release`, `checkpoint.sync.abort`, `checkpoint.close`, `branch.tip`, `question.asked`, `question.answered`, `amend.open`, `amend.narrow`, `amend.revise`, `amend.withdraw`, `amend.approve`, `checks.propose`, `checks.set`, `legal.accept`. This version adds to an intent's log `checks.inherited` (written at most once, when the intent is created, and only if the space's default switches a named check off; it holds the checks that are off, so an intent with no such event starts with every named check on, and the intent's own `checks.set` events, replayed after it, can still switch a check off later; a later change of the space's default changes none of an intent that exists), `link.checked` (written to the log of the linking intent) and, for an intent's own work, `cost.recorded` (the cost of its sessions and of every piece of work done for the intent, except the work of a space, which goes to the workspace log), `message.used` and `session.switched`. The list gives the main kinds and not every one; the events that belong to no intent are in the workspace log, whose kinds engine.md lists. The same form (`seq`, `at`, `kind`, `prev`, `h`) holds for the log of every intent, `factory/spaces/<space>/intents/<intent>/log/events.jsonl`.

A finding of a checkpoint fix review is named `<K>-FF-<round>.<number>`, the round counted over all the fixes of the checkpoint. The id is worked out on replay and not stored with the finding; an older judge or fix event that names `f<round>.<number>` means round `<round>` of the fix open when it was written, and is read as that finding's new id.

The `checkpoint.close` event records the run, the checks that were off and the IDs they left unproven. The ledger and a later run stop judge that checkpoint by this record and name the run, while a close from before these fields existed is judged by the settings of the latest run.

Five events carry the commits the engine leaves branches at, so landing, closing and merging can refuse a branch that was moved outside the engine (TH-8). `unit.start` holds `checkpoint_commit` (the checkpoint branch's commit when the unit started) and, for the first unit of an intent in each repository, `main_base` (the commit of the main branch the intent started from). `unit.land` holds `tip`, the full commit of the checkpoint branch after the merge. `checkpoint.sync` holds `tip` for each repository entry. `checkpoint.close` holds `tips`, a list of `{repo, commit}`. `branch.tip` (`repo`, `id`, `branch`, `commit`) is written only when a branch is made again for a unit or checkpoint that already had a recorded commit. Older events without these fields are not judged.

The note of where each repository's main branch stands is one file for the workspace, `main-note.json` in the state folder (`{"repos": {<repo>: {branch, commit, by}}}`), written under its own lock; `by` names the intent whose merge or sync put the commit there. A note that was never written is read from the intent's head file as before. It is a file of its own, not part of the head file, because an intent's head is rewritten at each append of its log and would write an old note back.

An amendment approval counts only with a human turn recorded after the amendment's latest narrowing or revision; an earlier approval is ignored on replay.

Gates, approvals, test-mode grants and amendments live here, not in record files, so nothing can change them after the fact: a decision is valid only when the replayed log accepts it. A `gate.approve` counts only if it cites a human turn recorded after the gate opened and not used before, with a quote that is in that turn's text (the turn is not only a question), or is simulated inside a run that holds a test-mode grant (or, for a design gate, a grant waiting for its run).

## Fields, kinds and forms added with spaces and intents

**The plan settings kind.** `plan_settings` has the prefix `PL`, is not a designed part, and its one record is `PL-1`. Its fields are the common `id`, `kind`, `title` and `text`, and `heavy_limit` (integer, at least 1, required when the plan marks a check heavy): the number of heavy checks that may run at once. The ten-minute information line of a long wait is a fixed threshold and not this field.

**New fields of today's kinds.**

| Kind | Field | Type | Meaning |
|---|---|---|---|
| unit | `own_checks`, `own_checks_reason` | list of tables, string | Checks the unit passes in place of the ones every unit must pass (an empty list means none), with the reason. Each entry has a `name` and a `command` |
| unit | `tests` | string | The command that runs the tests the unit's files can affect, in the suite's place |
| unit | `full_suite` | string | The sentence that says why the unit runs the whole suite. A unit holds `tests` or `full_suite`, never both |
| checkpoint | `unit_checks`, `unit_checks_reason` | list of tables, string | The checks for the units of the checkpoint, replacing the run's and the project's, with the reason |
| check | `heavy` | boolean | The check starts devices, containers or a build of the whole product, so it waits for one of the places of the heavy checks |
| check | `needs` | list of strings | The checks that must have passed on the same content before this one runs |
| check | `repos` | `"changed"`, `"checkpoint"` or list of strings | Where the check runs in a checkpoint of several repositories (see the check record above) |

**The link form.** An entry of `links` is an ID of the intent's own records, or `<intent>:<ID>`, which names a designed part of another intent of the same space. Following a link only reads the other intent, and only an approved part can be linked. The engine keeps the hash of the target the link was last checked at in the linking intent's log (`link.checked`) and says when a later read finds another hash. An entry with nothing before the colon or no ID after it is refused when the record is put.

**The id forms.** Record IDs keep the form prefix, dash, number. A space or intent name may not begin with one or two letters, a dash and a digit. A session id is letters, digits and dashes, at most 64 characters. A repository name is letters, digits, dashes and underscores, at most 64 characters and never starts with a dot.

**Context in data.** Every `--json` output that prints data carries the fields `space` and `intent`. Events of the workspace log that concern a space or an intent (the creations, archivings and unarchivings, the acceptances, the rule decisions and `cost.recorded`) carry `space` and, where they concern one, `intent`. Four kinds are the exceptions: `human.turn.rejected` holds only the reason and the text (and, like `human.turn`, the `spool` id and the `typed_at` time the hook wrote it with) and carries no `space` (and `human.turn` carries `space` and `intent` empty for a session in no space or a message with no session id); `message.used` holds only the turn, the decision, the thing and the hash; `session.switched` holds the session, the places it moved from and to, and the log and number of the message, and no top-level `space`; and `intent.current.set` carries `space` and `intent` as null when it sets no current intent.

## Old projects

A project made before spaces and intents keeps working with no migration. Nothing is rewritten: a key or a file an old project lacks reads the default below, and the test `docs_run2::the_old_project_section_lists_every_default_of_the_code` reads this section and compares each row of the table with the constants of `bf::policy::defaults` in the code.

- **The flat first intent.** Records, receipts, evidence and the log directly under `factory/` are the intent `first` of the space `default`. The workspace log, `factory/spaces/log/events.jsonl`, is made when the first event of the workspace is written.
- **Defaults (D-57).** A key the accepted policy lacks reads:

| Key | Default |
|---|---|
| `[tiers] fix_designer` and `[efforts] fix_designer` | `strong`, `high` |
| `[tiers] knowledge_writer` and `[efforts] knowledge_writer` | `standard`, `medium` |
| `[tiers] rule_proposer` and `[efforts] rule_proposer` | `strong`, `medium` |
| `[rules] note_bytes` | 8000 |
| `[budget] unknown_limit` | 5 (holds nothing in a space with no cap) |
| `[budget] unit` | `USD` |
| `[human] name_same_wait` | false |

- **Fields added to today's data forms.** `space` and `intent` in `--json` output and in events; the unit fields `own_checks`, `own_checks_reason`, `tests` and `full_suite`; the checkpoint fields `unit_checks` and `unit_checks_reason`; the check fields `heavy`, `needs` and `repos`; the record kind `plan_settings`; the link form `<intent>:<ID>`; and the policy keys in the table above. An old record without them is valid as it stands.
