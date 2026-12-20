# Claude Code harness

This folder holds everything Black Factory needs inside Claude Code. The engine (`bf`) holds the rules. These files only say how to call it.

| Path | What it is |
|---|---|
| `skills/factory/SKILL.md` | The conductor: a short loop and the rules that hold at every step. Used as `/factory`. |
| `skills/factory/*.md` | Reference files the loop names at the step that needs them: design stages, amendments, the build loop, checkpoints, spaces and intents, asking the human, roles. |
| `agents/implementer.md`, `agents/reviewer.md`, `agents/verifier.md`, `agents/judge.md` | The four role files. Each is a short file with no method of its own: the worker's first call is `bf roles claim --token <token>`, which ties it to one kind of work and prints the head of its brief, and the kind's skill says what that kind does. The implementer writes (the builder and the design, security, legal, knowledge and rule kinds), the reviewer reviews and audits, the verifier checks the built result and the judge decides one thing the engine hands it. |
| `skills/<name>/SKILL.md` | The skill folders, one for each thing a worker is told. `bf-commands` holds the command forms, the claim and the rule to reserve and put the records of a step together; it is read by every kind. The `design-*` folders hold the method of each design stage and of an amendment. The kind folders (`build-unit`, `review-unit`, `review-design`, `verify-checks`, `verify-uiux`, `audit-security`, `audit-legal`, `threat-model`, `legal-design`, `fix-design`, `code-knowledge`, `rule-proposal`, `judge-verdict`) hold the method of one kind each. The brief's head lists the skills its kind reads. `skills/factory/` is the conductor's own, above. |
| `worker-rules.toml` | The numbered worker rules that hold for any project, each with the files that carry it. A test reads it against the role files and the skill. |
| `settings.fragment.json` | The hooks and permission rules a project needs. |
| `panel/` | The panel for the Claude desktop app, installed as `.claude/skills/factory-panel/`. |
| `strings/install.toml`, `strings/chat.toml` | The installer's lines, and the copy of the question the conductor asks when the hook's notice is in front of it. The installer copies `chat.toml` beside the skill. |
| `install.sh` | Builds the engine by `cargo build --release --locked -p bf`, refuses a test build, copies the above into a project's `.claude/` and merges the settings. |

Before it copies anything, the installer runs the built binary's `bf --version --json` and installs only when it exits 0 and `test_seam` is `false`. It refuses a test build, or a binary it cannot read, with nothing installed. `BF_INSTALL_BUILD_COMMAND` and `BF_INSTALL_BIN` name another build command and binary, for tests with a stand-in.

The skill expects the page template at `.claude/skills/factory/page.html`. The installer copies it there from `views/templates/page.html` in this repository.

## Install

```bash
harness/claude/install.sh /path/to/your/project
harness/claude/install.sh --workspace /path/to/your/workspace
```

The installer installs the four role files and every skill file of this folder (the `skills/` folders above), takes out the 13 older role files a project still holds, keeping each as a `.bak` copy, prints each file it wrote (or left as it was), names any file it could not install, and ends with what to say next. The first form installs into a project, a git repository that holds the code. The second installs into a workspace, a folder made with `bf init --workspace` that holds only the factory and points at code repositories. The folder is detected by `factory/workspace.toml`; `--workspace` only makes the script refuse a folder that is not one, so a code repository is never picked by mistake. In both forms everything goes into that folder's `.claude/`: nothing is written into a code repository. The script touches nothing outside the folder, makes a `.bak` copy of anything it would change, merges into `.claude/settings.json` without removing anything, sets the status line (`bf progress`) only when the project has none (an existing one is kept, and the installer says so), and does nothing the second time you run it. `bf` must be on your `PATH` for the hooks to work. In a workspace, start Claude Code in the workspace folder so that `CLAUDE_PROJECT_DIR` is the workspace. A session in a git worktree of the workspace works too: the engine and its hooks act on the main checkout, and `bf doctor` there warns when the worktree's `.claude/` differs from the main checkout's.

## The panel

