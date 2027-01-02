# Your first run

The exact steps for trying Black Factory on a project of your own for the first time. For the full picture, see [using.md](using.md). You need Claude Code, `git` and `python3`, and Rust only when you build the engine yourself.

## Choose a layout

- **Project folder.** The factory's files (`factory/`, `.claude/`) live in your code repository and are committed with your code. Simplest for a private project with one repository.
- **Workspace.** The factory lives in a folder of its own, normally a private repository, and points at one or more code repositories. Nothing but branches and commits is written into the code repositories. Use it for a public project, for several repositories, or whenever you want the code history free of factory files.

## Before you start

1. **Pick a small project.** A few hundred lines is plenty. A throwaway project is better for the first try.
2. **Make sure the code repository has one commit on its main branch and is clean.** Check with `git log --oneline` and `git status`.
3. **Add build output to the code repository's `.gitignore`** (`target/`, `node_modules/`, `__pycache__/`, `dist/`). A receipt is bound to a hash of every file that is not ignored, and a stray build folder voids it.
4. **Expect to be asked for your words.** Every approval is your own typed message in the Claude Code session you talk to, your pick in a question box, or your press on Approve on the page of the gate. Nothing else counts, not a mark on a page, not a message from another session. Say it plainly ("Yes, build it."). The session records the words it took as your decision, and the gate page shows them.

## Install it

1. Get the engine, `bf`, in one of two ways.

   **The released program.** It needs no Rust. There is one for Linux x86-64 and one for a Mac with Apple silicon. Take the version of the newest release on the repository's releases page. `<owner>/<repo>` are the last two parts of this repository's address on GitHub.
   ```bash
   version=<version>                       # the newest release, without the v
   from=https://github.com/<owner>/<repo>
   file=bf-x86_64-unknown-linux-gnu        # on a Mac with Apple silicon: bf-aarch64-apple-darwin
   git clone --branch "v$version" "$from" blackfactory && cd blackfactory
   curl -fL --remote-name-all "$from/releases/download/v$version/$file" "$from/releases/download/v$version/SHA256SUMS"
   grep " $file\$" SHA256SUMS | sha256sum -c -     # on a Mac: shasum -a 256 -c -
   mkdir -p ~/.local/bin && install -m 755 "$file" ~/.local/bin/bf
   ```
   The check has to print `OK` beside the file name. The clone holds the installer of step 3, and it has to be of the same version as the program.

   **Or build it,** in a clone of this repository:
   ```bash
   cargo build --release
   mkdir -p ~/.local/bin && ln -sf "$PWD/target/release/bf" ~/.local/bin/bf
   ```
2. Make sure that `bf` is on your `PATH`. This is the one thing the installer cannot do for you. If `~/.local/bin` is not on your `PATH`, add it to your shell's startup file. Open a new terminal and check:
   ```bash
   bf --help
   ```
3. Set up the factory, from a shell where the tools your project's checks need (`python3`, `cargo`, `node`) are on the `PATH`. The order matters. With the released program add `--engine "$(command -v bf)"` right after `install.sh`, so that it builds nothing.

   **Project folder:** install the harness, create the factory, commit.
   ```bash
   harness/claude/install.sh /path/to/your/project
   cd /path/to/your/project
   bf init --name myproject
   git add -A && git commit -m "Add Black Factory"
   ```

   **Workspace:** create the workspace, put each code repository inside it and point the workspace at it, install the harness into the workspace, commit. `bf repo add` makes the workspace's git ignore the code repository's folder.
   ```bash
   mkdir myapp-factory && cd myapp-factory
   bf init --workspace --name myapp
   git clone <url> app            # or: mv /path/to/app ./app
   bf repo add app ./app
   /path/to/blackfactory/harness/claude/install.sh --workspace "$PWD"
   git add -A && git commit -m "Add Black Factory"
   ```
   A code repository outside the workspace works too (`bf repo add app ../app`).

   The installer lists what it created. It adds the hooks and the permission rules to `.claude/settings.json`, sets the status line (`bf progress`) when the project has none, leaves a file that you changed by hand and shows the difference, keeps a `.bak` copy of the settings, unless git holds the very text, and of a file that you let it replace, and warns when git would take such copies into a commit, touches nothing outside the folder it is given and can be run again safely.
4. Restart Claude Code if it was already open in that folder, so it reads the new settings.

## Install the panel

The panel is a pane beside the chat that shows what each session does now, what waits for you and where the run stands. It is a plugin of Claude Code and the factory works without it. A test session has seen it work in a real terminal, and no person has yet: in the desktop app, in an editor and on a phone it has passed automatic tests only, so it may look wrong there or not open at all. The installer prints the install line at the end, with `<owner>/<repo>` filled in: the repository on GitHub that Black Factory comes from.

- **For your account, which is the way to reach cloud sessions.** Sign in at claude.ai, open **Customize**, then **Plugins**, choose **Add**, then **Add marketplace**, and enter `<owner>/<repo>`. Add `factory-panel` there and turn on **Sync automatically**, so that new versions arrive by themselves.
- **For one computer only.** Run this in a terminal:
  ```bash
  claude plugin install factory-panel --marketplace <owner>/<repo>
  ```
  To get a new version later, run these two:
  ```bash
  claude plugin marketplace update blackfactory
  claude plugin update factory-panel@blackfactory
  ```

Claude Code may print two lines that look worse than they are:

