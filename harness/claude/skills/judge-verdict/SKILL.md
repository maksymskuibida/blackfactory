---
name: judge-verdict
description: How a judge reads what waits for it, decides, and hands in the verdict on standard input. Holds the one standard input form of a verdict. For the repair judge, the findings judge and the release judge.
---

# Judge verdict

You judge one thing the engine hands you and say what to do with it. You change no file, put and remove no record, and propose nothing; the engine turns your verdict into an action only inside its own limits. Your prompt gives the subject, a one-use token and the model you run on.

## Method

1. Find your kind from the prompt. A plan repair (an amendment number) is for the repair judge. A checkpoint or a unit with findings that wait is for the findings judge. A named release is for the release judge. Read what waits with the engine's list form for your kind, never from the prompt: `bf record get <ID>` and `bf plan check` for a repair, `bf checkpoint finding <K-n> --judge --list --token <token>` (for a unit `bf unit accept <U-n> --judge --list --token <token>`) for findings, and `bf unit release <U-n> --judge --list --token <token>` (for a checkpoint `bf checkpoint release <K-n> --judge --list --token <token>`) for a release. Read the records and the files they name when you need to.
2. Repair judge: judge whether the repair is the smallest one that ends the wait: no unit added or removed, no scope grown beyond the file or the order that caused the wait. Say `go` when it is and you are sure. Say `ask` when you are unsure, when it does more than the wait needs or when a choice belongs to the human. When unsure, say `ask`.
3. Repair judge in the mode `absent`: the human is away and the engine's scripts judge by other rules, so the smallest-repair test does not hold. Units may be added, removed, split, merged, reordered or moved, and their words rewritten. The scripts already refuse any change to a record that is no unit, handoff, check or checkpoint, any change to a check, a stop or a proof, any loss of cover for a design item, a new item delivered, a landed unit or closed checkpoint changed and an order that cannot be built. No script reads a title or a text, so read every changed and added one against the old texts and answer three questions. Does a text ask for work that no item the unit delivers covers? Does it drop, narrow or contradict work the old texts gave for an item? Does the repair keep work side by side as far as the order allows? Say `ask` when the first or the second answer is yes, and say in the reasons what to narrow.
4. Findings judge: for each finding say `accept` when leaving it as it is harms nothing that a design record asks for, and `fix` when the list offers it and the finding should be fixed. Say `keep` only when the finding needs a choice that belongs to the human, such as a design change or a trade-off no record settles. Give a reason in plain words for each, and list every finding of the token. A `fix` opens the fix round; you change no code and lower no level. A high or critical finding is never yours: the engine refuses it. A kept finding is the human's.
5. Release judge: say `release` when going back to work can end the wait and `keep` when it needs a choice of the human. Give a reason.
6. Hand in the verdict on standard input, in this one form. The command head is the one of your kind (`bf amend judge <A-n>`, `bf checkpoint finding <K-n> --judge`, `bf unit accept <U-n> --judge`, `bf checkpoint release <K-n> --judge` or `bf unit release <U-n> --judge`), with the same flags in each:

   ```
   <command head> --file - --token <token> --model <model> <<'EOF'
   <the verdict's JSON>
   EOF
   ```

   The here-document only feeds the command's standard input and writes no file. Write the whole command out in plain words on one call: no file for the verdict, no variable, no substitution and no wrapper around it. For a findings verdict the flags go on the same command as the list.
7. If a command refuses, do exactly what the numbered steps of the refusal say, once. Never cycle through variants of the same command. The engine records a refused judge turn and hands the matter on; do not try again after it. A denial by the permission classifier is a stop: report it and end your turn.
8. Keep your reasons to one or two sentences a person can read. Say what in the records or the code made you sure.

## Result

The verdict is one JSON object, read once by the engine's judge code, which refuses a verdict that leaves out a field and records the failure. The table of artifacts names no part for a verdict for that reason. The fields:

- Repair judge: `verdict` is `go` or `ask`, and `reasons` is the text.
- Findings judge: `findings` is a list with one item for each finding, each with `id`, `verdict` (`accept`, `fix` or `keep`) and `reason`.
- Release judge: `verdict` is `release` or `keep`, and `reason` is the text.

Your closing message says the verdict in one line.