`panel/` is a Claude Code mod for the Claude desktop app only. It draws a pane beside the chat that shows where the run stands and what waits on the human, and a status line above the prompt while the pane is closed. The terminal, an editor and a phone get nothing. It reads only through the engine's read commands (`bf status --json`, `bf progress --json`, `bf record list --json`, `bf view <kind> [id] --json`), writes no file and sends nothing on the human's behalf.

- **Install and update.** `install.sh` copies every file of `panel/` except `tests/` and `fixtures/` into `.claude/skills/factory-panel/` of the project or workspace, by the rule it uses for its other files: created when missing, replaced with the old copy kept as `.bak` when different, left when equal. A file the installed folder holds that the panel no longer has is named in the output and left. Run the script again after you update this repository. It refuses a symbolic link at `.claude/skills/factory-panel` or on the way to it, writes nothing outside the folder and changes no setting.
- **When it loads.** In the next session started in that folder. A session that is already open does not pick it up.
- **Open it.** In the desktop app, in a factory folder, the panel opens by itself. Its option says `auto`, `command` or `off`; the command `/factory-panel` opens it. A pane you closed stays closed for that session. Where the folder is not a factory or `bf` cannot be run, it opens nothing and the command says which of the two it is.
- **Options.** The mode above and the poll in seconds (at least 3, `0` for off, `5` by default). The panel keeps nothing beyond what you chose in it, for the session.
- **Protected.** The guard refuses an agent's write into `.claude/skills/factory-panel/`, as it does for the hook settings. It also refuses any write, delete or move in the installed `.claude/agents/`, `.claude/skills/`, `.claude/hooks/` and `.claude/commands/` folders, and any run of a file there but a script under `.claude/skills/<name>/scripts/` (D-247). Reading it is allowed. Changes to the installed copy are yours to make, outside an agent's tool call.
- **Remove.** Delete the folder `.claude/skills/factory-panel/`. Nothing else was changed.

## The two hooks

**`bf guard` on PreToolUse.** Before every tool call that writes or runs something (`Write`, `Edit`, `MultiEdit`, `NotebookEdit`, `Bash`) and before the three tools that read files (`Read`, `Grep`, `Glob`), Claude Code starts `bf guard --root "$CLAUDE_PROJECT_DIR"`. It reads the tool call, the project's signed guard table `.bf/guard.json` and the key that checks the signature, and answers deny with a reason, or nothing (the harness's own permission prompts stay on). The table is rewritten by the engine whenever state changes, so the costly thinking happens once, not on every call. It is what stops an agent editing a gate, the policy or a receipt, recording an approval, pushing, touching files outside its unit's scope, or opening the state folder. `--root` lets it find the project for a call whose working directory is elsewhere.

**`bf human-turn` on UserPromptSubmit.** When the human sends a message, Claude Code starts `bf human-turn` with the hook payload on stdin and the engine records the message as a human turn, as given. Only a message recorded this way lets a decision command pass (`bf gate approve|reject`, `bf test-mode grant`, `bf amend approve`, `bf policy accept`, `bf head accept`, `bf unit release`, `bf gate skip`), each with a `--quote` of the words the conductor took as the decision. The engine stores the quote and the whole message and shows both beside the decision. Text from another session, a subagent or the app is not recorded as a human turn, so it never counts. The engine also looks at the transcript file the payload names and notes what it finds; a harness that writes its transcript before running the hook may ask for it to be enforced with `transcript_match = "strict"` in the accepted policy.

**The other hooks, `bf hook <event>`.** While the human-absent flag is on, the fragment also wires the harness's PermissionRequest, Elicitation, Stop, PostToolUse (the ask menu), Notification (idle) and SessionStart hooks to `bf hook`, one entry for each; their names and answer forms are in `adapter.toml`. A hook the harness never calls is named by `bf absent status`. See `docs/engine.md`.

## Why one guard process per tool call

A guard that starts a second process, calls git or touches the network adds its cost to every tool call, and a run makes thousands. So there is exactly one matcher entry with exactly one command, and it starts no child process and calls no git (about 2 to 3 ms per call). The read tools are in the matcher so the guard can refuse a read of the state folder. Do not add a second guard entry for other tools or a second command to the same entry. Installing twice does not duplicate either hook.

