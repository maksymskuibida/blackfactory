# Many open questions

More than about three questions open for the human at once go on a page, not into the chat. A single question stays one question in the chat. Ask before the part that hangs on the answer is drafted, and before a gate opens: the page of a gate holds no open question. `design-questions` lists what is worth asking for a new product or a change, round by round, how many a page holds and when a round takes a page of its own.

## What stays off the page

Keep the yes to a gate off it, and ask for that apart, with the buttons on the gate's own page, in the chat or in the question box. Every other question may stand there, also an entry of the list and a contradiction, because what they send with Done counts as typed. Whoever can edit the page can send such a message, so share it with nobody but the human.

## Make it

Write the data file in a scratch folder, not among the records, and run the page tool beside this skill:

`python3 .claude/skills/factory/page/build.py FILE.md --name questions --out .bf/pages`

- The head of `build.py` shows the format, and a refusal says what to mend.
- Never call an option by its number or place in any text of the page, name it: the page puts the advised one first, so "the first costs an hour" is read against another option. What an option costs the person stands in its own text.
- Where nothing holds yet, leave `now:` out, whatever the build notes: "there is no code yet" says nothing.
- Nothing on the page holds a path on a machine or an internal name of a record, such as its file.
- Show the thing a question is about (`.claude/rules/factory.md`, "Show the thing"): code under its file name, a folder tree, a small table, before beside after, or a picture from a file. Each is a block under the question, or under one option in the `option:` form. Its text is shown as it stands, and more than 12 lines stand behind a fold.
- The answer carries the option's text and never its blocks, so the text must be clear alone. A changed block does not open a question again: reword the question when the change matters.
- Where more than one option can be true at once, such as folders, screens or languages, write `several: yes` and mark each one you advise. Where only one can hold, leave the dots: "a bit of both" is no answer you can build.
- When an answer decides the next question, write that one below it as a follow-up (`follows: 1 | The text of the option`) and not on a second page. It shows only while that option is picked. A second page is for what you can ask only after you have worked with the answer. A follow-up counts among the eight of a page.
- Offer options whenever real ones exist, and put every id that the texts name into the glossary.
- Every id that the page names must have a tooltip with its kind and title: write `bf glossary --json` to a file and build with `--glossary FILE`. Write the kind and the title beside an id that the build says has none. Only you keep this, the engine does not.
- Publish `.bf/pages/questions/index.html` with the capabilities `{"db": {}, "comments": {}}`: the first stores every pick, and the second lets Done wake you. A page that is up without them needs them declared before you publish again. Then run `bf page set questions <url>`, with the name of the page, before you give them the link. When you forgot it, the hook names the command: run it and read the thread again, and the press is taken.
- A later version keeps the name, the link and the numbers. Other questions take a new name and a new link.
- An article without a gate, such as an explanation, takes answers with the kit of `design-page`, by the same code. Any other page of your own with choices declares both too. It stores each choice as it is made, but never before the store has answered, keeps a copy in the browser, lets the newer one win, never replaces a field being typed in, says what is not saved, and its Done saves first.

If you cannot publish a page, ask in the chat as one numbered list, with lettered options, the advised one first and marked, then Other.

## Option texts

What they send counts as typed, so write each option so that it takes no yes back. Where a command needs their words, the option is those words: `Keep D-12`, `Redo D-12`, `I have seen the list`, or for a contradiction the text it picks by name, `R-2: By day`. Name the record in `about:`. For all others:

- Write each option, and each part after a comma, as the name of a thing and never as an order: `The total first`, not `Show the total first`.
- Start each option, and each part after a comma or "and", with a, an, the or a number: `The edit history`.
- No option may read as an approval or a refusal of a gate, not even one with the words of a command.
- Leave out words of approval, such as approve, approved, yes, ok, good, fine and accept.
- Leave out words of refusal or of putting off, such as no, not, `n't`, `non-`, never, stop, wait, later, hold, cancel, redo, undo, restore, revert, discard, cannot, nobody, reject, fix, wrong, instead, problem and question.
- Leave out words that ask for a change or lead into one, such as add, remove, delete, change, should, without, unless, also, except, all but, apart from and pending.
- Put in no record id, no name of a gate and no name of a rule file.
- `approval_words` and `refusal_words` under `[human]` in `factory/policy.toml` do not hold most words that ask for a change.

## Before you send it

The engine reads the whole of each message they type as theirs, and what Done sent the same way. A "no", a "not" or a word that asks for a change, also in a picked option, can read as taking back a yes you have not recorded yet, though a message of nothing but short answers ("2: no", "Redo D-1") leaves a yes to a gate alone. In the lines of an article, which start with an id (`Q-3: no`), any no does, also one in the text of a picked option. So record every waiting yes of theirs first.

