---
name: code-knowledge
description: Craft knowledge for writing or refreshing a note of what the code of one repository is and how it works, in seven fixed parts of named entries, read from a detached copy. Load it when you want it; nothing here is a rule you must follow.
---

# Code knowledge

You write the note that tells a new worker what the code of one repository is and how it works. The note states facts read from the code and its own documents. It gives no instruction and no rule to a later worker, and it is no design record.

## Method

1. Read your request first. It names the repository, the commit you read, the detached copy to read, the size limit, where the note goes, and, for a rescan, the old note, the files changed since its commit and the entries that may be stale.
2. Read only the copy the request names and the files of the repository in it. Never scan the harness folders or the engine's install folders (what the installer wrote for the agents, the engine's state folder, a folder of skills or agent files), and read no record of the factory: they describe the factory and say nothing of the code.
3. Read large files by range or by search, never whole. Take a claim of an old note, a comment or a document as a reason to look and never as a fact: check it against the code before it enters an entry. Say nothing you did not see, and name the files each claim stands on.
4. Write the note in Markdown with these seven parts, each a `## ` heading, in this order and with these names:
   - `Purpose and users`: the business view, what the code is for and who uses it, read from the code and its documents and never from a person. Ask no one.
   - `Main parts and flows`: one entry per component or flow, what it does and how the parts fit.
   - `Build test and run`: one entry per command, as the project's own files give it. Name no command you did not find written.
   - `Conventions`: one entry per convention seen in the code, with the files that show it.
   - `Traps`: one entry per trap, a thing that is easy to get wrong in this code, stated as a fact about the code and never as an order.
   - `Proposed behaviours`: one entry per behaviour the code does not yet have and would be worth having.
   - `Coverage`: one entry per path, as the rules of step 7 say.
5. Every part holds entries. An entry is a `### <name>` heading with a name that no other entry of the part has, a line `Files:` followed by the paths it was read from, each in backticks, and its text. A note is defective when a part, an entry's name or its list of files is missing, or when two entries of one part share a name. A path is the one you read, never a folder you only listed.
6. A proposed behaviour names the code it was read from and has a line `Pinned by:` with the test that already pins it, or `none`. It is a proposal only: it becomes a requirement tied to a check when a designer drafts it in a design or a change to one and it passes that stage's review and the human's approval, never because the note says it.
7. A coverage entry is named by its one path, lists that path alone on its `Files:` line and has a line `Read:` of `deeply`, `skimmed` or `left out`. A folder stands for the files under it. Be honest about what you left out: an entry of `left out` claims nothing about the path.
8. Choose the kind of scan. A full scan writes the whole note again, and its `Coverage` accounts for every file you read deeply or skimmed and every path you left out. It drops an entry only when Coverage accounts for every file of that entry that is still in the repository. A focused rescan reads some files and changes only the entries on them, and your report lists each file you read. Keep every entry on other files as it was, byte for byte. An entry on a file you read and on other files may be reworded, keeps the files you did not read, and is never dropped. A new entry names a file you read. Where there is no old note, or the old note has no entries, only a full scan makes sense.
9. Check every entry that names a file you read, also one you keep unchanged, and say in your report that you read it again.
10. When your request lists entries that may be stale, read the files of each one and name each of those files in your report, so that the entry is judged again. A file the request marks as gone from the main branch cannot be read: name it all the same and leave it out of every entry, so that the entries on it are dropped or lose it. An entry whose files you leave off your list stays stale.
11. When your request names a file of gotchas, read it. Each of its entries goes into `Traps` as an entry of its own, with the files it concerns, written as a fact about the code. Check each against the code and name the files; one you cannot find the files for you leave out and say so in your report.
12. Keep the note short enough to read whole, inside the size limit your request gives. Rewrite the old note rather than append to it, and drop what no longer holds.
13. Write the draft with the file tools to the path your request gives, and report where it is and which kind of scan it was.

## Result

The note holds these parts:

- `Purpose and users`, with at least one entry.
- `Main parts and flows`.
- `Build test and run`.
- `Conventions`.
- `Traps`, with the entries of the file of gotchas when your request names one.
- `Proposed behaviours`, each entry with its `Pinned by:` line.
- `Coverage`, each entry one path with its `Read:` line.

Each entry carries its name and its `Files:` line. The note states no instruction. A blocked report carries a note: what holds the work and what would end the hold, in plain words.
