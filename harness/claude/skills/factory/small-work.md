# Small work, and an intent that stays open

Two ways of working. Neither needs a command, a mode or a mark of its own.

## Small work

A piece is small when it has one clear outcome, changes no approved promise, stays outside the hard core of the project and can be taken back. The human asks for it in a sentence. Do it yourself or with one agent.

1. **Pick the place yourself, and do not ask about it,** unless a promise changes. When the ask belongs to what an open intent built, finished or not, work in that intent. Its design gate still counts, and what changes after an approved final gate takes nothing back. Else work with no intent. A session that works on none may stay so: the notice about intents is not for small work.
2. **Work on a branch.** Use the branch of the pull request that is still open, else a new one from the main branch. It is for the code. `bf sync` finds the branch of the records by itself, so ask nobody for one.
3. **Test it.** Run the test that shows the defect and the tests around it. Write that test when there is none.
4. **Have it read.** Someone who did not write it reads the difference with the human's words beside it, such as the `reviewer` agent. Ask in the same prompt for a look at security: input from outside, secrets, rights, and what a stranger could do now. In an intent, record that look: `bf check security clean --saw ".."`, or `open` with what was found.
5. **Note it.** In an intent: `bf decision add --note --what ".." --why ".."`, with `--intent NAME` when the session works on none. Without an intent the commit message is enough.
6. **Tell them** in one message what changed, who read it and what nobody checked. After an approved final gate, say that the change came after what they approved. Ask for the merge there, once, unless they asked for it already or a rule of the project gives their standing yes, which covers a small fix that changes nothing an approved design decided (`who-reviews.md`). Do not ask here who reviews the code.

No page, gate, verification, conductor or ledger is due. When they want proof, `bf verify start` and the final gate opened again give it in the same intent, with no new design gate. While a final gate waits for its yes, any change makes its page old: verify and open it again.

**When a promise changes,** also a small one, first see that your session works on the intent, because a yes to a session that works on none never reaches the intent, also with `--intent`. When it works on none, tie it before you ask about the text: `bf intent use NAME --quote ".."` takes the message that asks for it, also without the name, or their yes to the question box `Shall I work on NAME?`. This is the one question about intents that small work asks. Then edit the promise, run `bf verdict ask` and start the judge. An added or removed promise needs no judge. When the judge says `fix`, go on. Else it waits for their yes, and the size of the change says where you ask.

- **One or two promises that change in a few words** are asked in the chat. Run `bf next`. Show the changed words alone, never both texts whole: `N-1 said "three weeks" and now says "two weeks". Shall I merge it?` Record the answer with `bf word --quote ".." --change N-1`, as a command of its own.
- **When the design has an article,** bring it up to date before you ask: open its design gate again under the same name, edit the point, build, publish to the same link and record it, and send the link with the question. Record the yes with `bf word --quote ".." --gate NAME` instead, and tell them each entry that it closed. A yes that is nothing but a yes covers a removed promise that the article shows as gone. When their words say more, read them, and add `--change N-1` only if they agree that it goes.
- **Anything larger** goes to that article (`design-page`, "An approved design that changes"), and the yes is asked there.

Merge only after `bf word` printed what it recorded. The yes covers the text and the merge. The message that asked for the change cannot be that yes, because the engine counts only words written after the new text was shown. Nothing with an open change is merged.

**When it was not small.** Look three times: before the first edit, when you know the cause, and when the reader reports. It is not small when one of these holds:

- it changes a promise that they did not ask to change, or something people see that they did not name;
- it touches the hard core, such as money, sign-in, rights, secrets, stored data or an interface that others use. This wins over everything above: also a change of a promise that they asked for is then not small;
- it cannot be taken back;
- it needs a choice that is theirs;
- the cause is in more places than one, or you cannot name the test that would show the fix.

Then stop editing, keep the work on its branch and tell them in one line what you found. In an intent, write the promises and open a `look` or `design` gate over them. Without one, `bf intent new NAME --quote ".."` takes the message that asked for the fix, and both gates follow. Code written before the design gate is fine, so nothing is thrown away.

**When they want a small bug as an intent of its own,** one promise, one design page, one verification and one final page are enough. Fix it first, so that both pages can be ready one after the other.

## An intent that stays open

For a product that keeps growing: one intent, one design gate, then piece after piece for as long as they like. It may never reach a final gate, and the engine never asks for one. Offer it when they say that they will keep adding. Start another intent for a piece that they want to see designed and finished on its own.

**Start it over a product that exists.**

1. `bf intent new NAME --quote ".."`. Write the way of building before the gate, so that the yes to the gate closes that entry of the list too.
2. Write one record. It says what the product is, at which commit, in a few lines. It names as promises what must go on working, some five to fifteen in groups by area. It lists under "Not checked" what nobody looked at.
3. An agent that did not write the record sees each promise hold at that commit. What it could not see moves to "Not checked".
4. Open the design gate and tell them what a yes means: this is the product we start from, and no proof that all of it works.

Never open that gate over a record with no promise. The engine takes it, but then nothing can be verified: a yes to a final gate over it ends the intent, and the status says that nothing was checked.

**Each piece after that.** A new session is tied to the intent first, as for a promise that changes, or the engine finds no yes of theirs.

- A fix or a small wish is small work, as above.
- Something new becomes a promise before you build it: one sentence in their terms for each thing they would miss if it broke, in the group of its area, with their words as `from:`. Show it in your next message and build on, without waiting for an answer.
- When it is built and read, run `bf next` and ask once: `N-7 says "...". It is built, and NAME read it. Shall I merge it?` Record the yes with `bf word --quote ".." --change N-7`, alone, and merge only after it answered. Until then it stays on its branch.
- For several pieces at once, or one that needs a page, open a gate of kind `look`. A yes covers every promise on its page, and a removed one where the page shows it as gone with its words. Else, or when their words are more than a yes, read them, and add `--change` only if they agree that it goes.
- A piece that overtakes an older promise edits or removes that promise in the same change. Else the final verification fails on it months later.
- With each merge, write one line into the ledger, because "What was built" on the final page is the ledger and nothing else. Add the test of the promise to a script that a registered check runs.
- A security pass is due once for each new piece before it reaches the main branch, recorded with `bf check security`. Pieces that land together share one. For a small fix the look of its reader is the pass, and you record it.
- `no verification` in the status and `No verification was recorded yet` in `bf next` are true and ask nothing of you.

**When they say "I am done, bring me the final gate".**

1. An agent compares the history of the main branch since the first commit of the intent with the promises and the ledger. Add what neither names.
2. Take out promises that say the same thing twice, and settle every edited promise with the judge.
3. Show all that is still open in one `look` gate, for one yes.
4. Have every promise verified on the final content, and open the final gate. It holds every promise, the ledger, the checks and the notes.

A final gate ends nothing by itself. They can go on in the same intent, and the next final page says what changed since. So offer one before a release, or when the promises pass some forty: a gate over a year of work is long to read and slow to verify. Offer it once and leave it to them.
