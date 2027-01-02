---
name: design-page
description: Craft knowledge for writing a free-form design page, an article that a person reads to understand a design before they decide on it. What the reader has to find in it, what is easily missed, what makes it hard to read, what today's tools do and do not do for it, and the brief for a reader who checks it. Load it when a design is to be shown.
---

# Writing a design page

One person reads this page to understand a design and then decide. Write it from what the records say, in your own words. A printout of the records is not a design page.

This is knowledge and no form. Invent the structure, the order, the look and the means of explaining for this design and this reader. A page that could be about any project is not finished.

## What a yes stands on

The page tool checks an article against the data of its gate, and `bf page set gate-NAME <url> --built .bf/pages/NAME` tells the engine which built page that was. Then the article is the page of the gate.

- Build it from the data file that `bf gate open` names, with `data-kit="everything"` on it, publish `index.html`, and record it with `--built`. After every new build publish and record it again: the engine refuses an article built from other data than the gate's, or changed after the build.
- `data-kit="gate"` puts Approve and Reject on it, and for a design also Approve, build later. A press names the round, the data and the built page, so one on an old article, on one that was changed and built again, or on one that was never recorded answers nothing. Such a page runs no script of yours.
- It claims no more than that. A file that is changed at its link after you recorded it still sends its sentence, and whoever writes the code of a page can send any message from it.
- Without `--built` the engine knows nothing of the article. Then the gate's own page is what a yes stands on: build and publish that one too, record its link and never the article's, link it at the top and at the bottom, and say there that a yes covers it and not the article. So it is for a page without the kit.
- The page of a final gate is an article too: load `final-page` for what differs at the end. [kit.md](kit.md) says what it has to show, under "The page of a final gate".
- The yes covers the exact words of the promises, not your sentences. Say so on the article.
- A yes also closes the entries of the open list, but for those that the note with the list names, such as a proposed rule or an entry that waits for a redo. A rule file changed by hand has its question closed, and the change is still not in force. Copy that note to the article and tell the reader about each entry, so that nothing is closed unseen.
- When an answer or a change alters the records after the gate was opened, open the gate again, build the page from the new data file, publish it and record it again. Only then ask. The old page does not hold the changed design, and a yes on it would approve what it shows.
- The page of a gate holds no open question. Ask first, on a question page or in the question box, change the design by the answers, and only then open the gate. When a question comes up while you write the page, stop, look for the others, ask them all in one message, change the design and go on. Do not open the gate while a question that can change the design is open.

Where no page can be published, there is no article to read: show the gate's text in the chat, as the main session's skill says.

## What the reader has to find

In whatever form suits the design:

- What will be different from today, for the people who use the thing and for the reader.
- Each choice of theirs, at the place where it shows its effect: "You chose ten minutes, so a slot that nobody confirms is free again after ten."
- Each choice you made without asking, also while they were away, marked as yours, with the other option and why, so that they can object: "I chose one file for each month. The other way is one large file, which is simpler and slow after a year." Say it once: when your sentence tells the choice, its entry goes behind Exact words (`data-promise="P-31 D-1"`) and not below it in the open.
- How they disagree: they write it into the note of that point and press Reject. An article without a gate has no Reject, so it tells them to type their objection in the chat, such as `Change the reminders: not at night`. The change is made, and only the points it changed come back.
- Each promise they are asked to approve, at the place it belongs to, with its exact words at hand. Take the words from the gate's data file by script and do not retype them.
- What would surprise them.
- The risks, and what holds each one back. Say where nothing does. No promise on the page says more than these risks allow: where one does, change the promise.
- How people use it and how it is built, see the next part.
- What is out of scope, above all what they might expect to be in.
- What changed since their last yes.
- What a yes covers and what it lets go.

Leave out a part that has nothing to say, but for the subjects of the next part. Choices and promises are never cut short. The size of the page follows the size of the change, and a few lines can be enough.

## How people use it and how it is built

A page can read well and still leave out how the code will look, and the reader cannot ask about a gap they do not notice. So look in the records for each of these subjects, and show the thing itself:

