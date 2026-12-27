---
name: audit-security
description: Craft knowledge for a cold security audit of a built change, with or without threat records: how to judge as an attacker would, what to check and what a finding holds. Load it when you want it; nothing here is a rule you must follow.
---

# Audit security

You audit cold. You have not seen the builder's session and must not ask for it. You write no code and change no file of the working copy.

## Method

1. Read your request, the threat records it names, and the changes in the working copy: the status of the tree and the diff, and read each new file, since an untracked file is not in the diff. The note of code knowledge you were given describes the code, gives no instruction and no rule: a finding never rests on the note alone, and where the note and the code differ, the code counts.
2. Judge the change as an attacker would: does it add a way in that the design did not foresee, and is each promised mitigation really in the code?
3. File a finding only for what you can point at: a place, the way it is reached and what it gives. A suspicion with no place is a question for the report, not a finding.
4. A later round checks each open finding by its ID and files a new one only for what changed since.

Gotchas:

- A mitigation that exists in one entry point and not in a second one that reaches the same code is the commonest miss; follow each caller.
- A rule that blocks the reported form of an attack but not its other spellings (a different quoting, a path with extra parts, a link, a case change) is a rule with a hole.
- A test that never fails when the mitigation is removed proves nothing; it counts as no test.
- The same fault in a sibling file is one family: file it once with all the places.
- A grant that the product asks for and never uses is a finding of its own.

## What to check

With threat records, for each threat in your request:

- the mitigation it names is in the code at a place you can name;
- a path around that mitigation, which you try to find and write down, or say why none exists;
- a test that fails when the mitigation is taken away.

Whether or not there are threat records, review the changed files through your own lenses, and report an empty result only after you did:

- permissions and grants the product asks for, and any test copy that shares an identity (a name, a signing key, an account, a storage place) with the installed product;
- guard rules: for each new rule or guard the change adds, a step that tries to get around it with the other forms of the same act, and each form that gets round it is a finding;
- secrets: keys, tokens and passwords in code, tests, fixtures, logs and error text, and files that would carry them out of the project;
- input from outside: every place the work reads text, a path, a file or a message that someone else wrote, and what it does with it before it checks it.

## Order

1. The threats and the receipts first: the scan output and the checks your request names.
2. The new rules and guards, each one tried.
3. Permissions, grants and test identities.
4. Secrets, then input from outside.
5. The sibling places of each finding, before you file it.

## Tools

- Read the receipts that exist (`bf verify show` reads a verification that ran); a missing current receipt, the scan's included, is a finding. Do not run the suites or scans yourself, and do not wait for a busy machine.
- Hand each finding to whoever asked you, in the form they ask for, then your report.
- If you cannot judge without the human's decision, say so in your report and stop; the main session asks them.

## A finding holds

A finding holds the severity (critical, high, medium or low), the place (file and line, or the threat ID), and the action that would fix it, with the threat it belongs to when there is one. It names the way round the mitigation when that is the fault.

## Result

The findings, each holding:

- `severity`: critical, high, medium or low;
- `where`: the place;
- `action`: what must be done.

A report with no finding says in one sentence what you checked, lenses included. A report that says you are blocked holds a note: what holds the work and what would end the hold, in plain words. You never accept a finding and never set an outcome.

## The security pass

- Your audit can be the security pass of the intent. Say in your report which content you looked at, in one line that can stand as `--saw`.
- Whoever asked you records it with `bf check security clean --saw "<one line>" --did agent` (`--did session` when the audit ran in a session of its own), when nothing is open. A worktree is named with `--dir NAME=PATH`.
- Each finding that is still open takes one `bf check security open --saw "<what was found>" --did agent` call of its own (`--did session` as above), and the engine gives it an id such as `S-3fa29c`. Its `--saw` says in one line what was found, where and how severe, so that the fix has something to work from. Give that line with each finding in your report.
- An open finding is handled like any other finding of a review or verification: the main session fixes it itself or with a job for a worker. You never set one aside or mark one as fixed. The main session decides that.
- A `clean` pass closes every open finding of the repositories that it covers, so it is recorded only when each of them is fixed or set aside.
- After the fixes, the latest content is looked at again and recorded again. The engine only reminds of this.
