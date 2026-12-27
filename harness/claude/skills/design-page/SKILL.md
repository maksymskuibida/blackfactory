---
name: design-page
description: Craft knowledge for writing a free-form design page, an article that a person reads to understand a design before they decide on it. What the reader has to find in it, what is easily missed, what makes it hard to read, what today's tools do and do not do for it, and the brief for a reader who checks it. Load it when a design is to be shown.
---

# Writing a design page

One person reads this page to understand a design and then decide. Write it from what the records say, in your own words. A printout of the records is not a design page.

This is knowledge and no form. Invent the structure, the order, the look and the means of explaining for this design and this reader. A page that could be about any project is not finished.

## What a yes stands on

The engine has no checked article. It knows nothing of a page you write: it does not check it, keep it or compare it.

- Until it does, the article is what the human reads, and the engine's own gate page is what their yes stands on.
- Build and publish the gate page first, from the file that `bf gate open` names, and record its link with `bf page set gate-NAME <url>`. The link you record there is the gate page's, never the article's.
- Link the gate page at the top and at the bottom of the article, and say there that a yes covers that page and not the article.
- Never ask for a yes on the article alone. A gate has its two buttons, Approve and Reject, on the engine's own gate page until the page tool brings them to the article. Say so on the article where it links that page, or ask in the chat and name the gate.
- A yes also closes the entries of the open list on the gate page, but for those that the note there names, such as a proposed rule or an entry that waits for a redo. A rule file changed by hand has its question closed, and the change is still not in force. Copy that note to the article and tell the reader about each entry, so that nothing is closed unseen.
- Where the article and the gate page differ, the gate page counts. Say so on the article.
- When an answer or a change alters the records after the gate was opened, open the gate again, build and publish its page, and record its link again with `bf page set`. Only then update the article and ask. The old page does not hold the changed design, and a yes on it would approve what it shows.
- Ask for no yes while a question that can change the design is open.

Where no page can be published, there is no article to read: show the gate's text in the chat, as the main session's skill says.

## What the reader has to find

In whatever form suits the design:

- What will be different from today, for the people who use the thing and for the reader.
- Each question that only the reader can answer, what each answer leads to, your pick and why. They may always answer otherwise.
- Each promise they are asked to approve, at the place it belongs to, with its exact words at hand. Take the words from the gate's data file by script and do not retype them.
- What would surprise them.
- The risks, and what holds each one back. Say where nothing does.
- How it is built, as far as they want to judge it.
- What is out of scope, above all what they might expect to be in.
- What changed since their last yes.
- What a yes covers and what it lets go.

Leave out a part that has nothing to say. Questions and promises are never cut short. The size of the page follows the size of the change, and a few lines can be enough.

## Know what matters before you write

- Read the human's own messages first, then their answers, the promises, the other records and the code. Their messages show what they care about, and the records say what is so. Where you have only a record of an answer, do not write "you said".
- Put in one sentence each: what changes for the users, what the reader gains, what they lose, what they must decide. If you cannot, read on before you write.
- It is a question when only they can answer it, different answers lead to different work and no text settles it.
- It is a surprise when they would be annoyed to learn it later: something stops working as before, a way back closes, someone else now decides, or their own answer reaches further than they saw.
- It is a detail when nothing changes for them if they never read it. Keep it within reach and out of the way.
- Leave out how the design came to be, which text was first, how many rounds it took, and praise.

## What is easily missed

- What the texts leave open or hand back: "to be decided", "assumed", "for now", "not proven".
- What gets worse or goes away: an export that drops a column, an old link that stops working, an undo that is gone. Ask of each dropped thing whether they would want it back.
- The time in between: a move of data that runs for hours, old and new side by side, the day of the switch.
- Wrong input, missing rights, the same action twice at once, the empty start.
- An answer of theirs that was carried out only in part.
- Two approved texts that disagree.
- A promise that no sentence of the page carries, and a question hidden inside a record.
- What nobody checked, your own work included.

Where no text says it, write that no text says it. Do not fill the gap with what is likely. Mark what you drew or concluded yourself, such as a sample screen or a piece of advice.

## What makes a page hard to read

- **Records in a row.** Many small items often come down to one choice: thirty lines that rename "slot" to "booking" are one decision. Tell it once, with telling cases, and say whose word settles it: their typed answer, an approved text, or only a note by a session. Check each case against your sentence, and place elsewhere the ones it does not settle.
- **Talking about a thing without showing it.** Put the folders, the list, the lines of code, the screen, old beside new, where the reader judges it. An id, a file name or a link is only the way to more. See "Show the thing" in `.claude/rules/factory.md`.
- **Headings that name a topic.** "Concurrency" tells nothing and "Two people cannot book the same room" tells the point. The headings alone should give the design.
- **Everything equally loud.** What needs the reader and what will surprise them comes first and stands out. Many read on a phone, so the first screen says how much is asked of them.
- **One shape over and over.** Ten look-alike boxes are a list again.
- **Walls of text and stacks of folds.** A fold says what it holds. A fold inside a fold gets lost.
- **Ids and design terms inside a sentence.** An id is never the subject. Give each id a tooltip.
- **A change far from the thing it changes.**
- **Too long.** At about 230 words a minute, is the reading time worth what the change is?

## Reading in pieces

The reader comes back several times and does not want to read the same thing twice. The page does what this part and the next two say. How it looks is yours. Only a page of a few points, read in one go, needs no read marks, filter or way of moving about.

