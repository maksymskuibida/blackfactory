# Release notes

The commit that raises the version writes a few plain lines here, under a heading that is exactly `## ` and the version.
The release of that version carries the lines of that section and nothing else.
Write plain lines: the section ends at any line that looks like a heading or starts with a version.

## 0.1.12

Your log and your answers:

- Log lines and receipts that are not committed yet now have a copy that a `git reset --hard`, a forced checkout, a stash or `git clean` leaves alone.
- Nothing comes back by itself: `bf log --bring-back` puts them back, after `git stash pop` when a stash holds them.
- "I have seen the list" closes only what you could read, and the answer names what stays open.
- Your answer to keep an entry counts only for what you were shown or named by its id, and your yes to a change only for what you were shown.
- A security finding that came after the page of the final gate was opened, and is still open, holds your yes back until it is mended or set aside.
- When something changes after you approved a design and no promise changes, words about it can be added to the same page and your yes stays.

Updates and commands:

- An update of the harness alone no longer makes a verification or a security pass old, so commit your own changes before the update.
- The installer makes no `.bak` copy of `settings.json` when your last commit holds that very text.
- A search, a copy or an archive of a folder that holds the engine's keys runs when a plain exclude leaves the keys out, and a refusal of another exclude names the form that works.

Known and not mended:

- A list that an engine up to 0.1.11 printed still counts for keeping an entry and for your yes to a change, also from a session where you typed nothing.
- An engine up to 0.1.11 still calls a verification or a security pass old after an update of the harness.
- An engine up to 0.1.11 does not know that words you said before a bring-back can no longer take a log.
- An engine up to 0.1.11 on the same project still records your yes to a final gate over a finding that you could not see, and then the gate is approved for every engine.
- An engine up to 0.1.11 records a page with added words without checking that no promise changed.
- `bf log --bring-back` brings back log lines and receipts only, not records, the ledger, kept evidence or the outputs of runs.
- After a reset to a commit older than the last one, nothing comes back until that newer commit is checked out again.

## 0.1.11

Your answers:

- A short no counts as a no in more forms now, such as "n", "I disagree.", "Not ready." or "OK, no.", and in the common forms of German, Ukrainian and some other languages. It approves, makes, closes, redoes and sets nothing.
- A complaint such as "Bad idea." or "Too expensive." approves nothing and archives no intent.
- A no that the engine does not know can still pass as a yes. Claude is asked to read your whole message first, and to ask with Yes and No when a short answer could be a no.
- An order that begins with a yes and is otherwise a no, such as "Yes, never.", is taken as a no. Say it in full without the yes: "Never push."
- Fixed: a picked "Yes" to the opposite question, such as "May the plan wait?", approved the plan. It is refused now, with a question that works.
- Fixed: a picked "Later is not ok." set a security finding aside.
- When an entry of the list has the same id as one of your promises, your word closes the entry only after a list or a page had shown it. Otherwise the refusal names both in words.

Pages and the panel:

- The page that the engine writes for a gate puts what to know under "Before you answer", and shows its times in your time zone.
- The page of the final gate says what was found when a security finding is set aside, and who set it aside.
- Fixed: in an article with changes, words of a table that is gone stood struck out in the text beside it. This needs an earlier article that was built with 0.1.11.
- Fixed: the panel could draw nothing, or lose its end, with a very long ledger. It draws fewer items then and says how many are left out, with those that are blocked, failed or wait for you.
- When the ledger cannot be read, the panel and the phone card say so, and no longer that nothing waits.

Fewer wrong refusals of commands:

- The guard lets more ordinary commands through: the help of the engine's own hook commands, an edit by a file pattern that matches no closed file, a checkout that leaves the factory out, and a throwaway state folder for other programs.
- Where it still refuses a checkout or a change of rights over a folder that holds the log, it names a form that works.
- It closes more ways to the key that a line can hide in variables. What it cannot read stands in `docs/engine.md` under the known limits.

