# Many open questions

More than about three questions open for the human at once go on one page, not into the chat. A single question stays one question in the chat.

## What stays off the page

Keep off it every question whose answer a command takes with `--quote`: a gate, a change by id, a list entry, a proposed rule, the list as seen, a looser judge, away or back. Keep off contradiction entries too, such as W-1, because their answer must name the picked text. Ask all of these apart, in the question box.

## The page

- The questions stand in groups, each with a plain number.
- Each has its context, what the records follow now, your advice with its reason, and one text field.
- A question gives its options whenever real options exist, lettered A, B, C, with the advised one first and marked as advised.
- Every question with options also has the option Other, which has no letter: its copied line is the number and the typed answer, such as `3: blue`.
- No option is preselected.
- With a lettered option picked, the field is "Note (optional)".
- With Other picked, the field is "Answer:" and required.
- A question with no real options to offer is free-form: it has only the field "Answer:", which is required.
- The page counts the answered questions, and a required field counts only once it is filled.
- One button copies, for each answered question, its number, then the picked letter, the text of that option and the note if any, or the typed answer.
- A copied line reads like `2: B, A week of history. Note: fine` or `3: blue`.
- Of what you wrote, the copy holds only the texts of the picked options.
- It holds no question text, no reason, no advice mark and no id of a record, and its one label is `Note:`.
- The same text stands in a box on the page, to select by hand if the button fails.
- No button on it approves anything.
- It asks them to send any approval in a message of its own.

## Option texts

The engine reads a picked text as their words, so write each one so that it takes no yes back.

- Write each option, and each part after a comma, as the name of a thing and never as an order: `The total first`, not `Show the total first`.
- Start each option, and each part after a comma or "and", with a, an, the or a number: `The edit history`.
- No option may read as an approval or a refusal of a gate.
- Leave out words of approval, such as approve, approved, yes, ok, good, fine and accept.
- Leave out words of refusal or of putting off, such as no, not, `n't`, `non-`, never, stop, wait, later, hold, cancel, redo, undo, restore, revert, discard, cannot, nobody, reject, fix, wrong, instead, problem and question.
- Leave out words that ask for a change or lead into one, such as add, remove, delete, change, should, without, unless, also, except, all but, apart from and pending.
- Put in no record id, no name of a gate and no name of a rule file.
- `approval_words` and `refusal_words` under `[human]` in `factory/policy.toml` do not hold most words that ask for a change.

## Before you send it

The engine reads the whole of each message they type as theirs. A "no", a "not" or a word that asks for a change, also in a picked option, can read as taking back a yes you have not recorded yet. So record every waiting yes of theirs first.

## Their answer

- They paste the copied answers into the chat and send them as one typed message.
- Only that typed message is their word. The page never counts as a decision.
- Add the message to `request.md` as it stands, and write each question beside its answer yourself.
- Plain answers hold no act, so run no `bf word` for them: it refuses one that names no act.
- A picked option is never an approval.
- Never quote a copy for a gate, the list as seen, keeping a change, a looser judge, away or back: the engine can take a clean copy with plain numbers when the wrong command is run.
- When the message holds acts all the same, name them all in one `bf word`: a "no" or a change in an answer can get an approval in it refused.

## How to make it

The page tool beside this skill cannot copy answers today, so make a hosted page yourself, such as an artifact. If you cannot, ask in the chat as one numbered list.

- Each question there has the same options, lettered, with the advised one first and marked, then Other.
- They answer by number, with a letter and a note if they like, or in their own words.
- The same questions stay off it, and you read their message the same way.
