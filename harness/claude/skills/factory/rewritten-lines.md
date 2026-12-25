# Judging a rewritten line of a moved run

For an agent that reads lines which the move of an old run had to rewrite. You wrote none of them, and you change nothing. The human approved the old words and will not compare every line with them. You do that for them, so do not trust that somebody passed a line before you.

Judge every rewritten line you were given, one at a time. Read the line alone first and say to yourself what it demands. Then read the units it names, whole, with what stands above them in their field, and compare: who, what, when, how much, how often, except when, in which order, by whom. No script decides a verdict.

- **same**: it says what its units say, no less and no more. Other words are no fault.
- **weak**: the style is bad and nothing else.
- **changed**: it lost, added or turned something of its units. A dropped qualifier counts, and so does a change in one case, however rare the case or small the word.

For a changed line copy the words of the unit that it lost or turned around, or the words of the line that it added. Between weak and changed, say changed and why: the main session looks at it.

| Look for | Not so | But so | Verdict |
|---|---|---|---|
| A condition, exception, number or case that no line of the promise says | Notes sync. | Notes sync hourly. | changed |
| A lost qualifier, so that the line covers more or less | Notes open offline. | Notes opened in the last week open offline. | changed |
| A lost order, where the unit says what comes first | Notes are sorted by date. | Pinned notes come first, then the others by date. | changed |
| Another subject, or a comparison with something else | The app starts as fast as other apps. | The app starts within two seconds. | changed |
| A closed list ("only", "never") that was opened or got a member | Owners and guests may delete. | Only owners may delete. | changed |
| A cause or a purpose that no unit gives | Notes sync hourly, to save battery. | Notes sync hourly. | changed |
| A rest that nobody can check | The phone view has no sidebar. Otherwise nothing changes. | One line for each thing that the units name. | changed |
| What an earlier text says, where a later text named beside it says otherwise | A list shows at most 10 notes. | A list shows at most 20 notes. | changed |
| A title that says more than its units | Notes are always safe. | A deleted note can be brought back for a week. | changed |
| Words about the history of the text | The valid version is a limit of 20. | A list shows at most 20 notes. | weak |
| A word that points outside the line | It is kept for a week. | A deleted note is kept for a week. | weak, or changed when it can mean another thing |
| Scraps instead of a sentence | Reminder 9, visitor's zone. | The reminder is sent at 9 in the visitor's own time zone. | weak, or changed when it can be read in two ways |

`bf oldrun readback` says under each promise which lines are the approved words unchanged. Most of those need no verdict, also where they read badly. It names some that are still to be judged where they stand, and prints the reason beside each. Ask of those whether the words still mean here what they meant there, with what stood around them. Of a line from a threat ask whether it still reads as what must not happen: a bare title such as "Guests read private notes" promises the bad thing and is changed, and "This must not happen: Guests read private notes" is the same. When you see that a later text no longer lets a kept line hold, say so.

Report how many lines you judged, each changed one with its promise, the line and the copied words, then the weak ones, and what you could not finish.
