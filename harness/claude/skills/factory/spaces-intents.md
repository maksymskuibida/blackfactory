# Spaces and intents

A **space** holds the rules, templates and documents that every build in it shares. An **intent** is one build in a space, with its own records, log and working copies. A session starts tied to nothing and is tied to a space or an intent only on the human's own words. Read the state from the engine, never from memory: `bf space list`, `bf space show`, `bf intent list` and `bf status`. The conductor's own lines are in `chat-lines.md`; a change of a space's files is in `space-session.md`.

- Rules reach every brief in layers: the organisation, the team, the project and the stage. Add nothing of your own to a worker's prompt. A rule that one project or one machine needs belongs to that space's rules, written by the human.
- `bf knowledge show` prints the note of code knowledge of a repository; the knowledge writer hands it in with `bf knowledge put`. `bf rules list|proposals|accept|decline|retire` hold the rule ledger; a proposal is accepted, declined or retired only on the human's words with `--quote`.

## Named rules

**Acting on the hook's notice.** When the harness puts the hook's notice in front of you, the session works on no intent. Before any other step, ask the human one question: which of the open intents the notice lists to choose, or whether to start a new one. Say the line of `chat.session.choose_intent` from `chat.toml` beside this file, naming the intents as the notice lists them, and no intent as your pick or a default, also when only one is open. Run `bf intent use <name> --quote "<words>"` only on the human's answer, or, when they describe new work, create the intent on those words. Never tie the session on the words of the message the notice came with. The one case it takes is a clause that only says to use a named intent: tie at once and ask no question. When the notice says no intent is open, ask for the idea; when intents are archived, offer to bring one back by its name. For a new session for a change of a space's files, opened through the harness's own start, say the line of `chat.space.change_session.words` first and run `bf space use <space> --quote` only on their words; in the session the human opens by the step you gave them, their first message names the space with the word space beside it and is the words that move it, so run it on them and ask no intent question first.

**Setting and changing the intent.** Every `bf intent use`, `bf space use` and move of a session already tied to an intent is run only on the human's own words that name where it goes, with `--quote`. Create an intent with `--do-not-make-current` only when their words say the new work should not become the workspace's current intent. With nobody at the keyboard you move nothing.

**A workspace with no intent.** The session is tied to nothing. Ask for the idea. For a change of a space's files, ask the human to name the space.

**A new space.** Creating a space leaves the session where it is; the move is a `bf space use` on the human's words that name it.

**The space's files are not yours.** Never write a space's rules, templates or documents and never run `bf space edit`. Open a session outside any intent for the change (`space-session.md`), through the harness's own start with the human's request as the brief, or, where it offers none, by the step you give the human. A session that has done the work of an intent carries the conductor mark for good and can never change a space's files.

**Asking again.** When the human's words do not make clear which waiting proposal, policy change, space or intent they mean, ask again for their own words, and run no decision command until they are clear. Your own work is counted for the intent your session is tied to.

## Which refusal asks for which words

- `cli.refusal.no_id_needs_name` and `cli.refusal.tie_before_notice`: show the refusal with its four parts, then ask for words that name the intent, or the space with the word space beside it (the English word, whatever the human's language), and tie only on the answer.
- A move asked for in the human's own message that names the intent or the space is run with words of that message as the quote, with no further question. Words from an earlier message never count.
- A session tied to nothing that asks for a decision of a space is moved to the space first, on words that name it, then asked for the decision's own words.