- **A hook that may approve or rewrite tool calls.** The line says what a plugin with code of its own could do, and not what this one does. The panel's code runs when a session starts or an app attaches to it, when a turn ends, by its own timer, when you type `/factory-panel`, when you press or close something of the panel, and when its pane, its line or, on a phone, the row of a tool call is drawn. It sees such a row only once the call has ended, and adds its card below it. It is asked about no tool call before it runs and about no message of yours, so it approves and rewrites none. By itself it runs only `bf` commands that read, listed in `harness/claude/panel/src/reads.ts`.
- **"3 userConfig options not yet set".** Nothing is missing: each has a default, and you need to set none. `panel` says whether the pane opens by itself (`auto`), only when you ask (`command`) or never (`off`). `pollSeconds` says how often it looks for news while it is on screen, 5 seconds unless you change it. `bf` is the name or path of the engine, for a machine where it is not `bf` on the `PATH`. `/plugin configure factory-panel@blackfactory` in Claude Code changes them.

Then start a new session in your project and type `/factory-panel`. It opens the pane, or says why it cannot. In the desktop app the pane also opens by itself. In the terminal and VS Code the panel shows one line above the prompt, and a press on that line opens the pane too.

A phone draws no pane. There the app is expected to show a short card in the chat, under the last step in which Claude wrote or looked up where the work stands: what happens now and next, the progress, what waits for you with its link, and the other sessions. Nobody has seen it on a phone yet. A cloud session does not draw a plugin every time. Where you see neither, ask Claude where the work stands.

Earlier versions copied the panel into `.claude/skills/factory-panel` of each project. Run the installer again and it takes that copy out. When somebody changed a file in it, the folder stays, and the installer and `bf harness check` name the files. That old copy wins over the plugin until you delete the folder.

## Run it

1. Start Claude Code in your project folder, or in the workspace folder for a workspace: the folder that holds `factory/` and `.claude/settings.json`, not the folder above it and not a code repository. Type `/factory`. If you open it elsewhere the hooks never load and none of your messages are recorded.
2. Describe what you want in one message: the problem, who it is for, how you will know it works.
3. The main session asks only what it cannot settle itself, works the design out in its own order and gives you a **design page**: an article about the design that the page tool checked, which holds every promise word for word, or the gate page that the engine's data makes. Read it. When the article links a gate page and says that your yes covers that one, it does. Pages are published through the Claude app's artifact feature. Without it, the session asks and describes in chat. On the gate page read items are hidden as you mark them, and "Show" in the bar brings them back. Add notes where you like. Marks and notes are only notes for the session, never your approval.
4. Reply in chat in your own words. "Yes, build it" approves the design. "Change the second item to ..." asks for a new version, and so does "Yes, but change the second item": a yes that comes with a change approves nothing yet. Changed items come back as unread, and the new page needs a new yes. A question approves nothing.
5. After your word, the main session or a conductor builds. It may show you working pieces on the way. It asks you only for what it cannot decide, one question at a time, or many together on a question page.
6. At the end someone who did not build it verifies the result against the promises. You get a **result page**: what was built, the proof for each promise, who verified, what was decided without you, and what the work left on your disk with its size. Say your final word there.

## Come back later

Open Claude Code in the same folder and say "continue the build", or type `/factory`. The new session has no memory of the old one. It reads the state from the engine and the intent's files, tells you in a few lines where things stand and what it needs from you, and goes on. To stop for the day, just stop. Do not delete `~/.local/state/blackfactory`: it holds the key that seals the log and receipts. The `~` is the home folder of your account as the system knows it, whatever the variable `HOME` says.

## Cloud sessions

To run the main session and the verifier on cloud machines, put the project's key into the environment of those two only. The setup step of every cloud environment has to install `bf`, with the script that `bf cloud setup` prints, and also the harness when git ignores `.claude/`. Without that the hooks do nothing and none of your messages are recorded. The steps are in [using.md](using.md), "A cloud machine with the key".

## Away for a while

Say in chat that you are away, or type `/human-absent`. The session goes on with best guesses and marks them. A step that cannot be undone, or would be expensive to redo, waits for you. When you are back, say so: `I'm here` as your whole message ends the absence at once. The first thing you see is the list of what was decided without you, each line with Keep or Redo.

## When something is refused

The engine says "no" only to its own acts: opening a gate, recording a verification, calling the work finished, and a hand-back that lacks a firm duty and gives no reason. Each refusal says what, why, the steps to take and how to check. Do what the steps say. Common causes:

- **No message of yours was recorded, or no human turn after the gate opened.** Claude Code was probably opened in the wrong folder, so the hooks never loaded. Open it in the folder that holds `factory/` and `.claude/settings.json` (for a workspace, the workspace root), check that `.claude/settings.json` has the hooks, and say "continue the build".
- **`bf: command not found`.** `bf` is not on your `PATH`. Do steps 1 and 2 of "Install it".
- **The log does not match its head.** Run `bf doctor` and tell the session what it says. Only you decide what to do.

The engine also refuses a few plain input errors, a call by the wrong caller, and what would write its log, state folder or keys, or pose as you. No command is stopped because of what Claude edited. A session or agent under another may also be stopped by a limit that its lead set, and the answer says whom to ask.

## What to know before you rely on it

- The engine remembers six things: your word, the promises you approved, the final verification, one design gate before the final one, the absent flag with the list for you, and what the work put on your disk. The rest is the session's call.
- Look at the words the engine took as your decision: each gate page and `bf gate show` print them.
- Claude Code's own permission checks and auto mode stay on and are the layer against deceptive behaviour. The factory does not claim to stop a determined agent.
- A run started on an engine of the earlier flow is history, and this engine does not go on with it. See [using.md](using.md).