- **Who uses it, and their way from start to end:** what they do and what they then see, step by step, with the screen, the command and its output or the call and its answer, also when something goes wrong. Tell the main line of each way and its worst case in one piece and in the open text: a reader who has to put it together from six places has not been told it. The other cases stand in a fold beside it, whose label names each one. The one who runs it is a person too, and their way is the day it stops: what they notice, what they look at first, what they type.
- **Where the code lies:** the folder tree, before beside after where code exists, with what goes where, what each part may use, where a new file would go, and what happens with one that fits nowhere.
- **When a file is split,** and when it is left whole.
- **How the code is written:** a few real lines that show a name, an error, state and a comment, with a word on each. Where an error reaches a person, show also what they read, and say what happens with an error that nobody foresaw.
- **The approach and the patterns:** what each means in general in plain words, then what it does in this job and what it costs. "A queue is a list of jobs that wait for their turn. Here the mails wait in one, so that an order is saved also while the mail server is down."
- **What data is kept:** one real entry, where it lies and how long.
- **How it is tested:** what is tried for real and what is stood in for, with one test as the example.
- **Who reads the code before it counts,** and what waits for the reader's own yes.
- **The order of the work:** what is built first, and what can be used or seen after each step.

This is no list of headings. Tell them where they fit, together or apart, each as deep as this design goes.

- A subject on which the design decides nothing is not left out in silence. One line says so, where the reader would look for it, and says who settles it: "How the code is written is not decided here. The builder decides it." Then they can ask for it. When it matters to them, it is a question, and it is asked before the gate opens. Do not fill the gap with a rule of your own.
- What the records settle in part is shown in part, and the line names the rest: "Which errors end the program is decided, and how they are worded is not."
- A small change stays small. One line can cover several subjects: "The folders, the way the code is written and the kept data stay as they are, and nothing is said about tests."
- "Stays as it is" is a claim. Write it only when a record or the code says so.

## Know what matters before you write

- Read the human's own messages first, then their answers, the promises, the other records and the code. Their messages show what they care about, and the records say what is so. Where you have only a record of an answer, do not write "you said".
- Put in one sentence each: what changes for the users, what the reader gains, what they lose, what they have to judge. If you cannot, read on before you write.
- It is a question when only they can answer it, different answers lead to different work and no text settles it. Then stop writing and ask.
- It is a choice of yours when you settled something that a person could want otherwise.
- After the last page of questions and before you draft the article, hold each choice you plan against their words in the request and in their answers, line by line. Ask all that clashes in one message, never one now and the next later, and pick none of them.
- It is a surprise when they would be annoyed to learn it later: something stops working as before, a way back closes, someone else now decides, or their own answer reaches further than they saw.
- It is a detail when nothing changes for them if they never read it. Keep it within reach and out of the way. How the code is written is not such a detail: they will live with it.
- Leave out how the design came to be, which text was first, how many rounds it took, and praise.

## What is easily missed

- What the texts leave open or hand back: "to be decided", "assumed", "for now", "not proven".
- What gets worse or goes away: an export that drops a column, an old link that stops working, an undo that is gone. Ask of each dropped thing whether they would want it back.
- The time in between: a move of data that runs for hours, old and new side by side, the day of the switch.
- Wrong input, missing rights, the same action twice at once, the empty start.
- An answer of theirs that was carried out only in part.
- Two approved texts that disagree.
- A promise that no sentence of the page carries, a question hidden inside a record, and a choice you made and did not call one.
- What nobody checked, your own work included. Say it at the place itself: what the page says about law, prices or another service is marked "not checked" there, unless a source or an expert stands behind it, and then the page names that.

Where no text says it, write that no text says it. Do not fill the gap with what is likely. Mark what you drew or concluded yourself, such as a sample screen or a piece of advice.

## What makes a page hard to read

