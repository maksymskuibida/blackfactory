# The kit of an article

Behaviour for a page you write yourself. Every mark is optional, and what you do not use is not there. You choose the elements, the order, the places and the look.

```
python3 .claude/skills/factory/page/article.py ARTICLE.html GATE.json --name NAME --out .bf/pages [--report FILE] [--added]
```

It writes `.bf/pages/NAME/index.html` to publish, `preview.html` for a look on this machine, and `manifest.json`, which says what was checked. Edit your article and build again, never the built page. A refusal says what to mend. While the page is not finished, `--draft` writes only the preview and prints what is still missing.

## Marks on what you say

| You write | The reader gets |
|---|---|
| `data-point="reminders"` on any element | One thought with a read mark and a note. The id names what it is about and stays when the text changes |
| `data-title="..."` on a point | Its name in lists, else its first heading or first words |
| `data-only-read` on a point | A read mark and no note |
| `data-promise="P-1 P-2"` on a sentence, a row or your own `<button>` | The button Exact words in the row under the point, one for all that the point names. It opens the changed words alone when some changed, with the whole text one press further. On your button it is that button. It takes an entry too: `data-promise="P-31 D-1"` |
| `data-item="D-4"` on an empty element | The entry of the data file, shown there in the open. Where your sentence tells it already, use `data-promise` |
| `data-question="Q-3"` on the element of a question of the data file | Without a gate: a sign that it waits for them, and a stop of "next question" |
| `data-answer="picked"` or `"sent"` on that element | How the question stands, where it is answered elsewhere. Without it the question is open. For a question that is answered here the kit sets it |
| `data-part="Prices"` on a part of the page | A line in the list of parts. The part always stays. Where points of it are hidden, a quiet line says how many, with Show |
| `<ins>`, `<del>`, or `data-was="an hour"` on the new words | New and gone since their last yes, where you mark it yourself. The kit marks the rest, see "Since their last yes" |
| `data-version="2"` on a decision in your list of changes | The kit writes "Version 2" behind it, in the look of that version. The tool prints the number of the page it builds. While that version is off, one line below the list counts its decisions and shows them. It calls a decision approved only when it stood on the approved article with the same words and the same version, so keep the sentence of an old decision as it was. An empty `<span data-kit="decisions"></span>` in the heading writes how many are shown, such as "3 decisions" |
| `data-live` on an element that your script fills | Its words are left out when the kit colours what changed |
| `data-marks` on a link such as `<a href="#prices">` | What waits behind the link: unread or changed |

Points stand beside each other and never inside one another. A drawing is no point: put the `<svg>` inside an element, such as `<figure>`, and mark that. `data-item="Q-3"` on the element of a question shows its words and options from the data file, without anything to press.

## Places

Put `data-kit="..."` on an empty element wherever you want the thing, as often as you want.

- `bar`: the progress, what is not saved, only unread, the switch for changes, the parts, undo and back, in one bar that stays in sight, and on a page with questions also the next one and Done. On a phone the last five are one press away.
- `progress`, `next`, `saved`, `unread`, `changes`, `parts`, `undo`, `back`: each of these alone, to build a bar, a side column or something else of your own.
- `news`: what is changed, new and gone since their last yes, with links, or before there is a yes since they last looked. It is empty when there is nothing. Put it near the top. On a page without it, a line below the first heading names what is gone since that yes.
- `key`: the legend. It shows what the two marks look like, and from the second version on each version with its day and a switch for its marks. Put it near the top. Without it the legend stands beside `news`, else below the first heading.
- `example`: a small page of yours to try, see "An example to try".
- `everything`: a closed fold with the promises, questions and entries of the data file, word for word. A `Who: session ...` line of an entry that is no promise shows in this fold alone. With the data file of a design the tool demands it.
- `cautions`, `promises`, `edits` and `checks`: for the page of a final gate, see "The page of a final gate".
- Inside a point `state`, `read` and `note`: where these stand. A point with none of the three gets one row at its end: its state, Read, Note and Exact words.

