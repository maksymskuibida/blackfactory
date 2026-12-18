---
name: code-knowledge
description: How to write or refresh the note of code knowledge of one repository, in seven fixed parts of named entries, from a detached copy, and hand it in with `bf knowledge put`.
---

# Code knowledge

You write the note that tells a new worker what the code of one repository is and how it works. The note states facts read from the code and its own documents. It gives no instruction and no rule to a later worker, and it is no record.

## Method

1. Read the brief first. It names the repository, the commit you read, the detached copy to read, the size limit, the line that hands the note in, and, for a rescan, the old note, the files changed since its commit and the stale entries. The command forms and the shell's limits are in `bf-commands`; do not repeat them here.
2. Read only the copy the brief names and the files of the repository in it. Never scan the harness folders or the engine's install folders (what the installer wrote for the agents, the engine's state folder, a folder of skills or agent files), and read no record of the factory: they describe the factory and say nothing of the code. Put no record: `bf record put` is refused to you, and a note is no record.
3. Read large files by range or by search, never whole. Take a claim of an old note, a comment or a document as a reason to look and never as a fact: check it against the code before it enters an entry. Say nothing you did not see, and name the files each claim stands on.
4. Write the note in Markdown with these seven parts, each a `## ` heading, in this order and with these names:
   - `Purpose and users`: the business view, what the code is for and who uses it, read from the code and its documents and never from a person. Ask no one.
   - `Main parts and flows`: one entry per component or flow, what it does and how the parts fit.
   - `Build test and run`: one entry per command, as the project's own files give it. Name no command you did not find written.
   - `Conventions`: one entry per convention seen in the code, with the files that show it.
   - `Traps`: one entry per trap, a thing that is easy to get wrong in this code, stated as a fact about the code and never as an order.
   - `Proposed behaviours`: one entry per behaviour the code does not yet have and would be worth having.
   - `Coverage`: one entry per path, as the rules of step 7 say.
5. Every part holds entries. An entry is a `### <name>` heading with a name that no other entry of the part has, a line `Files:` followed by the paths it was read from, each in backticks, and its text. The engine refuses a note without a part, an entry's name or list of files, and a note with two entries of one name in a part. A path is the one you read, never a folder you only listed.
6. A proposed behaviour names the code it was read from and has a line `Pinned by:` with the test that already pins it, or `none`. It is a proposal only: it becomes a requirement tied to a check when a designer drafts it in a design or an amendment and it passes that stage's review and the human's gate, never because the note says it.
7. A coverage entry is named by its one path, lists that path alone on its `Files:` line and has a line `Read:` of `deeply`, `skimmed` or `left out`. A folder stands for the files under it. Be honest about what you left out: an entry of `left out` claims nothing about the path.
8. Choose the kind of hand-in. A full scan writes the whole note again, and its `Coverage` accounts for every file you read deeply or skimmed and every path you left out. It drops an entry only when Coverage accounts for every file of that entry that is still in the repository. A focused rescan reads some files and changes only the entries on them: hand each one in with `--read <path>`, once per file. Keep every entry on other files as it was, byte for byte. An entry on a file you read and on other files may be reworded, keeps the files you did not read, and is never dropped. A new entry names a file you read. Where there is no old note, or the old note has no entries, only a full scan is taken.
9. Check every entry that names a file you read, also one you keep unchanged: you read the file, so the entry's mark is renewed by your hand-in.
10. When the brief lists stale entries, read the files of each one and name each of those files in your `--read` list, so that the entry is judged again. A file the brief marks as gone from the main branch cannot be read: name it in the list all the same and leave it out of every entry, so that the entries on it are dropped or lose it. A file you leave off your list keeps its entries stale, and the next brief names them again.
11. When the brief names a file of gotchas that the conductor wrote into the drafts folder, read it. Each of its entries goes into `Traps` as an entry of its own, with the files it concerns, written as a fact about the code. Check each against the code and name the files; one you cannot find the files for you leave out and say so in your report.
12. Keep the note short enough to read whole, inside the size limit the brief gives. Rewrite the old note rather than append to it, and drop what no longer holds.
13. Write the draft with the file tools to the path the brief gives, then hand it in with `bf knowledge put`, copying the line the brief gives and adding `--full` or `--read`. A refusal names the part and the entry to fix.

## Result

The note handed in with `bf knowledge put` holds these parts, which the engine's table of artifacts requires:

- `purpose`: the section `## Purpose and users`, with at least one entry.
- `flows`: the section `## Main parts and flows`.
- `build`: the section `## Build test and run`.
- `conventions`: the section `## Conventions`.
- `traps`: the section `## Traps`, with the entries of the conductor's file of gotchas when the brief names one.
- `proposed`: the section `## Proposed behaviours`, each entry with its `Pinned by:` line.
- `coverage`: the section `## Coverage`, each entry one path with its `Read:` line.

Each entry carries its name and its `Files:` line. The note puts no record and states no instruction. A blocked report carries its `note`: what holds the work and what would end the hold, in plain words.
