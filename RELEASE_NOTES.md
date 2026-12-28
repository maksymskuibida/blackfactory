# Release notes

The commit that raises the version writes a few plain lines here, under a heading that is exactly `## ` and the version.
The release of that version carries the lines of that section and nothing else.
Write plain lines: the section ends at any line that looks like a heading or starts with a version.

## 0.1.4

- A session is now told to bring the harness files in `.claude/` up to date by itself after a new `bf`, and to say so in one line.
- The installer writes over a file only when it is word for word the text of a release, so a file that you changed by hand stays, with the difference shown, until you say to keep or replace it.
- An update that a session runs stops while a verification or a final gate is open, unless you say yes to it.
- `bf next`, `bf status`, `bf doctor` and `bf harness check` now say when a tool call of the session went through without the guard, and where to start the session.
- For a new product Claude is now asked to put questions to you in up to four rounds, each before its part of the design is drafted.
- Claude is now asked to put eight questions at most on a page, to give the questions on the code a page of their own, and to say after each set of your answers what happens now and how long it takes.
- Claude is now asked to ask you, all in one message, about each choice of its own that goes against your words, instead of making it.
- Claude is now asked to keep paths on a machine and internal names of records off the pages you read.
- Claude is now asked to decide in a design how people use the product from start to end and how the code is laid out, written, split and tested, and to show it on the page.
- Once for each project with a code repository you are asked who reviews the code: you all of it, you the paths you name, or agents all of it.
- Until you answer that, every merge waits for your yes, and an answer that agents review all of it is a standing yes to merge when all checks are green, though not to a release or to a weakened check.
- The page of a design or a look gate takes no answer to a question, so Claude is asked to settle the open ones with you before it opens the gate.
- Notes that you wrote on the points of a gate's page or article now go along when you press Reject, each with its point.
- A gate's page and an article now open with only what is unread or changed, one press shows all, and what waits for your answer is never hidden.
- An article that the session wrote can now be the page of a design or look gate, once the page tool has checked it against the data of that gate.
- A final gate still has only the page that the engine's data makes.
- The page tool refuses a checked article that leaves out a promise, a question or an open entry of the gate, and the article holds all of them word for word in a fold.
- A new kit can give an article read marks, notes and marks on what changed since you last looked.
- An article without the buttons of a gate can take answers where its questions stand, and what Done sends counts like words typed in the chat, but never approves a gate.
- The engine reads answers from an article more strictly than those from a question page, and any "no" in one of them takes a yes back.
- A checked article can have the buttons Approve and Reject, unless a question or a contradiction in a record is still open, and a press on an older build of it, or on one that was never recorded, approves nothing.
- A yes to a design or a look, pressed on the article or on the gate's own page or typed in the chat, keeps the checked article of that round, and the next article marks what is new, changed or gone since.
- When no article was recorded for that round, or what stood on it was not kept, the next article says that there is nothing to compare with.
- An article can show an example to try, in a frame that, tried in Chromium, could not read or press anything of the page, and the page says that nothing done in it is kept or sent.
- An article can show the report of a reader, the engine warns when a checked article has none, and it cannot tell who wrote one.
- A press of Approve, Reject or Done now also counts in a cloud session, where it reaches an idle session without its words: the session reads the comment thread of the page, and the engine takes the press from that.
- Fixed: data of a page could add lines to the message that its buttons send, which the engine read as your words, and copied answers now always say "Note".
- Fixed: in 0.1.3, with Claude Code's sandbox on, one `bf status` or `bf next` could leave the guard table unsigned, and then every later call was refused, in new sessions too.
- The way out of that lockout is to turn the sandbox off and run `bf init --name <project>` in your own terminal, in the project's folder.
- With the key in `BF_PROJECT_KEY` the table was signed but numbered from the start again, with the same refusals, and it now goes on from the number of the last one.
- A `bf` that cannot see the project's key no longer writes the guard table, and `bf doctor` now reports an unsigned table as a problem.
- Claude Code's sandbox is not supported beside the harness yet, and the docs no longer recommend it.
- Known limit: a press read from a page's comment thread counts only in a session in which you have typed a message.
- Known limit: a comment that you type on a page by hand is not taken.
- Known limit: the warning about a missing guard stays silent for a session that never works inside the project, and for one in Claude Code's sandbox that was started in a folder below it.
- Not proven: no real press has yet been counted by this build in a live session (the reading from the thread is tested on recorded shapes of real presses only), the pages were tried in Chromium only, partly in a local copy of the viewer, and no screen reader was tried, and the frame of an example can still send messages to the page and the app, where the kit acts on none and what the app does with one is not known.

## 0.1.3

- A release now says what is new in it.
- After the upgrade, a session is shown once what you typed and no log holds.
- The page of a gate now has the buttons Approve and Reject, so you can answer a gate where you read it.
- Answers sent with Done on a question page now count like words typed in the chat, and never approve a gate.
- A short "no" beside one question or entry, typed or from the page, no longer takes back your yes to a gate, and a "wait" or a "stop" still does.
- A new skill writes design pages a person can read.
- Questions and options on a question page can now show code, folder trees, tables, before beside after and pictures.
- Not proven: no press on a published gate page has been seen yet, the showing of unrecorded words has not been seen for a line typed while Claude was working, and on macOS only the automatic tests ran, and nobody has used it there by hand.
