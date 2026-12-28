# Release notes

The commit that raises the version writes a few plain lines here, under a heading that is exactly `## ` and the version.
The release of that version carries the lines of that section and nothing else.
Write plain lines: the section ends at any line that looks like a heading or starts with a version.

## 0.1.4

- An article that the session wrote can now be the page of a design or look gate, once the page tool has checked it against the data of that gate.
- A final gate still has only the page that the engine's data makes.
- The page tool refuses a checked article that leaves out a promise, a question or an open entry of the gate, and the article holds all of them word for word in a fold.
- A new kit can give an article read marks, notes, a view of only what is unread and marks on what changed since you last looked.
- An article can take answers where its questions stand, and what Done sends counts like words typed in the chat, but never approves a gate.
- The engine reads answers from an article more strictly than those from a question page, and any "no" in one of them takes a yes back.
- A checked article can have the buttons Approve and Reject, and a press on an older build of it, or on one that was never recorded, approves nothing.
- A yes to a design or a look, pressed on the article or on the gate's own page or typed in the chat, keeps the checked article of that round, and the next article marks what is new, changed or gone since.
- When no article was recorded for that round, or what stood on it was not kept, the next article says that there is nothing to compare with.
- An article can show an example to try, in a frame that, tried in Chromium, could not read or press anything of the page, and the page says that nothing done in it is kept or sent.
- An article can show the report of a reader, the engine warns when a checked article has none, and it cannot tell who wrote one.
- Fixed: data of a page could add lines to the message that its buttons send, which the engine read as your words, and copied answers now always say "Note".
- Not proven: no person has yet pressed Approve or Reject on a published checked article, the pages were tried in Chromium only, partly in a local copy of the viewer, and no screen reader was tried, and the frame of an example can still send messages to the page and the app, where the kit acts on none and what the app does with one is not known.

## 0.1.3

- A release now says what is new in it.
- After the upgrade, a session is shown once what you typed and no log holds.
- The page of a gate now has the buttons Approve and Reject, so you can answer a gate where you read it.
- Answers sent with Done on a question page now count like words typed in the chat, and never approve a gate.
- A short "no" beside one question or entry, typed or from the page, no longer takes back your yes to a gate, and a "wait" or a "stop" still does.
- A new skill writes design pages a person can read.
- Questions and options on a question page can now show code, folder trees, tables, before beside after and pictures.
- Not proven: no press on a published gate page has been seen yet, the showing of unrecorded words has not been seen for a line typed while Claude was working, and on macOS only the automatic tests ran, and nobody has used it there by hand.