- **Records in a row.** Many small items often come down to one choice: thirty lines that rename "slot" to "booking" are one decision. Tell it once, with telling cases, and say whose word settles it: their typed answer, an approved text, or only a note by a session. Check each case against your sentence, and place elsewhere the ones it does not settle.
- **Talking about a thing without showing it.** Put the folders, the list, the lines of code, the screen, old beside new, where the reader judges it. An id, a file name or a link is only the way to more. See "Show the thing" in `.claude/rules/factory.md`.
- **Headings that name a topic.** "Concurrency" tells nothing and "Two people cannot book the same room" tells the point. The headings alone should give the design.
- **Everything equally loud.** What they have to judge and what will surprise them comes first and stands out. Many read on a phone, so the first screen says how much is asked of them.
- **One shape over and over.** Ten look-alike boxes are a list again.
- **Walls of text and stacks of folds.** A fold says what it holds. A fold inside a fold gets lost.
- **Ids and design terms inside a sentence.** An id is never the subject. Give each id a tooltip. A made-up name in a sample screen or in sample data must not look like the id of a record: write order 1041, not F-1041.
- **Words of the machine.** Nothing on a page for them holds a path on a machine or an internal name of a record, such as its file. Say what the record says.
- **A change far from the thing it changes.**
- **Too long.** Every subject is there, and most of it is short. What the reader has to judge stands in the open: ten minutes at most for a small tool, at about 230 words a minute. Count the words of the open part and say its reading time at the top, and beside it the time that the exact words take, because a yes covers them.
  - Behind a fold: whole files, full lists, the rare cases of a way, the longer reasons.
  - Where there is code, one test stands open with its real lines, and one sentence says how things are named, with three real names: `book_slot`, `SlotTaken`, `slots.py`. Of errors and the split into files the decision stands open with a few real lines, and of the tree and the patterns in a sentence or a few lines. A longer example goes behind the fold. When that costs more than the ten minutes, something else gives way.
  - Each choice of yours stands open in one line, with what was chosen and the other option: "My choice: reminders leave between 9 and 20 o'clock, and not at any hour." Only its longer reason goes behind the fold, and no choice is dropped to save words.
  - The label of a fold says what was decided or what is in it, and never only a subject: "Late at night no mail leaves, and why", not "Hours".
  - These never stand in a fold alone: a promise (its sentence is open and the exact words are one press away), what they chose, a risk, an assumption that the design rests on, a "not checked" mark, an undecided point, what is out of scope, what changed since their last yes, and what a yes covers and closes.
  - Say a thing once. A list of surprises names and links them, and does not tell them again.

## Reading in pieces

The reader comes back several times and does not want to read the same thing twice. The page does what this part and the next two say. How it looks is yours. Only a page of a few points, read in one go, needs no read marks, filter or way of moving about.

- The page is made of points. A point is one thought that can be taken in, marked as read and left alone until it changes. Any other text that can change, such as a summary or the list of what changed, is a point too.
- Split a point when the reader could agree with one half and not with the other. Join what cannot be judged alone. Many small promises about one thing, such as how a refund behaves, can be one point.
- Each point has an id that says what it is about. The id stays when the text, the heading or the place changes, and it is never used again for something else.
- Each point carries a read mark and takes a note. Both are kept for the reader on every device, not only in the open window.
- The page opens with only what is unread or changed. A point leaves the moment it is marked as read, with the way to take that back in sight, and one with an unfinished note stays. The page says how many are hidden, one press shows all, and that choice is kept. A note is unfinished while its text is written and not yet finished or sent.
- A press or a link that leads to a point hidden by that choice shows it.

## Finding the way

- Something that stays in sight while they read says where they are and takes them to any part.
- It shows how much is read, and for each part whether it holds something unread or something changed.
- On a phone all of this is there too, without covering the text. The progress stays in sight, and the marks of each part may be one press away.
- A link inside the page leads there, and the reader can get back.

## Changes

A design changes after it was read and after it was approved. This is where trust is lost most easily.

- Apply a change everywhere: the sentence, every other place that says the same, numbers, pictures, headings, the choices it settles. A page that still says the old thing somewhere is worse than none.
- Colour the changed words where they stand in the text, what is new and what is gone, new words underlined and gone words struck out, never by colour alone.
- Each version of the page that they were shown has its own colour and keeps it. A legend near the top names each with its day, as a switch for its marks. Those since their last yes are on and approved ones are off. The colour is never the only sign: the point says "Changed in version 3".
- Only a changed point comes back as unread. When a promise under a point changes, the point has changed, also when your sentence still fits.
- There is one kind of mark, by version. What is new since they last looked is only said in the state of the point, as "Changed again since you read it". On a page of no gate, which has no versions, the marks are against what they last looked at.
- They last looked at a point when they last marked it as read, or else in the version they opened before this one.
- Taking a read mark back keeps the change marks.
- A changed word is never hidden in a closed fold: open the fold, or say on its label that it holds a change.
- Say near the top what changed and lead there. Name what is gone, or nobody notices.
- Do not polish the wording of points that did not change, because the reader would have to check them again.
- An answer they gave stays visible with what it led to, and is told once: where else it matters, link that place.
- A decision that a later version overturned is compared with their last yes, not the last version, and the new sentence must not sound looser than the one they approved.