**Only what is unread.** The page opens with what is unread or changed, so on the first visit everything is there. A point that is marked as read leaves at once, and one that stands as it was at their last yes counts as seen, with no read mark written. A quiet line in each part says how many are hidden there, so the whole design stays in sight.

- How many are hidden, Show all and the way to take a mark back stay in sight: in the bar, or at the lower edge of the screen on a page without one.
- Never hidden is a point with an unfinished note, an open question, or an entry with `waits: you`, which the engine writes on each entry that a yes does not answer. The same holds for a point that has `gate`, `done`, `everything` or `bar` in it. So put your sentences on what a yes covers beside `gate`.
- When everything is read, the page says so and leads to the buttons. A link or the list of parts opens what it leads to.
- `data-unread-only="off"` on one of the places lets the page open with everything. What the reader chose last comes before that.

## Answers and Done

This is for an article without a gate, such as an explanation. Beside `gate` the tool refuses `answer`, and it refuses the page while a question or a contradiction of the data file is open, and names each. Ask first, on a question page or in the question box, change the design and open the gate again.

The questions stand in a data file of your own, in the shape of the gate's: `{"title": "How sync works", "sections": [{"name": "Open", "items": [{"id": "Q-3", "kind": "question", "text": "How long is a slot held?", "options": "a) five minutes | b) ten minutes [my pick]"}]}]}`.

```
<div data-question="Q-3"><p>Your words about it.</p><div data-kit="answer"></div></div>
<div data-kit="done"></div>
```

- `answer`, on the element with `data-question` or inside it: the question in the exact words of the data file, its options with your pick marked and none chosen, Other, and a text. It takes one question of the data file, or an entry with options, at one place.
- `done`: the button Done, what became of the answers, and a copy to take along where the page cannot send. The bar has it too, and one of the two has to be there.
- It is the code of the question page, so it saves, sends and copies as that does, and the message has the same form with the id in place of the number: `Q-3: B, ten minutes | typed: fine`. The factory skill's `questions.md` says how to read it. Questions that the page only shows are named in it as unanswered.
- The options come from the record: `options: a) five minutes | b) ten minutes [my pick]`. Or write each on a line of its own under `options:`. The tool names a question with no pick. It refuses `(my pick)` and words such as `[recommended]` at the end of an option, a `|` right behind `options:` or behind the last one, `a.` for `a)`, and options parted by commas. Another wrong form can pass, so look at the page.
- You add no script for any of this. The tool puts in what saves and sends.
- What Done sends counts like words typed in the chat. Done never answers a gate, and marks and notes are not in it.
- Publish with `{"db": {}, "comments": {}}`, in a second call that declares them where the tool that publishes files takes none, and share the page with nobody but the human: whoever can edit it can send.
- **Such a page runs nothing of yours but an example to try.** What it sends counts as their words, so the tool refuses a script, a handler such as `onclick`, a `javascript:` address, a page inside the page, a form, and a second button with the words of the kit. Use folds, links and styles, or ask on a question page.
- Leave the place out where a question is asked in the chat, and say so there. The tool refuses it for a question that names a gate, and for an option that says what the buttons of the gate say.

## An example to try

`<div data-kit="example" data-file="try.html" title="Two people take one slot"></div>`

Write the example as a page of its own, with its styles and scripts in it, in a file in the folder of the article. The kit shows it in a frame, also on a page that takes answers, and says below it that nothing done in it is kept or sent.