## The permission rules

`settings.fragment.json` also adds two deny rules to `permissions.deny`, so Claude's file tools stay out of the engine's state folder (the key, the log head and the role tokens):

```
Read(~/.local/state/blackfactory/**)
Edit(~/.local/state/blackfactory/**)
```

`install.sh` also adds the same two rules for the folder it finds from `$BF_STATE_HOME` or `$XDG_STATE_HOME` when you set either. Confirmed in the official permissions documentation (`https://code.claude.com/docs/en/permissions`, "Read and Edit"): `~/` means your home folder and `//` an absolute path; an `Edit` rule covers `Write`, `MultiEdit` and `NotebookEdit`; a `Read` deny rule applies, best effort, to `Grep` and `Glob`, and also blocks `Edit` and `Write` on the same path; the deny lists of project and user settings merge.

`settings.fragment.json` also adds allow rules to `permissions.allow`, so routine factory commands run without a permission prompt and without a stop by the auto-mode classifier:

- the engine's own commands for agents and the conductor (`bf status`, `bf report`, `bf evidence run`, `bf unit land` and the like), each named by its subcommand;
- read-only git (`git status`, `git diff`, `git log`, `git show` and the like);
- the Rust build, test and lint commands (`cargo build`, `cargo test`, `cargo nextest run`, `cargo fmt --check`, `cargo clippy`).

The guard hook still runs before every one of them, and the engine still refuses what it refuses. The human's decisions (`bf gate approve`, `bf amend approve`, `bf unit release`, `bf policy accept`, `bf head accept`, `bf test-mode grant` and the other forms that take the human's words) are not on the list, nor is any shell, interpreter, network tool, delete, push or commit. `crates/bf/tests/harness_allowlist.rs` checks this.

## What this does and does not do

The hooks and rules keep the factory's own records safe: the log, receipts, gates, policy, the state folder and other units' files. They are not meant to keep an agent in a box. Claude Code's own permission checks stay on (the guard abstains on what it does not deny) and are the layer against deceptive behaviour.

- **Deny rules and the guard read what a call names.** The documentation says Bash rules are not a security boundary, and the guard reads command text too. A path built at run time gets through. An agent with full shell access under your account can reach the state folder.
- **Claude Code's sandbox is not shipped.** It can enforce a path boundary for shell commands, with the keys documented at `https://code.claude.com/docs/en/sandboxing` (`sandbox.enabled`, `sandbox.filesystem.denyRead`, `sandbox.filesystem.denyWrite`, `sandbox.excludedCommands`). It is off by default and changes how every shell command runs, and `bf` itself runs through the shell and needs the state folder, so a `denyRead` on that folder would break it unless `bf` were excluded. If you want that separation, set it up deliberately.
- **The engine runs checks in its own sandbox on macOS**, separate from the one above: no state folder, no network, no writes to `factory/` or other working copies. It covers what the engine starts, not a worker's own shell calls.
- **The transcripts** are the harness's own files. The guard denies writes under the transcript root from a guarded call.
- **A different state folder.** The deny rules name the default folder and the one the installer saw. If you change `BF_STATE_HOME` later, run the installer again.

## Roles and the engine

The role files match the engine as documented in `docs/engine.md`: `bf next --json` gives directives with `role`, `action`, `unit` or `checkpoint`, `tier`, `working_copy`, `brief`, `limits` and, for builders and reviewers and the verifier, a `token` (shown every time until a report spends it); `bf brief` writes each worker's context; workers report with `bf report --token`, after the claim `bf roles claim --token <token>` that is each worker's first call. What a worker may run is what its role file and its kind's skill say: the role file lists the rules every worker keeps (`worker-rules.toml` holds the numbered ones that hold for any project) and the kind's skill lists the `bf` commands of that kind, such as `bf evidence run` and `bf report` for a builder; the engine and the guard refuse what the worker's role and kind may not run, and the skill lists those commands. `bf policy accept`, `bf head accept`, `bf unit release`, `bf amend approve` and `bf gate skip` are the human's acts. If the engine changes, change `skills/factory/SKILL.md`, not the engine.