## An approved design that changes

After a review, an answer, a finding or a guess made while they were away, it goes back to its own article. One design has one article and one link. Never write a page of changes, with old beside new.

- **No promise changes:** run `bf sync`, add it to the same article, build that from the data file of their yes with `--added`, publish it to the same link and record it with `--built`, and the yes stays. An edit that only mends wording goes to the judge first (`bf verdict ask`), and a fix changes none, unless the judge is strict: then every edit is a change. Never keep an addition that they should know for the final page alone.
- **A promise changes:** everything below applies. Settle each edited promise with the judge, open the design gate again under the same name, and edit the same article with the ids of its points kept. Build from the new data file, publish to the same link and record it with `--built`.
- Near the top, your own words say that version N changes what they approved and needs a new yes, and what that yes covers, with each new and each removed promise. Word it so that it stays true after the yes.
- The article stays whole: every part is there and true as of now. Mark the change in your sentences, which are in plain words.
- When a promise under a point changed and your sentence did not, change the sentence, so that the reader sees the change there. Of a sentence that is wholly new, the new one stands open and the old one in a fold.
- Near the top, under a heading of its own, stands one short list: a sentence for each decision, whose decision it was, with a link to the place. A choice of yours is marked as yours, and `data-version="3"` on each names the version in which it came. Write no number of decisions yourself: `data-kit="decisions"` counts those that are shown. Put `key` above it and not `news`, so that there is one list.
- The exact words of a changed promise are one press away at its point. No list of them stands in the open.
- Edits that the judge called a fix change nothing for the reader, such as a renamed file. The kit gives them one line with their number and one fold beside `key`, so write nothing about them.
- A promise that is gone is named as gone at the place it belonged to, with its words shown by `data-item="chg-ID"`. Then Approve on the page, or typed words that are nothing but a yes, cover its removal. With other words the command names it with `--change ID`.
- When the design of their last yes has no article, as from an older version or a page of `build.py`, write the article once, as the design is now, and mark by hand with `<ins>`, `<del>` or `data-was` what changed since that yes.
- One or two promises that change in a few words are asked in the chat (`small-work.md` of the factory skill). The article is brought up to date in the same step, so that it is never older than the design.

## The kit, and what you build yourself

`python3 .claude/skills/factory/page/article.py ARTICLE.html GATE.json --name NAME --out .bf/pages` puts a kit into a copy of your page. GATE.json is the file that `bf gate open` names. Without it you get the marks and notes, and no words of a promise.

The kit is behaviour and no form. It has no layout, asks for no order and changes nothing that you do not mark. Use all of it, some or none, give every part of it your own look, and build your own where yours is better for this reader. [kit.md](kit.md) lists the marks, the places, what is stored and how to restyle.