- The frame lets scripts run and nothing else. In Chromium it was tried that an example cannot read or press anything of the page, send to Claude, reach the database, lead the page away or load from outside, and that no script in it can open a window. No other browser was tried, so open the example on the published page before you hand the link over.
- A link in it leads to a place inside it, `<a href="#end">`, by a script of the kit. The address does not change, so `:target` and `hashchange` do nothing. A link that a script writes and that leads elsewhere does nothing. The reader can still open a link in a new tab from the menu of the browser, and gets the address of the article there.
- It has no storage. A script that asks for `localStorage` stops there, so keep what it needs in a variable. The build names such a file.
- The tool refuses in it what it refuses in an article, and also a form, a frame, a link that leads out of it, `postMessage`, and, beside answers, a button with the words of the kit, such as Done.
- It does not see what a script puts together. A browser lets a frame post messages to the page and to the app around it. The kit acts on none that a script of the example sends, and what the app does with one is not known.
- A script that never ends stops the whole page, and `scrollIntoView` moves the page too, so call it only after a press.
- While the reader is elsewhere on the page, an example does not take the focus, so neither what they type nor an Enter on Send lands in it: `focus()` does nothing then, and a dialog or a popover that a script opens gets the focus only once they press in it. Tried in Chromium with dialogs, popovers, labels, `click()`, `select()`, `reportValidity()` and `autofocus`. If a script finds another way, the kit gives the focus back to a text field, and not to a button.
- What is typed before the focus is back is lost, and the example can read it. One that takes the focus three times a second got a letter now and then. One that does so without pause got a third to a half of the letters typed in a field of the page, and more than half of those typed in another example. So show no example whose script you do not trust.
- To point at an example, to scroll over it or to flick over it with a finger does not open it. A press of the mouse, a tap or Tab leads into that one alone, and what the reader types then is for it, until they leave it. When another example takes the focus meanwhile, the kit gives it back in the same way, also when it was a screen reader that set it there without a press or Tab.
- While the focus is in a field that takes text, the examples are closed, to a screen reader too, and they open when the reader leaves the field. One under the mouse still answers it, with its `:hover` styles and its scrolling, but for the half second after a letter when the mouse lies still. The first press counts, on a touch screen once they have stopped typing for half a second. An example that took the focus by itself before does not answer the mouse until they leave the field, and a press in it takes two. To type in one that called `document.open()` can take three.
- `eval` and `new Function` do not run in it.
- On a page with an example, no other frame that has an address loads later, not even one with `data:`. One with `srcdoc` does.
- Its height is 24rem. Set your own with a rule for `.bf-example`. It has a light ground of its own and does not take your colours.
- Ids in it get no tooltip. When its file changes, its point says so, since the last look and since the last yes, and not what is another in it.

## Approve and Reject

`<div data-kit="gate"></div>`, once, on a page that the tool checked against the data file.

- The article of a design has a third button, Approve, build later: a full yes whose build waits until they say so in the chat. Each yes stands with what it starts. A line of your own in `string.yesStartsDesign:` that says "nothing is built" leaves the third one out.
- The first press says what the yes covers, the second sends. Reject takes a note of its own, and the notes on the points go along, word for word: `Note: reminders (A visit is not forgotten) | typed: too late for me`. Only what follows `typed:` is theirs, and a line end in it becomes a blank. A note on a text that changed since says so, and one that a Reject took along already is not sent again.
- What one comment does not hold goes on in the next, each a Reject by itself with `Note: part 1 of 2`. Read all parts.
- A yes takes no note along, because the engine takes its sentence only alone. The page says how many notes stay.
- The sentence names the round, the content of the data file and this built page. The engine takes it only while this page is the one that `bf page set gate-NAME <url> --built .bf/pages/NAME` recorded last, and only for a press after that. One exception: when the gate had no link yet since it was opened, its first link also takes an older press that was read in the thread of that very page. So publish and record again after each build.
- Publish the page under the article's own title, the one in its `<title>`. When another is named, the artifact service writes that one into the page, and then the page is not the built file.
- The page runs nothing of yours but an example to try, as with answers, and it needs `{"db": {}, "comments": {}}` and the same care about who can edit it. A draft has no buttons.
- It guards against an old article and one that was edited and built again. A file that somebody changes at its link after you recorded it still sends the old sentence, and the engine does not see that.

## The page of a final gate

`bf page set gate-NAME <url> --built .bf/pages/NAME` takes the article of a final gate as that of a design. It has two buttons. These places are written from the data of the gate, each on an empty element. Never type what stands in them.