Setting up and syncing:

- Fixed: `bf init` in a linked worktree, a submodule or a repository inside a workspace could make a wrong key, or leave a project without one. It makes the right key first now, or refuses before it writes anything.
- `bf doctor` names a project that an earlier `bf init` left half made, on the machine where that happened, but not one in a linked worktree, a submodule or a repository inside a workspace. It also names a key file that fits no log here, and says first to bring the log up to date, because the key may be the newer one. It removes nothing.
- Fixed: with a wrong key, `bf sync` could ask to have good lines on the remote put back. It now says that the key may be the wrong one, or has you asked first whether you changed the key on another machine, before anything is pulled or put back. For the log of a run of the old flow the older text can still come.

## 0.1.10

The panel:

- The panel is one page now. On top stands what this session does now, then what waits for you with its link, the other sessions with the state of each, the ledger, and what the engine knows.
- It draws the words of a ledger that it knows: what happens now and next, a bar for the progress, coloured states, links and folded sections. Any other line stands as it was written.
- A session that works on a job sees its own state first. A text that says something runs is marked as old when its session worked on after it, or after an hour.
- A section draws its first 30 items and a press opens the next ones; past 300 of one file, one line says how many more are in it. What waits for you and what is blocked or failed is always drawn.
- The panel follows an edit of a ledger or of a state within seconds.
- Where you see it: Claude Code draws a pane in the terminal, the desktop app and VS Code. A phone draws no pane, and a cloud session does not show the panel in every session.
- A test session has seen the panel work in a real terminal, and no person has yet. Nobody has seen it in the desktop app, in VS Code or on a phone: there it has passed automatic tests only, so it may look wrong or not open at all.
- For a phone the panel now gives the app a short card in the chat, under the last call that said where the work stands: now, next, the progress, what waits with its link, and the other sessions. Nobody has yet seen whether the app draws it.
- So that you know it on a phone too, Claude is asked to end its turn with one line of where the work stands when you may be reading there.
- A new file of the factory skill, `ledger.md`, tells a session how to say where it stands.
- Fixed: after `/clear` the panel stopped and said "Reading the factory" until you started Claude Code again. It starts again by itself now.
- Fixed: on Linux, as in a cloud session, the panel did not find which session it belongs to, and said that no intent is chosen.
- The installer and `bf harness check` both name an old panel that stays in a project because somebody changed it. That copy wins over the plugin.

Your words:

- In a session that another session started, words that you type there now tie it to your work without the name of the intent, as in an ordinary session.
- In such a session `/human-absent` and `I'm here` no longer send you to the main session: the session records them itself.
- Fixed: a picked "Yes" to a question such as "Approve the plan, and keep the printing?" no longer lets the printing go when the page shows it as gone.
- After a yes to a page, the session is told each promise that went with it, so that you hear of it at once and can have it back.
- A security finding is set aside on your words only when they are newer than the finding and about it, or answer a question about it.
- Fixed: a "No." to "May this finding wait?" set the finding aside. A plain no such as "No." or "Not now." does not do that any more, and a "Yes" to "Shall I fix it now?" does not either.
- Fixed: an answer that you picked, such as "Later" or "No, set it aside", was refused for a finding. It counts now.
- Fixed: a typed "No." alone could make or archive an intent or a space, set a rule or a duty, ask for a redo or switch the away mode. A plain no that the engine knows, such as "No." or "No, thanks.", is refused there now, also in some other languages. A no in words that it does not know, such as "n" or "I disagree.", and a no with more words in it can still be taken for a yes, there and for a finding.
- `bf` now says in words what an entry of its own is, such as "the change of the policy, P-1", because a project can number its promises the same way. A yes reports what it closed in the same words.
- Fixed: `bf next` showed a promise under the title of an edit of the policy when both had the same id.

Pages:

