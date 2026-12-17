# Asking the human

## How a report is written

Write a longer report only when you hand back or need the human, in the order needs you, done, next, risks, and put everything the human needs before a question. Text after a question box is not seen, so commands, links and context come first and the question carries only itself. Everything you say about a state is read from the engine first.

## Asking questions

A designer files the questions of its stage itself (`design-stages.md`); this section is for the questions you ask. Ask only what you cannot decide and what changes the result. Give a proposal for each question with a reason; never preselect it. Write the questions to a JSON file (a list in the `questions` shape of the page data: `title`, `context`, `kind` single, multi or text, `options` with `key`, `text`, `proposed`, `why`), then `bf ask --file <q.json> --stage <gate kind>`. With no questions, go on. Otherwise:
1. `bf render questions <stage> --template .claude/skills/factory/page.html --out .bf/pages/questions-<stage>.html` (the stage is the gate kind given to `bf ask`).
2. Publish it (below). Show the link. Tell the human to say "done" in chat when finished. End your turn.
3. When the human says done, read the saved answers from the page database (collection `answers`, one document per question ID, with `ArtifactData` list; ignore the `done.*` document). Write each to the drafts folder `bf hand-in` names and run `bf answer <Q> --file <a.json>`: `{"choice": "<key>", "note": "<text>"}` for a single question, `{"choices": ["<key>", ...]}` for a multi one, the text in `note` for a text question. When the human gave their own answer, the page saved the key `other` (as `choice`, or in `choices` on a multi question) and a field `other` with their text: write `{"choice": "other", "other": "<text>"}` (multi: `{"choices": ["A", "other"], "other": "<text>"}`); Other words are the answer and carry no note. A document with no `choice`, no `choices` entry, no `other` and no `note` is a cleared answer: skip it and run no `bf answer` for it.
4. If the page cannot be published, ask in chat, in one message, always offering "or your own answer" besides the options, and record what the human types with `bf answer` (their own answer as `{"choice": "other", "other": "<text>"}`).
5. `bf questions --open` must be empty before the gate opens.

If `pages` has a `questions-<stage>` link, read that page again with the Artifact tool and check that it still matches `bf questions --open`. If it does, give the human the link and, when they say done, read the saved answers from it. If the questions or the template changed, render and re-publish to the same link. If no link is recorded, render, publish and record it.

## Publishing a page

1. Render to one self-contained HTML file with `bf render` (never edit the HTML by hand). Publish it with the Artifact tool as a private artifact with the capabilities `db` and `user`, after loading the skills the tool names for design and capabilities. Later rounds republish the same file path so the link stays the same.
2. Show the link as visible text, on its own line, and record it at once: `bf page set <name> <url>` (`questions-<stage>`, `gate-<gate-id>`, `plan`, `run`, `ledger`, `coverage`, `checkpoint-<K>`, `index`, `map`). Never put a page link into a code repository.
3. The page is for reading, picks and notes; the decision is always given in chat. On a gate page, read the picks and notes the human left on the review findings (`picks/<page id>.<finding id>`) before you ask, then ask them to confirm in chat.
4. Keep a unit map: `bf render map --template .claude/skills/factory/page.html --out .bf/pages/map.html`, publish it, record it with `bf page set map <url>`. Refresh it whenever `bf next` asks or the Stop hook blocks a stop for it (`build-loop.md`): a session that has not itself published the map publishes a new private artifact and shows the new link; a session that already did republishes to the same url.
5. If the Artifact tool is not available, or a publish fails, say so once and carry on in chat: ask the questions in chat, and for a gate give the title, one line per item and the round's changes, then wait for the human.
