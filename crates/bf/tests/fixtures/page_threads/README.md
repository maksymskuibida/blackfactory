# What a hook is given when a session reads a press

Samples for a test, measured on 28 December 2026 in cloud sessions of Claude Code 2.1.358. Every id, path, name and word is invented; the keys, the kinds of values and the values of `source`, `sent_by_user`, `author_access`, `author_role` and `mcp_server` are as they came.

| File | What |
|---|---|
| `press-list.json` | PostToolUse of `read_comments` with a page's address alone: a real press on Approve |
| `press-thread.json` | The same press read with its thread. The second comment has the shape of a session's reply in another real thread; the two were put together here |
| `project-server.json` | The same tool name from a server of the project's own |

- `tool_response` of the platform's server is one text that holds JSON. That of a local server is a list of blocks.
- The end of the wrapping tag's name is another one in each call.
- The platform's own notices are shortened here.
