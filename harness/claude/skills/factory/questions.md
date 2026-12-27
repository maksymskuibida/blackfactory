# Many open questions

More than about three questions open for the human at once go on one page, not into the chat. A single question stays one question in the chat.

## What stays off the page

Keep off it every question whose answer a command takes with `--quote`: a gate, a change by id, a list entry, a proposed rule, the list as seen, a looser judge, away or back. Keep off contradiction entries too, such as W-1, because their answer must name the picked text. Ask all of these apart, in the question box.

## Make it

Write the data file in a scratch folder, not among the records, and run the page tool beside this skill:

`python3 .claude/skills/factory/page/build.py FILE.md --name questions --out .bf/pages`

- The head of `build.py` shows the format, and a refusal says what to mend.
- Offer options whenever real ones exist, and put every id that the texts name into the glossary. Put the thing a question is about into its `context:` or into the option itself (`.claude/rules/factory.md`, "Show the thing").
- Every id that the page names must have a tooltip with its kind and title: write `bf glossary --json` to a file and build with `--glossary FILE`. Write the kind and the title beside an id that the build says has none. Only you keep this, the engine does not.
- A question page has no code block and drops indentation, so a tree or before and after goes on a design page, or in the chat before the question.
- Publish `.bf/pages/questions/index.html` with the capabilities `{"db": {}, "comments": {}}`: the first stores every pick, and the second lets Done wake you. A page that is up without them needs them declared before you publish again.
- A later version keeps the name, the link and the numbers. Other questions take a new name and a new link.
- A page of your own with choices declares both too. It stores each choice as it is made, but never before the store has answered, keeps a copy in the browser, lets the newer one win, never replaces a field being typed in, says what is not saved, and its Done saves first.

If you cannot publish a page, ask in the chat as one numbered list, with lettered options, the advised one first and marked, then Other.

## Option texts

The engine may take an answer from the page as typed by them, so write each option so that it takes no yes back.

- Write each option, and each part after a comma, as the name of a thing and never as an order: `The total first`, not `Show the total first`.
- Start each option, and each part after a comma or "and", with a, an, the or a number: `The edit history`.
- No option may read as an approval or a refusal of a gate.
- Leave out words of approval, such as approve, approved, yes, ok, good, fine and accept.
- Leave out words of refusal or of putting off, such as no, not, `n't`, `non-`, never, stop, wait, later, hold, cancel, redo, undo, restore, revert, discard, cannot, nobody, reject, fix, wrong, instead, problem and question.
- Leave out words that ask for a change or lead into one, such as add, remove, delete, change, should, without, unless, also, except, all but, apart from and pending.
- Put in no record id, no name of a gate and no name of a rule file.
- `approval_words` and `refusal_words` under `[human]` in `factory/policy.toml` do not hold most words that ask for a change.

## Before you send it

The engine reads the whole of each message they type as theirs, and may read what Done sent the same way. A "no", a "not" or a word that asks for a change, also in a picked option, can read as taking back a yes you have not recorded yet. So record every waiting yes of theirs first.

## Their answer

- Done wakes you with a comment: `Questions answered. Picks:`, then lines such as `2: B, A week of history | typed: fine`, `3: typed: blue` or `4: nothing picked | typed: hm`, then the open ones. Only what follows `typed:` is in their words. Read the whole thread (`ArtifactComments`), wait for the last part, take the newest set, and check who wrote it: others who can edit the page can press Done too.
- Add the answers to `request.md` as they stand, each beside its question, and say that they came from the page. Then answer in the thread in one line.
- Where sending fails they paste a copy into the chat (`2: B, A week of history. Note: fine`). Treat it the same way.
- You can read the picks at any time: list the collection `picks` (`ArtifactData`, action `list`, with `out_dir`), one document for each question. Read `option` and `text`, not `letter`, which can be of an earlier order. When `asked` or `options` differ from the page of today, the question is open again. A stored pick is work in progress until they press Done or say so in the chat.
- An answer from the page is never an approval. When it holds one, ask for the yes in the chat. Plain answers hold no act, so run no `bf word` for them.
- The engine may take Done's message as typed when it starts your turn, and does not when it comes while you work. So never quote it, a picked option or a copy for a gate, the list as seen, keeping a change, a looser judge, away or back.
- When a message they typed holds a copy and acts, name all the acts in one `bf word`: a "no" or a change in an answer can get an approval in it refused.