- The page is made of points. A point is one thought that can be taken in, marked as read and left alone until it changes. Any other text that can change, such as a summary or the list of what changed, is a point too.
- Split a point when the reader could agree with one half and not with the other. Join what cannot be judged alone. Many small promises about one thing, such as how a refund behaves, can be one point.
- Each point has an id that says what it is about. The id stays when the text, the heading or the place changes, and it is never used again for something else.
- Each point carries a read mark and takes a note. Both are kept for the reader on every device, not only in the open window.
- The reader can show only what is unread. A point then leaves the moment it is marked as read, and one with an unfinished note stays. A note is unfinished while its text is written and not yet finished or sent.
- A press or a link that leads to a point hidden by that choice shows it, also a read point with an open question.

## Finding the way

- Something that stays in sight while they read says where they are and takes them to any part.
- It shows the progress: how much is read and how many questions are open.
- It shows for each part whether it holds something unread, something changed or something that waits for them.
- One press leads to the next open question. A question is open until its answer is sent, and a picked answer that is not sent is shown as such.
- On a phone all of this is there too, without covering the text. Progress and the next question stay in sight, and the marks of each part may be one press away.
- A link inside the page leads there, and the reader can get back.

## Changes

A design changes after it was read and after it was approved. This is where trust is lost most easily.

- Apply a change everywhere: the sentence, every other place that says the same, numbers, pictures, headings, the questions it settles. A page that still says the old thing somewhere is worse than none.
- Colour the changed words where they stand in the text, what is new and what is gone, with a word or a sign beside them, never by colour alone.
- The reader has a switch that turns these marks off.
- Only a changed point comes back as unread. When a promise under a point changes, the point has changed, also when your sentence still fits.
- What differs since their last yes and what is new since they last looked are two kinds of change, and they do not look alike. Words changed in both ways say both, and neither mark is lost.
- They last looked at a point when they last marked it as read, or else in the version they opened before this one.
- Taking a read mark back keeps the change marks.
- A changed word is never hidden in a closed fold: open the fold, or say on its label that it holds a change.
- When a question or its options change, drop the old pick that was not sent, and tell the reader what it was.
- Say near the top what changed and lead there. Name what is gone, or nobody notices.
- Do not polish the wording of points that did not change, because the reader would have to check them again.
- An answer they gave stays visible with what it led to.

## What you build yourself

The page tool builds the gate page and does not yet give an article any of the three parts above. So you write them, keep them small, and test them before you hand the page over.

- **Read marks and notes.** Publish the article with the capability `{"db": {}}` and keep them in the artifact's database. A mark keeps the text of its point as the reader saw it, with the words of the promises in it, so that a change of either brings the point back and what changed can be coloured. Keep the same for the version they last opened. Publish every version to the same link, or the marks are left behind.
- **Saving.** Keep a copy in the browser, never save before the database has answered, let the newer value win, never replace a field that is being typed in, and say on the page what is not saved.
- **Answers.** They answer where the question stands, with the thing in question in front of them, and what they picked and typed is kept at once. One press sends all of it, says what is still open and does not refuse because of that. It needs `{"db": {}, "comments": {}}` and follows what `questions.md` of the factory skill says for a page of your own. What they send counts like their words in the chat, but for a gate. Never show your pick as already chosen, and never send an answer they did not give.
- **Changes since their last yes.** Nothing keeps an article for you. Keep the text you showed for each yes beside the records, outside the folder `records`, and compare with it.
- **Tooltips.** `bf glossary --json | python3 .claude/skills/factory/page/ids.py PAGE.html -` after your last edit, then the same with `--check`.
- **The project's look.** When the project has one, take colours, type and logo from its own files. Never guess or redraw a brand. Changed, needs you and risk each keep a colour of their own and a word beside it. Text has a contrast of at least 4.5 to 1, light and dark. The page loads nothing from outside.

What your page cannot do, and says where it matters:

- No control on it approves or rejects a gate. The page tool's buttons on the gate page do, and yours must never look like them or send their sentence.
- Some questions are not answered on a page: those that `questions.md` keeps off it, such as a change approved by id or two texts that contradict each other. Show them here and ask them in the chat.
- A read mark or a note is never their word, and a stored pick is no answer until they send it. Read them from the database yourself before you ask.
- Where the database cannot be reached, marks stay in that one browser.

## Before you hand it over

- Look at it on a narrow and on a wide screen, in light and dark, with every fold open once. Nothing scrolls sideways, and every control works by touch and by keyboard.
- Can each question be answered from what stands beside it?
- Count by script, against the gate's data file, that every promise, question and open entry is on the page. The engine does not check this for you.
- Have someone read it who wrote neither the page nor the records, because you will believe your own sentences. Give them this brief:
  1. You get the page, the gate page, the promises, the records and the human's messages. Change nothing.
  2. For each statement, also in tables, pictures, options and folds, find the words it rests on. Look hardest at "all", "none", "only", "every", "still" and at numbers.
  3. Report as wrong what those words contradict, as unfounded what no text says, and as weaker what drops a condition that could change a decision.
  4. For "you chose" and "you said", find the human's message, or say that there is only a note.
  5. Open several cases of each group and name those that its sentence does not settle.
  6. Look for what is missing, and for each thing mentioned and not shown.
  7. Give for each finding the place, the sentence, the record and its words. Say what you did not check.
- Check each finding against its record, mend what is right, say why you refuse the rest, and have the mended points read again. Tell the human what nobody checked.
