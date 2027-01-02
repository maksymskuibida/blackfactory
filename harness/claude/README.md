# Claude Code harness

This folder holds everything Black Factory needs inside Claude Code. The engine (`bf`) remembers the things that must not be forgotten. These files say how Claude calls it and how the roles work.

| Path | What it is |
|---|---|
| `skills/factory/SKILL.md` | The main session, the one the human types in: the six fixed things, how to talk to the human, gates, when they are away. Used as `/factory`. |
| `skills/factory/commands.md`, `skills/factory/job-template.md`, `skills/factory/ledger.md`, `skills/factory/questions.md`, `skills/factory/security-pass.md`, `skills/factory/small-work.md`, `skills/factory/who-reviews.md` | Every `bf` command in one line, the file a main session writes for each job it gives a conductor, how a session says where it stands so that the panel can show it, how to ask many open questions on one page, how the security pass is done and recorded, how small work is done and an intent stays open, and who reviews the code and when a merge needs no further question. |
| `skills/conductor/SKILL.md` | A conductor: runs one job under the main session and comes back with a verified result. |
| `skills/<name>/` (all the others), `ux/` | Knowledge a worker can load when it wants it: how to design, review, build, verify and audit well, and the UI/UX contracts, checklist and one driver guide for each platform. Nobody is told to follow them. `ux/` is installed as `.claude/ux/`. |
| `rules/factory.md` | The rules every session and agent reads, installed as `.claude/rules/factory.md`: nobody passes words as the human, and only the main session, or a session it names, sets a rule for others. What the human reads or decides shows the thing itself. |
| `agents/` | Four agent files: the verifier, the judge of edits to promises, and two helpers that a session may start for a piece of work (`implementer`) or a review (`reviewer`). |
| `retired.txt` | The files that the harness no longer ships: those of the earlier flow, those that moved its runs and those of the panel, which is a plugin now. The installer takes out each one that the factory wrote, and `bf harness check` names those. |
| `released.txt`, `released-settings.json`, `released.py` | The hash of every file an earlier release shipped, compiled into `bf`, the settings each release shipped, and the script that adds a release to both and tells the installer whose an installed file is. A file that holds one of these contents, or the one `bf` ships now, is the product's own: an update replaces it, and nobody is asked to accept it. Any other content was changed by hand. |
| `page/` | The page tool: `build.py` makes a design page, which has Approve and Reject when it is the page of a gate (for a design also Approve, build later), or a question page that stores each answer and whose Done button sends them to the session, from a data file with the files in `template/`, `article.py` puts the kit into a page that a session wrote itself (read marks and notes, what changed, the exact words behind a sentence, answers with the same Done as on a question page, the buttons of the gate, the report of a reader, picture files, and for a final gate the promises with what was seen, the changed words of the edits and the checks, with `final.py`, `changed.py` and `pictures.py`) and checks that page against the data file of the gate, on the engine's own page of a final gate, `own_final.py` shows the changed words of an edited promise and folds away who and where from, `ids.py` gives every known id on a page that a session wrote itself a tooltip and checks that it has one, and `marks.py` reads the marks a reader left. Installed as `.claude/skills/factory/page/`. |
| `settings.fragment.json` | The hooks and permission rules a project needs. |
| `hooks/map-stale.sh` | A stub that does nothing. A session started before the engine was rebuilt still calls it. |
| `hooks/no-engine.sh`, `strings/no-engine.toml` | The hook that says when `bf` is missing, does not start or is too old to send a file of `states/`, and its texts. Installed together in `.claude/hooks/`. |
| `commands/` | The command that tells the engine you are away, in both forms the harness names it. |
| `panel/` | The panel, a plugin of Claude Code. The marketplace file at the root of the repository names it, and the installer copies nothing of it. |
| `strings/install.toml`, `strings/chat.toml` | The installer's lines, and the copy of the questions the main session asks: which intent, when the hook's notice says that it works on none, and whether the factory's records may go to a remote. |
| `install.sh` | Builds the engine by `cargo build --release --locked -p bf`, refuses a test build, copies the above into a project's `.claude/` and merges the settings. It keeps the `model` and `effort` you set in an agent file, and says so. |

Every instruction file stays at most 200 lines. The two session skills state their goal, what is fixed and what is the reader's call. No skill names a model. The agent files carry a default model, and the human's setting wins.

Before it copies anything, the installer runs the built binary's `bf --version --json` and installs only when it exits 0 and `test_seam` is `false`. `BF_INSTALL_BUILD_COMMAND` and `BF_INSTALL_BIN` name another build command and binary, for tests with a stand-in.

To install the harness of a `bf` that is already built, for example in the setup step of a cloud machine, name the program: `install.sh --engine "$(command -v bf)" <dir>`. Nothing is built, so `cargo` is not needed, and the program is read the same way. At the end the installer compares its own files with the ones that program ships, and warns when they are of another version. Use this option and not the two variables, which make no such comparison.