- `cautions`, in the open: the lines at the top of the engine's own page, such as the security pass, missing receipts or a commit that could not be checked, and each promise that did not pass. A read mark never hides it. Put it near the top.
- `promises`: a fold with all promises, each with what was seen. It stands for a point of each promise.
- `edits` with `data-design="https://..."`, once, inside a point: the link to the article of the design, and under it one fold with the changed words of all edits. You name no edit, because the kit takes each from the data. Each promise that differs from the design as it was approved first has one edit, from that text to the one now, also when the judge called it a fix or it was edited several times. One that is back at its first text has none. One change that several of them share is shown once.
  - Beside it stands one sentence of yours for each decision. The article of the design shows the changes at their place, so this page does not tell them at length again. Its marks are those since the yes before its last one, so earlier changes stand in the fold alone.
  - Where the design has no article, such as an older one or one that was shown on the engine's own page, write `data-design="none"`. Then no link stands there, and each sentence says what was approved and what is so now.
  - The page that the engine writes itself has no such sentences and no link. It shows the changed words of each edit under its reason.
- `checks`: each check with what it proves and its result. The names and commands stand in a fold.

The tool refuses the page while there are edits and `edits` is missing or does not say where the design is, an open entry stands nowhere or in something hidden (show it with `data-item`, a fold is fine), `cautions` is missing or stands in a fold, or a check that failed, that did not run in this verification, or that the verifier asked for and did not get, is not shown. It cannot see whether a sentence tells the decision behind each edit, so it prints the ids: look yourself. It does not ask for `everything`: without it the page carries only the entries that it shows. A question that a record left open is named and not refused.

## Pictures

`<img src="desk.png" alt="...">` with the file in the folder of the article, or below it. The tool puts it into the page, also `<source srcset="desk-dark.png">` in a `<picture>`. It takes png, jpg, gif, webp and svg, at most 2 MB for one and 8 MB together, and refuses a file outside that folder.

## The report of the reader

`<div data-kit="report"></div>` with `--report FILE`: a closed fold with the text of the file, as plain text. The tool refuses the place without a report, and a report without the place. The engine warns while a recorded article has none. Neither can tell who wrote it or whether you changed the page after it.

## Your look

- Everything of the kit stands in the CSS layer `bf-kit`, so every rule of yours wins, also a plain `button { }` or a reset. The parts have the classes of `template/kit.css`.
- Text and lines take your colours. The kit has `--kit-needs`, and `--kit-version-1` to `--kit-version-5` for versions 2 to 6, after which they start again, with `--kit-version-0` for what came before the first one it knows. They are others on a dark page (`data-ground="dark"` on the root, taken from the colour of your text). Without earlier versions new words have `--kit-changed` and gone words are grey. Set them on `:root` where they clash with yours, and keep a contrast of 4.5 to 1.
- A point has `data-state="unread"`, `"changed"` or `"read"`. The page has `data-changes="on"` or `"off"`.
- Other words or another language: `<script type="application/json" id="kit-words">{"read": "Gelesen"}</script>` with the names of `template/kit.json`, and for the answers those of `template/questions.json` behind `ask`, such as `askDone`. The form of what Done sends cannot be changed.
- For a script of yours: `bfKit.go(id)` leads to a point and opens what hides it, `bfKit.state(id)` gives its state, and the document gets the event `bf-kit` after each change.
- Look at the page after you restyle. Nobody checks for you that a change can still be told from its surroundings without its colour.

## What makes a point come back

A point is changed when its words, a picture or a drawing in it, or anything of an entry it names with `data-promise`, `data-question` or `data-item` is another than before. Its place, its look and struck out words do not count, and neither does what a script writes. There is one kind of mark, by version. On a page whose data names no earlier version it is against their last yes, and before there is one against what the reader last marked as read, else the version they opened before this one. When more than half of a point is new, it stands plain with the link How it read before. When your sentence stayed and the exact words changed, the state says so, and Exact words opens the changed ones. When only a picture or a drawing changed, the point says that and does not show where.

## Since their last yes