- A question page starts with "Unanswered only" switched on, as "Unread only" does on the page of a design, and it keeps your choice.
- Fixed: in the article of a changed design, the words of a promise that is gone stood twice in its point. They stand there once now, in the entry that says that the promise is gone and what it said.
- Fixed: where several cells of a table had changed, the page of a design put all struck-out words into the first of them. Such a point now stands plain, with its earlier words under How it read before. Words of a last cell or of a whole table that went can still stand struck out in the text beside it.
- Fixed: a line of the ledger with a link that is no https address, or with a picture that is missing, kept the page of a finished work from being built. Such a line stands on the page as text now. Records and promises are read as strictly as before.
- The page of a finished work that the engine writes itself now asks whether you accept the finished work, and says what your yes covers.
- When nobody wrote down what was built, that page says so in a sentence, and `bf gate open` tells the session what to add. An empty part of a page no longer says "0 items".
- When the file of the linked article changed since its link, `bf gate open` says so in one line. Before, the version had no text and nobody said why.

When a work is finished:

- The factory no longer calls a work finished while a worktree that was made for it is still on your disk and nobody listed it. It says that the work is approved and how many worktrees are left, with one command that lists each as gone or as staying.
- That refuses nothing and takes no yes of yours back. A worktree that you had before the work began is only shown.
- New: `bf cleanup add KIND PATH --settle --why "..."` lists a path in one step, as staying when it is still there and as gone when it is not.

Commands:

- A mistyped command is called no command, with the nearest one, and an option that a command does not have is refused with the ones it has. Before, such an option was passed over without a word.
- In a session that works on no intent, `bf progress` names the open intents and what waits for you in each. Before, it printed nothing.
- `bf intent list`, `bf repo list`, `bf audit` and the bare `bf judge mode` only read, and no longer ask for permission once the new harness is installed.
- `bf hooks add` itself now refuses a command that speaks as the human or reaches the engine's own files, also when you type it in a terminal. Before, only the guard of a session did.
- A command that a line hands to `bf` in `--command`, or after `--` of a check or a duty, is judged by `bf` itself now, in the folder where it runs. The guard still refuses one that names a key, and words after `--` that speak as the human. It judges the whole command only when the line sends `bf` to another project than the one of the session.
- `bf doctor` says when the key of a machine, or the variable `BF_PROJECT_KEY`, did not seal the newest line of the log. It is a problem only for a key that is in use.
- `bf doctor` says when your settings files turn Claude Code's sandbox on and `bf` sees no key. The advice is still to leave the sandbox off.
- Fixed: on Linux, `bf doctor` could advise to remove the session file of a session that still runs, in a folder with more than 1000 files.

Setting up and several machines:

- Fixed: a `bf init` that was stopped half-way could leave a project without its key, which every later command only read, or a plain project where you asked for a workspace. A stopped one now leaves no project, and the next `bf init` finishes it. In a linked worktree, a submodule or a repository inside a workspace it can still leave one without its key.
- Fixed: the installer waited for good when a named pipe lay in the folder of the old panel. The pipe is not opened now, and the folder stays.
- Fixed: the installer took out empty folders that you had made in the folder of the old panel. They stay now.
- The guides say how to install the released program without Rust, and what the lines mean that Claude Code prints when you install the panel.
- Two machines that linked different articles in one round of a gate no longer stop at a conflict: `bf sync` keeps the texts of both.
- A machine whose `bf` is from before 0.1.9 does not send the files in `states/`. The harness now says so, once in a session. The machine needs the new harness for that.

## 0.1.9

What you see on the page of a design:

- Each version of a design that you were shown now has a colour of its own.
- New words are underlined and gone words are struck through in the colour of the version that changed them, also in the exact words of a promise.
- Only the difference between what you approved last and what stands there now is marked, so a word that came and went in between is not shown.
- A legend near the top names each version with its day and switches its marks on and off.
- Versions since your last yes start switched on, versions that you approved start switched off, and the page keeps your choice.
- A changed point says in which version it changed, such as "Changed in version 3, exact words too".
- A marked word names its version when you press it, when the mouse is over it and to a screen reader.
- The page knows the last five versions before the one you read, and all that came earlier has one colour, called for example "the time before version 3".
- Of a design that you were shown before this release, only the article that was linked last and the one that you approved last can still be compared, where they were kept.
- The decisions of a version that is switched off are one line with Show in the list of changes.