## Install

```bash
harness/claude/install.sh /path/to/your/project
harness/claude/install.sh --workspace /path/to/your/workspace
```

A session brings an outdated harness up to date by itself, with `install.sh --update`. That stops while a verification or a final gate is open, unless the human's yes is passed on with `--while-open`, in a workspace and a linked worktree too, and when the source folder is not the harness of the engine, path by path.

With and without `--update`, the installer writes over a file only when it is word for word the text of a release, and then keeps no copy. A file that somebody changed by hand stays, with the difference shown, and one that was installed and that somebody deleted stays gone. The same holds for the factory's own entries in `settings.json` that somebody changed or took out. The human's answer goes in with `--keep <file>`, or with `--replace <file>`, which leaves a `.bak` copy. No other file of `.claude/` is touched. A harness that was installed from a commit between two releases holds texts of no release, so those files count as changed by hand.

The first form installs into a project, a git repository that holds the code. The second installs into a workspace, a folder made with `bf init --workspace` that holds only the factory and points at code repositories. In both forms everything goes into that folder's `.claude/`: nothing is written into a code repository. The script touches nothing outside the folder, makes a `.bak` copy of the settings, unless git holds the very text in the last commit, and of each file it replaces on your word, and warns when git would take such copies into a commit, merges into `.claude/settings.json` without removing anything, sets the status line (`bf progress`) only when the project has none, and does nothing the second time you run it. It takes out each file of the earlier flow that `retired.txt` lists and the factory wrote; a file of your own with such a name stays and is named. `bf` must be on your `PATH` for the hooks to work, and a session where it is missing or does not start says so. `bf harness check` tells you when a folder's `.claude` differs from what the engine ships.

## The panel

`panel/` is a Claude Code mod. It draws a pane beside the chat that shows what this session and the others do now, what waits for the human and where the run stands, and a status line above the prompt while the pane is closed. It draws on every surface where Claude Code asks it to. It reads only through the engine's read commands (`bf status`, `bf progress`, `bf waiting`, `bf ledger`, `bf cleanup list` and `bf --version`, each with `--json --panel`), writes no file and sends nothing on the human's behalf.

- **Install and update.** It is installed as a plugin, once for an account or a computer: the steps are in [first-run.md](../../docs/first-run.md), "Install the panel". `install.sh` prints the line and installs nothing of it. Its version is the engine's version, and people get a new panel only when that is raised.
- **The old copy.** Earlier versions of `install.sh` copied the panel into `.claude/skills/factory-panel/`, and a copy there wins over the plugin. The installer takes it out when every file in it is as the factory wrote it. When somebody changed or added a file, the whole folder stays and one line names the file. A link or a named pipe counts as such a file and is never opened. A folder goes only with the last file that was taken out of it, so an empty folder that you made there stays. Delete the folder by hand, or pass `--replace <file>` for each changed file.
- **Open it.** In the desktop app, in a factory folder, the panel opens by itself. In the terminal and an editor it shows its status line, and `/factory-panel` or a press on that line opens it. A phone draws no pane, and a cloud session draws a plugin not every time: [panel/README.md](panel/README.md) says what is seen where. Its option says `auto`, `command` or `off`. A pane you closed stays closed for that session. Where the folder is not a factory or `bf` cannot be run, it opens nothing and the command says which of the two it is.
- **An older engine.** When `bf` is older than the panel and lacks a command, the panel shows the rest and says so in one line.
- **Options.** The mode above and the poll in seconds (at least 3, `0` for off, `5` by default). The panel keeps nothing beyond what you chose in it, for the session.
- **Remove.** Run `claude plugin uninstall factory-panel@blackfactory`, or remove it on the plugins page of your account.

## The hooks