The engine keeps in git, beside the data file, the manifest of the article that a yes is about: the last one that was recorded with `--built` in that round before the human spoke. It does not matter whether they pressed on the article, on the gate's own page or typed in the chat. The next `bf gate open` names it in the data file, and the tool compares by itself. You pass nothing.

- The new and the gone words of a point are marked where they stand, as `<ins>` and `<del>` are. A point that is mostly new stands plain, with its earlier words in a fold. So does one where a change touches a table or stands right beside one: the kit knows the earlier words and not their cells. The same holds when the last cell or all of a table goes. Only beside an article that was built before 0.1.11 its words can still stand struck out in the text beside it. `data-was` on what stands in each changed cell shows them in place. A new point says that it is new, and a point that is gone is named in `news`.
- **Each version has a colour.** A version is a round whose article you linked, and several builds within one round are one. What is marked comes from one comparison, of the text of their last yes with the text of now, and the versions between them give only the colour, in the text, in an entry shown there and in the exact words. So a word that came and went again since the yes is not shown. Versions since their last yes are on. Approved ones are off, and the switch in the legend shows what came with them, also on points that are hidden. The choice is kept, but not for a later version that gets the same number. A yes that came on the gate's own page or in the chat approves no article. Switching one off brings no old words back.
- The state of a point names the versions, such as Changed in version 3, and so does a word on a press, under the mouse and to a screen reader. The state comes from the hashes of the points, so it holds also where the words cannot show a change. When an entry under the sentence changed, it says Only the exact words changed, in version 3, or Changed in version 3, exact words too, and no other line does. Where nobody can tell with which version a word came, it has the colour of the last one that changed the words of the point. The marks of an approved version come from a comparison of their own, and are laid beside the others.
- The data names the last five versions. What came before them, and after an older yes, is one colour and is called the time before version 4. What a version without a kept text changed counts for the next one. What was changed and changed back since the yes has no mark.
- The state of a point says also Changed again since you read it. Nothing else tells them what is new since they last looked.
- Edits that the judge called a fix change no point: one line near `key` or `news` gives their number, with a fold. Every line under the promise counts there too. Where the article of that yes was built by a version up to 0.1.7, each such edit is shown as a change.
- What you mark by hand stays. The kit reads your point without your `<ins>` and with your `<del>`: where that is what the page of the yes said, your marks tell all of it and nothing is added, and where it is not, only the difference is marked. When less than half fits, the earlier words stand in a fold beside your marks. Your marks take the version of their words. In such a point what came with an approved version is not marked.
- A mark that stood on the page of the yes already is not shown, and the tool names its point: take it out. An `<ins>` around whole points gives way to the marks in each.
- In a drawing or an example no word can be marked, so the point says that something in it changed. An id that changes makes one point gone and another new, so keep the ids.
- **An addition after the yes** that changes no promise: build from the data file of that yes with `--added`. The page has no buttons, and under its first heading and where `gate` stands it says when they approved and with which version this came. It names each point that you reworded or took out where a promise stands. The marks are against the article of the yes, and each link after it whose points say something else is a version. It is refused when a promise differs from the yes, when nothing differs, for a final gate, and when the yes was about no article.
- The tool prints what it marked. When no article was recorded for the round of the last yes, or its manifest is gone, nothing is marked since that yes, and the page says so in one line in `news`, or below the first heading.

## What is stored

In the database of the page, one document for each point, by its id:

- `marks`: `read`, `read_h`, `read_text` and `read_at`, and `note`, `note_done`, `note_sent` and `note_at`. List the collection before you ask the human anything. A note without `note_done` is unfinished. `note_sent` holds the words that a Reject took along. Only Reject sends notes, and neither a mark nor a note is their yes.
- `opened`: the words of the version they opened last and of the one before.
- `picks`: one document for each question that is answered here, as on a question page. `sent` holds the line that Done sent last. Before that a pick is work in progress.
- `view`: whether they chose to see everything.

Keep collections of your own under other names.

## What the tool checks