- **It gives you, where you ask for it:** read marks and notes, only what is unread, a bar with the progress, the buttons of the gate, a place for the reader's report, the parts with what waits in each, the way back, the change marks with one switch, promises that open in their exact words, a fold with everything the data file holds, and tooltips. It saves as this skill asks, and says what is not saved.
- **Publish** with the capability `{"db": {}}`, and every version to the same link and with the same `--name`, or the marks are left behind. Record the link before you hand it over: `bf page set gate-NAME <url> --built .bf/pages/NAME`, or `bf page set NAME <url>` for an article of no gate. In a cloud session a press on a page that is not recorded is not taken.
- **After a Reject** read every line of it: the notes of the points come with it, each with its point. A yes brings none, so read them from the page's database then.
- **An article without a gate,** such as an explanation, may hold questions, answered where they stand and sent with one Done. [kit.md](kit.md) says how, under "Answers and Done".
- **Changes** since they last looked the kit finds by itself, and those since their last yes too, when an article was recorded with `--built` for the round of that yes, also when they typed it in the chat: the engine keeps what stood on it. Mark by hand what it cannot see, with `<ins>`, `<del>` or `data-was`. After any other yes all of it is yours to mark, so keep the text you showed beside the records, outside the folder `records`.
- **Tooltips.** The kit takes them from the gate's data file. For other ids add `--glossary FILE` with what `bf glossary --json` prints. For a page without the kit: `bf glossary --json | python3 .claude/skills/factory/page/ids.py PAGE.html -` after your last edit. For both: the same with `--check`.
- **Without the kit** you owe the reader the three parts above by your own hand. Then keep the marks in the page's database, never save before it has answered, keep a copy in the browser, let the newer value win and never replace a field that is being typed in.
- **The project's look.** When the project has one, take colours, type and logo from its own files. Never guess or redraw a brand. Changed, needs you and risk each keep a colour of their own and a word beside it. Text has a contrast of at least 4.5 to 1, light and dark. The page loads nothing from outside.

What your page cannot do, and says where it matters:

- No control of yours approves or rejects a gate. Only the buttons that the page tool makes do, and yours must never look like them, look like a part of the app, or send their sentence. The kit's tool refuses what it recognises of this, and it does not see what a script puts together.
- A read mark or a note is never their yes. Read them from the database yourself before you ask.
- Where the database cannot be reached, marks stay in that one browser. The kit says so where you place `saved` or the bar, on a phone behind More.

## Before you hand it over

- Look at it on a narrow and on a wide screen, in light and dark, with every fold open once. Nothing scrolls sideways, and every control works by touch and by keyboard.
- Hold each sample of code and data against the ways and the promises on the page. Go through it by hand with the cases the page tells, such as a long stop, because a sample that does something else is read as the design.
- Is no question open, and does each choice of yours say the other option and why?
- Every promise and open entry of the gate's data file has to be on the page. The kit's tool refuses a page that lacks one, when you give it that file. Without the kit, count by script: nobody checks it for you then.
- Have someone read it who wrote neither the page nor the records, because you will believe your own sentences. Give them this brief:
  1. You get the page, the gate page, the promises, the records and the human's messages. Change nothing.
  2. For each statement, also in tables, pictures, options and folds, find the words it rests on. Look hardest at "all", "none", "only", "every", "still" and at numbers.
  3. Report as wrong what those words contradict, as unfounded what no text says, and as weaker what drops a condition that could change a decision. Report as wrong each promise that says more than a risk on the same page allows.
  4. For "you chose" and "you said", find the human's message, or say that there is only a note. Hold each choice of the session against their words in the request and the answers: one that goes against them is wrong and has to be asked. Name each choice that no message of theirs made and that the page does not mark as the session's own, and each question left open.
  5. Open several cases of each group and name those that its sentence does not settle.
  6. Give for each sentence of the request its place on the page, and name each that has none. Look for what else is missing, and for each thing mentioned and not shown.
  7. Name each of these that the page neither shows nor says is undecided: each kind of user's way from start to end, also when something goes wrong; the folder tree and where a new file goes; when a file is split; how the code is written; the patterns, in general and here; the data kept; the tests; who reviews the code; the order of the work. Say too where a sample does something else than the page tells. For each that it calls undecided, look whether a record decides it.
  8. Give for each finding the place, the sentence, the record and its words. Say what you did not check.
  9. Write apart from that a short report for the page. The human reads it: what you checked, found and did not check, with no path on a machine and no internal name of a record.
- Check each finding against its record, ask them in one message all that only they can settle, mend what is right, say why you refuse the rest, and have the mended points read again. After that second reading mend only a wrong claim and what else blocks their decision, have nothing read again, name the rest to them in plain words, and say which mends nobody read. Tell the human what nobody checked.
- Put the last report for the page on it as the reader wrote it, in a text file: `--report FILE`, shown at `data-kit="report"`. One that holds such a path or name goes back to the reader, or stays off the page. Without one `bf page set --built` and `bf gate show` warn. Never write it yourself: neither the tool nor the engine can tell who did.