**`bf guard` on PreToolUse.** Before every tool call Claude Code starts `bf guard --root "$CLAUDE_PROJECT_DIR"`. It reads the tool call and one small signed table, and answers deny with a reason, or nothing (the harness's own permission prompts stay on). It closes the engine's own log, its state folder and its keys, and refuses what poses as the human, such as an agent that runs `bf human-turn` or `bf hook`. Beyond that it stops only what a lead put off limits for the sessions and agents under it (`bf hooks add pre-tool --refuse`). It judges in a second process of its own, so that a judge that fails or hangs ends in a refusal. It calls no git and makes no network call, so it costs a few milliseconds per call. There is exactly one guard entry with one command. Installing twice does not duplicate it.

**`bf human-turn` on UserPromptSubmit.** When the human sends a message, Claude Code starts `bf human-turn` with the hook payload on stdin, and the engine records the message as a human turn, as given. Text from another session, a subagent, a hook or the app is not recorded as a human turn, so it never counts. Approvals and the other acts that need the human's word go through `bf word` with a quote of that message.

**`bf hook <event>`.** One entry for each event the harness can call: permission, elicitation, stop, ask-answer (the answer in a question box), idle, start, prompt, post-tool, subagent-stop, pre-compact and session-end. The dispatcher reads the hook table (`bf hooks list`) and does what it lists. The entries are sealed lines of the workspace log, and the dispatcher reads a quick copy in the state folder. A machine without the key shows the reminders and runs nothing. At the end of a turn it also takes back a rule change that nobody asked for, and on a machine that has the key from its environment it runs `bf sync`. An event with no entry costs one small file read. The hook after a tool, also after one that failed, takes away what the guard filed for that call and nobody used. It never exits with an error. Its answer forms are in `adapter.toml`. The engine's own notices (a leak audit before a push to a public repository, a cleanup reminder before a command that makes something in a new place, and two for `bf sync`) never block.

**`no-engine.sh` on SessionStart and UserPromptSubmit.** The one hook that is no command of the engine. Every other hook calls `bf` by name, and when `bf` is missing or does not start the harness lets the work go on and tells Claude nothing. So this script runs `bf --version`, which costs about 2 ms and runs beside the other hooks. When `bf` answers, the script says nothing, but for one case. When a changed file lies in `states/`, it asks `bf sync --check`, which reaches no remote, once in a session. Where that does not name the file, `bf` is from before `states/` and sends none of it, and Claude gets one line that says so. A folder `bf-states.<session id>` in the temporary folder marks that it was asked. When `bf` does not answer, because it is not there, not executable or built for another kind of machine, Claude gets one line at the session start and with each prompt (what is wrong, what follows, how to install it), and the human gets a notice with the first prompt of the session. The notice goes with a prompt because the harness keeps a notice of the session start out of the message stream that the apps read. An empty folder `bf-no-engine.<session id>` in the temporary folder marks that the notice was given. The script blocks no prompt and no tool.

**The hook stub.** `hooks/map-stale.sh` is wired only in settings that an earlier install wrote. It does nothing.

## The permission rules

`settings.fragment.json` adds two deny rules to `permissions.deny`, so Claude's file tools stay out of the engine's state folder (the key, the log head and the one-use passes):

```
Read(~/.local/state/blackfactory/**)
Edit(~/.local/state/blackfactory/**)
```

The settings file travels with the repository, so `install.sh` writes no path of one machine into it. When `$BF_STATE_HOME` or `$XDG_STATE_HOME` names another folder, it prints the two rules to add to your own settings file. See the permissions documentation of Claude Code (`https://code.claude.com/docs/en/permissions`, "Read and Edit").

It also adds allow rules to `permissions.allow`, so routine factory commands run without a permission prompt: the engine's read commands (of `bf intent`, `bf repo` and `bf judge` only the forms that read: `bf intent list`, `bf repo list` and the bare `bf judge mode`) and the commands of the six fixed things that are not the human's (`bf gate open`, `bf verdict`, `bf check drop`, `list`, `ask` and `decline` but neither `bf check add` nor `bf check security`, `bf verify`, `bf cleanup`, `bf decision` and the like), the worker's commands on duties and the pulse and watch (`bf job handback`, `bf duty list`, `bf duty prove`, `bf pulse`, `bf watch`), the proposal of a rule (`bf rule propose`), which changes no rule file and, with `--level intent`, writes an item into the records of the intent, read-only git, and the Rust build, test and lint commands. The human's acts (`bf word`, `bf gate approve`, `bf judge mode` with a mode) are not on the list, nor is `bf hooks add`, `bf duty add` or `bf duty run`, nor is `bf sync`, which pushes (`bf sync --check` only reads), nor is any shell, interpreter, network tool, delete, push or commit.

## What this does and does not do

The engine keeps honest records. It is not a box around Claude. Claude Code's own permission checks and auto mode stay on and are the layer against deceptive behaviour.

- **The guard reads what a call names.** The documentation says Bash rules are not a security boundary. A path built at run time gets through. An agent with full shell access under your account can reach the state folder.
- **Claude Code's sandbox is not supported yet: leave it off**, because with `bf` excluded from it a check runs outside it, on Linux with all of your account, and without that exclusion `bf` does not see its state folder or a key file in it. A key in `BF_PROJECT_KEY` can be read by every sandboxed command. `bf doctor` names Claude Code's sandbox only when it sees no key, so no such line does not mean that the sandbox is off.
- **The engine runs checks in its own sandbox on macOS**: no state folder, no network, no writes to the factory's folders. It covers what the engine starts, not Claude's own shell calls.
- **A different state folder.** The deny rules in the repository name the default folder only. For another folder, add the two rules the installer prints to your own settings file.