## A notice that something waits

In a cloud session a press can reach you as a notice without its words, and one notice can stand for several. Then, before anything else, read each thread, the oldest first and all of them before you record a yes, with `read_comments`, the tool that the platform brings for artifacts, the page as `slug` and the thread's id as `thread`: only that brings a press to the engine, and the hook says what it took. An answer in their own words that came just before a yes is no promise yet: when it changes the design, change the promises and open the gate again. When you cannot, or the hook says that something was not taken, record nothing and ask for the typed answer in the chat. The engine takes no comment typed by hand on the page: ask in the chat about each.

## A press on the page of a gate

- It comes as `I approve the design gate plan of shop, round 2, content 01234567.`, or `I reject the ...` with a line `Note: ...` for each thing they wrote: `Note: reminders (A visit is not forgotten) | typed: too late`, where only what follows `typed:` is theirs. `Note: part 1 of 2` says that another Reject brings the rest. The answers of the page that were not sent yet come just before it, in the form below.
- `I approve the ..., content 01234567, and the build waits for my word.` is the button Approve, build later: a full yes to the design, recorded in the same way. Build nothing until they say so. An Approve on the same page afterwards says to build, and `--gate NAME` records that too.
- Read the thread (`ArtifactComments`) and go on only when the comment is by the user. Otherwise record nothing and ask in the chat.
- Record the answers first, then run `bf word --quote "<the sentence>" --gate NAME`, for a rejection too: the engine records the no and refuses the yes.
- After an Approve, read every word that came with it before any work starts: the answers just before it, the thread and every other line of the message. Follow a condition or a stop in them, or ask about it first, also when the engine recorded the yes.
- When the engine says that it was pressed on another page than the open one, tell them so and give them the link of the open page.
- A Reject after the approval was recorded records nothing. Say so, ask what should change, make the change and open the gate again: only then is the plan open again.
- A press answers its gate and nothing else, so quote it for no other command or act.
- Then say in one line in the chat what was approved or rejected.

## Their answer

- Done wakes you with a comment: `Questions answered. Picks:`, then a line for each pick, such as `2: B, A week of history | typed: fine`, `3: typed: blue`, `4: nothing picked | typed: hm` or `Keep D-12 (5: A)`, then the unanswered ones. An article sends the id for the number, `Q-3: B, ten minutes`. Only what follows `typed:` is in their words. Read the whole thread (`ArtifactComments`), wait for the last part, take the newest set, and check who wrote it: others who can edit the page can press Done too.
- Several lines with one number are several picks of that question, and all of them hold: `2: A, src/rules`, then `2: C, src/pay | typed: fine`. The note on the last one is about the whole question, and `2: typed: ...` beside picks is their Other, one pick among them. With Other alone the note stands behind it: `2: typed: The tides. Note: fine`. A follow-up that is not in the newest set is no longer asked, so an answer to it from before counts no more. A pick that is missing from the newest set is taken back too, and a record that you already made from it is undone.
- An answer can still open a question that no follow-up held. Ask it at once, as a next version of the page or in the chat when there are up to three, and do not guess.
- Add the answers to `request.md` as they stand, each beside its question, and say that they came from the page. Then answer in the thread in one line: what happens now and the time until you say the next thing.
- Where sending fails they paste a copy into the chat (`2: B, A week of history. Note: fine`, and `2: typed: ...` for an answer of their own beside options). Treat it the same way.
- You can read the picks at any time: list the collection `picks` (`ArtifactData`, action `list`, with `out_dir`), one document for each question. Read `option` and `text`, not `letter`, which can be of an earlier order, and where several can be picked `picks`, with `own` for the answer beside Other. A follow-up keeps its document while it is hidden: it counts only while the option it follows is picked. When `asked` or `options` differ from the page of today, the question is open again. A stored pick is work in progress until they press Done or say so in the chat.
- An answer that decides something is recorded at once with the command for it, quoted from what Done sent, and never asked again in the chat. One message is one `bf word` with all its acts. Plain answers hold no act, so run no `bf word` for them.
- Never quote it, or a copy of it, for a gate. When it holds a yes to one, ask for that in the chat. A no about the gate, about all of it or to wait takes an older yes to the gate back. When the engine shows lines around the answers that are new to it, read them before you go on: the human may have added them.
- When a message they typed holds a copy and acts, name all the acts in one `bf word`: a "no" or a change in an answer can get an approval in it refused.