With the data file of the gate it refuses a page that leaves out what a yes covers or closes. For a design:

- Each promise is tied to a point by `data-promise` or `data-item`. So is each question by `data-question` or `data-item`: an item of the kind `question`, or one with options. The fold with everything does not stand in for that. With the buttons of the gate it also has to be answered: say it in the item with `answer: ten minutes`, or `picked:` for a contradiction, and the page shows it, or turn the item into the choice it became, with `other:` and no `options:`. A contradiction that stood in the records of a moved run at the gate of the move was settled by the yes to that gate, which took its proposal: write the id that the proposal names into `picked:`, because without it the tool counts the item as open. Proposed rules and other entries of the open list stay as they are.
- `data-kit="everything"` is on the page. Each entry of the open list stands there, and with `data-item` also where you want it.
- A promise that is gone since the last yes has its entry in a point, with `<div data-item="chg-P-4"></div>` where the text tells why it went, also when your sentence says it already. The entry says that it is gone and what it said, and Approve on the page then covers the removal. The fold with everything does not stand in for it. Never put it in a part that a style hides, also not only on a phone; a fold is fine.
- What stands in `<template>`, `<noscript>` or `<del>` does not count, nor does a promise or a question tied to an element with nothing in it. When your script fills that element, add `data-item` or a sentence.

It keeps the words of a promise in one place, the data file. It refuses the exact words of a promise (of five words or more) typed anywhere in the article, also in an attribute such as `data-title`, `title` or `alt`, a quotation (`<q>` or `<blockquote>` of three words or more) under `data-promise`, and anything of yours inside an element with `data-item`. A sentence that is nearly a promise is a note: look whether it is an old or a wrong quotation. **A wrong quotation in a sentence of your own is not caught for sure**, so let the button or `data-item` show the exact words, and quote none yourself.

With or without the data file it refuses a link inside the page that leads nowhere, an id used on two points, and what the page would load from outside itself, a file beside it included: by a tag, a style, a drawing or a set of pictures. Only a picture file as above goes in by itself. It prints the points that carry the most promises, and the words that look like ids and have no tooltip.

What it does not see:

- What a style or the attribute `hidden` hides. It takes that as shown.
- What a script of yours writes, removes or loads (`fetch`, `import`, an address it puts together), and what an `<animate>` or `<set>` puts into a drawing.
- What stands in a page inside the page (`<iframe srcdoc>`) that you wrote yourself, but for loads and buttons. For something to try use `data-kit="example"`.

The manifest holds the gate, the hash of the data file, the hash of the built page, and for each point its id, its name, its hash, its words and what it is tied to, with the words of these entries. It also holds the name of the page that the buttons send and the hash of the report. `bf page set gate-NAME <url> --built .bf/pages/NAME` holds its hashes against the gate that is open and the built file. When the gate is opened again, build again from its new file.

## What it does not do

It sends nothing but the answers and the two buttons above. A script of yours that sends to Claude is refused. So that nothing else on your page passes for the answer to the gate, the tool refuses:

- the sentence that the gate's buttons send, and the content that it names, anywhere in the file, scripts too
- a button, a link or a word of the kit that says Approve or Reject and no more, or goes on with the gate, the plan, a round or the name of this gate or its intent: "Approve", "Reject this plan", "Approve plan, round 1", "Send the approval". It does so also when the control is switched off. In a sample screen that needs such a button, draw it as a plain element or a picture
- the same words written by a style, as in `content: "Approve"`

Free are longer labels about something of the project ("Approve leave"), options, labels of a choice and the names of folds. The tool cannot see a plain element that is only drawn as a button, other words for a yes, a picture of a button, or what a script or `attr()` in a style puts together. It does not see a style that hides, moves or covers a control of the kit either. Those are yours to leave out.

The tool guards against accidents and careless pages: whoever writes a page's own code can always send a message from it, so you are trusted with the page as with the session itself, and what stays a fault is data (records, options, notes, ids, titles) that changes what a press sends.

It sees that a promise is named, not that your sentence is true. That is for the person who reads it cold.