Examples on a page:

- Fixed: while you wrote a note or an answer, an example that the mouse passed over, or that a finger flicked over, could take all that you typed after.
- Now only a press, a tap or Tab opens an example, and it opens that one alone.
- An example whose script keeps calling the focus to itself can still take some of the letters that you type and read them, and from a third to more than half of them when it does so without pause.
- The page takes the focus back each time but cannot prevent this, so type nothing secret beside an example whose script you do not trust.

The panel is now a plugin of Claude Code that you install once from this public repository, and it is no longer copied into each project. To add it to your account, which also reaches your cloud sessions:

1. Open [claude.ai/customize/plugins](https://claude.ai/customize/plugins).
2. Choose Add, then Add marketplace, and enter this repository as `owner/repo`, the last two parts of its address on GitHub.
3. Add `factory-panel` from it.
4. Turn on "Sync automatically", so that new versions arrive by themselves.
5. Start a new session in your project and type `/factory-panel`.

What to know about the panel:

- Nobody has yet seen the panel in a real app: it has passed automatic tests only, so it may look wrong or not open at all, and the factory works without it.
- To install it on one computer only, run the line that the installer prints at its end.
- If a project has the old copy of the panel in `.claude/skills/factory-panel`, run the installer there again, because that copy wins over the plugin.
- The installer takes the old copy out, but when somebody changed a file in it, all of it stays and the installer says so.
- The panel is made to draw wherever Claude Code shows panes, and no longer in the desktop app alone.
- It is made to open by itself only in the desktop app, and elsewhere to show one line that opens the pane on a press, as `/factory-panel` does.
- When `bf` is older than the panel, the panel shows what it can read and says in one line that `bf` is older.

The ledger, and what each session does now:

- A line of the ledger that has no known form no longer hides the rest, and is given as it was written.
- A session that works on a job can say what it does now in the file `states/<job>`, and `bf ledger --json` lists each job with that text.
- The panel does not draw this new format yet: it shows neither the jobs nor what their sessions do now.
- The engine can also answer the panel in a session that only named its intent in a command, but the panel does not ask for that yet and says there that no intent is chosen.
- A session hears once, at the start of a turn, when it worked on for two turns while its ledger or the state of its job stayed the same.

For a session that writes the page of a design:

- `data-version="2"` on a decision in the list of changes names the version in which it came.
- `data-kit="decisions"` in the heading of that list writes how many decisions are shown.

## 0.1.8

- Fixed: when a changed design let go of a promise that you had approved, a press on Approve was refused, and only typed words worked. Approve, and Approve, build later, now cover a promise that is gone, where the page says that it is gone and shows what it said.
- The page tool refuses an article that does not show such a promise. A press on an older page lets go of nothing that this page did not show.
- A design that changed after your yes shows the changes quietly in its own article: new words are underlined on a soft tint, and gone words are struck through in grey.
- There is one kind of mark, against your last yes. That something changed again since you read it is said in the state of the point and nowhere else.
- Under each point stands one row: its state, Read, Note and Exact words. Exact words opens the changed words alone, and the whole text is one press further.
- A point that is mostly new shows its new text plain, with one link to how it read before.
- When a sentence stayed and the promise behind it changed, the point says so and shows the changed words when they are few.
- What stands as you approved it counts as seen. Each part stays on the page with its heading and one line that says how many points are as you approved them, with Show.
- Small corrections that change nothing of what you approved are one line with their number and a fold.
- The changed words on the page of a finished work, also on the one that the engine writes itself, have the same look.
- The session that wrote an entry is named only in the fold with everything.
- A choice of the session that a point tells in its own sentence is not repeated below it: its entry opens with Exact words.
- On a phone, that marks are kept only in this browser is said behind More.
- The page of a finished work tells each decision that changed the design in one sentence and links to the article of the design.
- The changed words of all edits stand there in one fold, and no longer in one for each decision.
- Fixed: a small correction was shown as a change when the promise has more lines under it, such as its reason. Where a version up to 0.1.7 built the article that you approved, this holds only after your next yes.
- Fixed: on a touch screen the first tap into an example was lost while you were writing a note or an answer.
- For a session: the page of a finished work names the article of the design once, with `data-design` beside `data-kit="edits"`, and `data-edit` is gone.
- For a session: the page tool prints a note when an article for a later round has lost more than half of the points that you approved.
- A list counts as shown to you also in a session that another session started, once you have typed a message there. Before that, the list says why it does not count and what to do.
- In such a session your typed words can also set a security finding aside for later. Without them it is refused as before.
- A session is now told to show a changed design on the page you approved, and never on a page of changes of its own.
- One or two promises that change in a few words are asked in the chat, with the changed words alone.

## 0.1.7

- A new skill, `final-page`, tells the session what you have to find on the page of a finished work, and what you must not have to read twice.
- A session is now told to write the page of each gate as an article. The page that the engine builds is for where no article can be written.
- The page on which you accept a finished work can now be an article that the session writes for you, as the page of a design is, with Approve and Reject on it.
- It shows only the words that changed in an edited promise, struck out and new beside each other, in place of both full texts, and a change that several promises share only once.
- All promises, each with what was seen when it was checked, stand in one fold.
- The checks stand there with what each proves and its result, and their commands are a fold away.
- The page cannot leave out an edit of a promise, an entry that your yes would close, a promise that did not pass, a check that did not run, or what the engine has to tell you first, such as that nobody looked at the security.
- The page that the engine writes itself, for a final result without an article, is easier to read too: an edited promise shows the changed words with the reason first, and both whole texts are one fold away.
- A warning about the main branch says in words what is different and what it means for your yes, and the commit numbers are one fold under it, as are the receipt numbers in a warning on missing or changed records of the checks.
- On that page, what you answered already is closed, and session names, pins and line pointers are in folds.
- What makes your yes to a final result count is the same as before.
- Pictures that lie beside an article go into the page by themselves, up to 2 MB each and 8 MB together.
- For a session: after the update of the engine and its harness, open a final gate again before you write its article, because the data of an older one does not say what the article has to show.

## 0.1.6

- A design has a third answer, "Approve, build later", on its page and in your own words: it records your full yes, and nothing is built until you say so in the chat.
- Beside Approve and Reject, a page now says what a yes starts and what it does not: after a design it starts the build, and after a final result it starts no new build.
- When your words set another end than that, such as to build nothing after your yes, the page says that in its place.
- A press on Approve, Reject or Done that a cloud session reads in the comment thread now counts without a typed message from you in that session, also when another session started it and it works on no intent: the page says which one is meant.
- Fixed: a press never counted this way when the page was recorded by the short link that the platform prints, and the session was told to record the page once more. Every form of the link now names the same page, also one that an older version recorded, and you have nothing to do for it.
- When a press does not count, the session is asked to tell you so in one plain sentence, with what works: type "approved".
- A session that a script started, such as with `claude -p`, takes no press and leaves it for the main session.
- When another session has taken your yes and not recorded it, the session that reads the thread next now says so.
- The first `bf sync` of a workspace no longer offers the main branch of the code: it takes the branch that is checked out when that holds the factory alone, and else makes `factory-state`.
- In a workspace the branch `factory-state` that a sync makes now holds the factory's files alone and shares no commit with the code.
- A project folder is still asked about its main branch first. When its records lie on another branch, no printed step leads away from your code any more: a machine without the key gets a command that makes a folder of its own for the records.
- An empty `factory-state` that you made yourself is taken, and so is any branch that you name and that holds no other factory.
- Fixed: a sync said "Nothing was pushed" after it had pushed. It now says what is on the remote and what is left to do.
- Fixed: the first sync stopped over `factory/config.toml` when the factory was committed before it, as the README says to.
- On a machine without the project's key a session now hears at its start that your words are not recorded there.
- `bf repo list` and `bf repo sync` name a code repository whose folder is missing, with the command that brings it back.
- `bf oldrun` is gone: a run from the engine's earlier flow can no longer be moved to a new intent, and it stays in its folder as history that nothing writes to.
- A project whose runs were moved goes on as before, and you have nothing to do for it.
- A move that was started and is not finished is named by `bf next` and `bf status`, and no gate of its new intent opens or takes a yes until an engine up to 0.1.5, with its harness, has finished it or set the run aside.
- Going back to 0.1.5 for that, its installer takes the harness files of 0.1.6 for changed by hand: run it again with `--replace <file>` for each one that nobody edited.
- An update of the harness takes out the two files that only such a move used, and asks you first about one that you changed by hand, other than its model or effort.
- `bf cleanup list` no longer looks for approved files of such runs that no main branch holds, also after a finished move, and says so: look in each worktree, clone and branch before you remove it, or run `bf oldrun outside` with 0.1.5.

## 0.1.5

- You never have to name an intent: a new session reads from your words which one you mean, and one line on your screen says where it works, why, and how to change it.
- When it cannot tell, you get a question box that says what each intent is about, and you pick.
- Such a reading approves nothing, and when it was wrong you say so in your own words, once, as long as you decided nothing there.
- A yes in the message that takes the session to its intent counts when its own sentence is a plain yes that names the gate or the intent, as in "Go on with shop. Yes, I approve the plan."
- Any other yes from before the session worked on the intent does not count, and you are asked for it once more in a question box.
- When the same step waits in two intents after such a reading, a yes counts only when it, or the question of the box, names the intent and the gate.
- Only the session that you type in reads an intent from your words: agents and sessions under another still need the name.
- After such a reading an intent is archived only when your words, or the question that you answer, name it, and bringing one back always needs that.
- A no that names another intent is no longer recorded for the page of the one the session works on.
- Fixed: a yes that named another intent, such as "Yes, the shop page looks good, approved." in a session on the intent blog, approved the gate of blog, and now you are asked which one you mean.
- You never have to name a branch for the factory's records: `bf sync` finds it, also in a cloud session that stands on no branch, and says in one line which one it took, why, and how to change it.
- It takes the branch of the remote that holds this factory's log, else the first branch, else a new branch `factory-state` when the first one takes no push and you say yes to that.
- The branch that a session works on no longer becomes the branch of the records by itself.
- Before anything goes to a branch that holds nothing of the factory you are asked one yes or no, with the branch and the address, and a no is remembered on that machine.
- The question says that each sync is a commit on that branch. After a no you can have the records on a branch of their own (`factory-state`), for a repository where a push to the main branch starts a deploy.
- Where two branches or two remotes could both be right, you get a pick that says what each holds, and you type no name.
- That yes counts only for the branch and the address in the question, or when you type just the yes and the address, and every other address that a push goes to is asked about too.
- An address that this machine pushed to with an older version is not asked about again for the branch that holds the records.
- Where a remote is pushed to at another place than it is fetched from, no new branch is made for the records.
- `bf sync --state-branch NAME` moves the records to another branch, and every other machine is told there where they are now.
- No sync sends commits of your code on a branch that was picked for the records, on any machine.
- When any branch of the remote already holds this factory, you are asked before a second state of it begins, and branches with another factory are named in one line.
- `bf sync --check` now says when a sync would first ask you for a yes or no, and prints no step for a branch that the remote may lack.
- A branch that tracks nothing is now set to track the remote's by `bf sync` when it has no commit of its own.
- For a new product Claude is now asked to put questions to you in up to four rounds, each before its part of the design is drafted.
- Claude is now asked to put eight questions at most on a page, to give the questions on the code a page of their own, and to say after each set of your answers what happens now and how long it takes.
- A question on a question page can take several picks, with boxes in place of dots, the advised ones marked and a reason beside each.
- A question can open another one right below it: pick "a named part" for who reviews the code, and the page asks which folders, with suggestions from your project.
- When you change that pick, the question below it goes away and is not sent, and your answer to it is back when you pick it again.
- Claude is now asked to ask you, all in one message, about each choice of its own that goes against your words, instead of making it.
- Claude is now asked not to take a cloud platform's own Stop hook as your word, to answer it in a few words, and to end with what you do next.
- Fixed: picks that reached the session as plain text after your typed yes to a gate, before that yes was recorded, took the yes back.
- Claude is now asked to decide in a design how people use the product from start to end and how the code is laid out, written, split and tested, and to show it on the page.
- Claude is now asked to keep paths on a machine and internal names of records off the pages you read.
- Once for each project with a code repository you are asked who reviews the code: you all of it, you the paths you name, or agents all of it.
- Until you answer that, every merge waits for your yes, and an answer that agents review all of it is a standing yes to merge when all checks are green, though not to a release or to a weakened check.
- The page of a design or a look gate takes no answer to a question, so Claude is asked to settle the open ones with you before it opens the gate.
- An article that the session wrote can now be the page of a design or look gate, once the page tool has checked it against the data of that gate.
- A final gate still has only the page that the engine's data makes.
- The page tool refuses a checked article that leaves out a promise, a question or an open entry of the gate, and the article holds all of them word for word in a fold.
- A new kit can give an article read marks, notes and marks on what changed since you last looked.
- An article can show an example to try, in a frame that, tried in Chromium, could not read or press anything of the page, and the page says that nothing done in it is kept or sent.
- An article can show the report of a reader, the engine warns when a checked article has none, and it cannot tell who wrote one.
- An article without the buttons of a gate can take answers where its questions stand, and what Done sends counts like words typed in the chat, but never approves a gate.
- The engine reads answers from an article more strictly than those from a question page, and any "no" in one of them takes a yes back.
- A checked article can have the buttons Approve and Reject, unless a question or a contradiction in a record is still open, and a press on an older build of it, or on one that was never recorded, approves nothing.
- A gate's page and an article now open with only what is unread or changed, one press shows all, and what waits for your answer is never hidden.
- A yes to a design or a look, pressed on the article or on the gate's own page or typed in the chat, keeps the checked article of that round, and the next article marks what is new, changed or gone since.
- When no article was recorded for that round, or what stood on it was not kept, the next article says that there is nothing to compare with.
- Notes that you wrote on the points of a gate's page or article now go along when you press Reject, each with its point.
- A press of Approve, Reject or Done now also counts in a cloud session, where it reaches an idle session without its words: the session reads the comment thread of the page, and the engine takes the press from that.
- A press on the page of a gate now also counts in a session that works on no intent yet, because it names its intent itself.
- Fixed: data of a page could add lines to the message that its buttons send, which the engine read as your words, and copied answers now always say "Note".
- A session is now told to bring the harness files in `.claude/` up to date by itself after a new `bf`, and to say so in one line.
- The installer writes over a file only when it is word for word the text of a release, so a file that you changed by hand stays, with the difference shown, until you say to keep or replace it.
- An update that a session runs stops while a verification or a final gate is open, unless you say yes to it.
- After an update, `bf sync` may leave out a rule file that the installer just wrote, and it now says that the next session takes it up by itself, with nothing for you to do.
- The installer now says that it is building the engine and that this takes a few minutes.
- `bf next`, `bf status`, `bf doctor` and `bf harness check` now say when a tool call of the session went through without the guard, and where to start the session.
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
