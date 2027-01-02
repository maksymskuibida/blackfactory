# Using Black Factory

This page takes you from nothing to a running factory on a project of your own. For a short checklist of the first run, see [first-run.md](first-run.md). You need Claude Code, `git` and `python3`, and Rust only when you build the engine yourself.

## 1. How it works in one minute

You say what you want and make the design decisions. A Claude Code session plans and orders the work itself, and the engine (`bf`) remembers the few things that must stay honest, so that no session or agent forgets one.

- **Design.** The main session, the one you type in, works the design out in its own order and gives you a page with read marks. You say what to change. When you approve, the promises on the page are fixed.
- **Build.** The main session builds, alone or through conductors it starts. Nothing in the engine fixes the order, the split or the checks. You are asked only for what it cannot decide.
- **Verification.** Someone who did not build it checks the result against the promises, with proof for each. Nothing is shown to you as done without it.
- **Records.** Everything is stored as small text files, in git, inside your project or in a workspace of its own (section 3). The engine's secrets live outside, in a state folder (section 9).

## 2. Install the engine

Take the released program, or build it.

### The released program

It needs no Rust. There is one for Linux x86-64 and one for a Mac with Apple silicon.

1. Look up the newest version on the releases page of this repository. `<owner>/<repo>` are the last two parts of its address on GitHub. Clone that version: the installer of section 3 is in it, and it has to be of the same version as the program.
   ```bash
   version=<version>                       # the newest release, without the v
   from=https://github.com/<owner>/<repo>
   file=bf-x86_64-unknown-linux-gnu        # on a Mac with Apple silicon: bf-aarch64-apple-darwin
   git clone --branch "v$version" "$from" blackfactory && cd blackfactory
   ```
2. Download the program and check it. The check has to print `OK` beside the file name.
   ```bash
   curl -fL --remote-name-all "$from/releases/download/v$version/$file" "$from/releases/download/v$version/SHA256SUMS"
   grep " $file\$" SHA256SUMS | sha256sum -c -     # on a Mac: shasum -a 256 -c -
   ```
3. Put it on your `PATH`, for example:
   ```bash
   mkdir -p ~/.local/bin && install -m 755 "$file" ~/.local/bin/bf
   bf --version
   ```
4. In section 3, add `--engine "$(command -v bf)"` right after `install.sh`, so that the installer builds nothing.

### Or build it

1. Clone this repository and go into it.
2. Build:
   ```bash
   cargo build --release
   ```
3. The binary is `target/release/bf`. Put it on your `PATH`, for example:
   ```bash
   mkdir -p ~/.local/bin && ln -sf "$PWD/target/release/bf" ~/.local/bin/bf
   ```
4. Check it:
   ```bash
   bf --help
   ```

## 3. Choose a layout and install the harness

There are two layouts. Pick one before you start.

| | Project folder | Workspace |
|---|---|---|
| Where the factory's files live | In the code repository: `factory/` and `.claude/` are committed with your code | In a folder of its own, normally a private repository, that points at one or more code repositories |
| Where Claude Code runs | In the project | In the workspace folder, the root that holds `factory/` and `.claude/` |
| What the code repositories get | The factory's files | Nothing but branches and commits |
| Use it for | A private project with one repository | A public project, several repositories, or any code history you want free of factory files |

Say whether each code repository is public, so that you get a leak notice before a push: `public = true` or `public = false` on the repository in `factory/workspace.toml`, or in `factory/config.toml` in a project folder. `bf repo add NAME PATH --public true` writes it for you.

Install the harness into the folder that holds the factory, never into a code repository of a workspace:

```bash
harness/claude/install.sh /path/to/your/project              # project folder
harness/claude/install.sh --workspace /path/to/workspace     # workspace
# with the released program, for example:
harness/claude/install.sh --engine "$(command -v bf)" /path/to/your/project
```

It copies the skills (`factory` for the main session, `conductor` for a conductor, and the knowledge skills a worker can load), the UI/UX guides, the agent files and the page tool into that folder's `.claude/`, takes out the files that the factory wrote for the earlier flow (leaving a file of your own with such a name), and adds the hooks and permission rules to `.claude/settings.json`. It touches nothing outside the folder and is safe to run again. It writes over a file only when that file is word for word the text of a release: one that you changed by hand stays, with the difference shown, until you say `--keep <file>` or `--replace <file>`. Rules of your own go into `CLAUDE.md`, `factory/policy.md` or another file in `.claude/rules`, which no update touches. It sets the status line (`bf progress`) when the project has none and keeps an existing one. The hooks and rules are explained in `harness/claude/README.md`. `bf harness check` tells you when a folder's `.claude` differs from what the engine ships, and changes nothing.

**A session in a git worktree of the workspace.** The engine acts on the main checkout, the same records, log and human turns, as if the session ran there. The session runs the worktree's own committed `.claude/` instructions, so install into the worktree too, or commit the new instructions and bring them into its branch. The worktree's own `factory/` copy is never read. `bf doctor` lists the instruction files that differ from the main checkout.

## 4. Start

1. Get the project ready. It must be a git repository with one commit. Each code repository of a workspace needs one commit on its main branch and a `.gitignore` of its own. A receipt is bound to a hash of every file that is not ignored, so add build output (`target/`, `node_modules/`, `__pycache__/`) to `.gitignore`.
2. Run `bf init` from a shell where the tools your project's checks need (`python3`, `cargo`, `node`) are on the `PATH`. It creates `factory/`, the derived folder `.bf/` (added to `.gitignore`) and the state folder. For a project folder: commit, install, `bf init --name <project>`, commit again, then start. For a workspace: `bf init --workspace --name <name>` (it also makes the folder a git repository if it is not one), add each code repository with `bf repo add`, install, commit.
3. A workspace may have a remote of its own. It may be one that holds code too: the records then go to a branch without that code. Keep it private, because `bf sync` pushes the factory's own files there: the records, the jobs, the rules and the log, which quotes your words. It pushes the whole branch, so other commits on that branch go too, and it names them first. In a project folder it publishes no file of your product to the main branch: it sends nothing then, names the commits, and prints the push that sends them on purpose and the command that keeps them back. The session runs the command, after each piece of work and at least every 20 minutes when sessions on other machines take part. The one place the engine runs it by itself is the end of a turn on a cloud machine that has the key (section 9). `bf repo add` hides the code repository's folder from the workspace's git, so nothing of it is committed into the workspace. A code repository beside the workspace works too, but then the code is not in what you see. The engine reaches a code repository's own remote in two ways. `bf repo sync [name]` fetches it and only moves the main branch forward, so nobody runs `git fetch` and `git merge --ff-only` by hand. It is a step of an intent's work, so it is refused before the first intent is started, and in a session that works on none unless `--intent NAME` names one. `bf watch --remote` fetches its branches and moves nothing. `bf repo list` shows the repositories.
4. Start Claude Code in the folder that holds `factory/` and `.claude/settings.json`, not the folder above and not a code repository. In another folder the hooks never load and none of your messages are recorded. Type `/factory` and describe what you want. When a tool call of a session goes through without the guard, `bf next`, `bf status`, `bf doctor` and `bf harness check` say so and name the folder to start it in. They stay silent for a session that never works inside the project, and for one in Claude Code's sandbox that was started in a folder below it.
5. The main session starts an intent on your words (`bf intent new NAME --quote "<your words>"`), asks what it cannot settle itself and goes on from there.

## 5. The design gate

Before the gate, the session asks you what only you can answer. For a new product it goes in up to four rounds, each before its part is drafted: the product and its people, how it behaves and looks, how the code is made, and how it runs. A small job gets none. The design then says how people use the product from start to end, also when something goes wrong, and how the code is laid out, written, split and tested. Where it decides nothing on one of these, it says so. These are instructions to Claude, which the engine does not check.

A design reaches you as an article that the session writes for you to read, or as the gate page that the engine's data makes, or as both. An article that the page tool checked leaves out no promise, question or open entry, and shows all of them word for word in a fold. Nobody but a reader can check that its sentences are true, so the exact words count, and the report of whoever read it can stand on the page. When the article only links the gate page, your yes covers the gate page. When you say yes to a design with a checked article, there or in the chat, and a later one follows, it marks what is new, changed or gone since that yes. Each version that you were shown has a colour of its own. A legend names the versions with their days and switches the marks of each, and each changed point says in which version it changed. What came with a version that you approved is off until you switch it on. The page of a design holds no open question: the session asks you before, on a question page or in the question box. The page shows what you chose where it takes effect, and marks what the session chose by itself, with the other option, so that you can object. Write that into the note of the point and press Reject: your notes go along, each with its point. An article without a gate, such as an explanation, can hold questions, and its button Done sends your answers, which count like words typed in the chat. Design and result pages are private artifact pages, so they need a Claude app with the artifact feature. Without it, the session shows you the whole text in the chat, and your yes counts the same. On the gate page each item is one sentence, with the detail behind a fold, and a read mark you press when you have read it. Filters show what needs you, what is unread and what changed. Pages open with only what is unread or changed. The page says how much is hidden, one press shows all, and it remembers that. What waits for your answer is never hidden. Your marks and notes help the session. They are never your approval.

You approve in chat, in your own words. The engine records your message once, with the words it took as the decision, and every act the message holds:

| You say | It means |
|---|---|
| "Yes, build it." | The design gate is approved as it stands |
| "Approved, build later." or "Yes, but don't build yet." | The design gate is approved, and nothing is built until you say so |
| "Build it now." | A build that waited for your word starts |
| "Yes, but rename the button." or "Yes, except N-7." | Nothing is approved. The change is made, and you see the page again |
| "Seen. Keep the guesses." | The list for you was seen, and the open changes are approved by id |
| "Change N-3 to ..." | The session edits the promise and shows you the changed words, in the chat or on the design's own page |

**A design you approved that changes** comes back as its own page, at the same link, with the changes marked where they stand and a short list of the decisions near the top. One or two promises that change in a few words are asked in the chat, with the changed words alone.

**A yes must not hold a no.** The engine reads your whole message. When it holds a word such as "not", "redo", "wait" or "later", it approves nothing as a whole. One wait is no no: a plain yes that puts off only the build of a design is whole. With anything else beside it, as in "Don't build yet, I want to read it first", nothing is approved and the session asks you. "Later", "not now" or "wait" alone name no build and approve nothing. Phrases such as "no problem" and "no changes needed" are no such words. A yes that also asks for a change is a no to the whole page, also "Yes, but redo N-1", and so is a yes with such a word or one put as a question: the session tells you which words it read as the change, makes it, shows you the page again and needs a new yes. If you meant no change, say "Approve it as it is." When the engine cannot take your message as a yes, the session asks you once more: answer with the approval alone, and send other wishes in a message of their own. The words are lists in `factory/policy.toml`, so you can add the ones you use. Words of refusal that you add count at once. A change that makes a yes easier counts once you asked for it, and `bf doctor` names a list that does not count yet.

The gate page also has the buttons Approve and Reject at its end, and an article that the page tool checked can have them. For a design a third one stands between them, Approve, build later: it records your yes, and nothing is built until you say so in the chat. Beside each yes stands what it starts. A press on an older version answers nothing, and the session tells you. The first press says what your answer covers, the second sends it, and the session says in the chat what it recorded. In a cloud session the press counts when the session reads the comment thread of the page. You need not have typed anything in that session. A comment that you type on the page yourself answers nothing: the session asks you in the chat. Whoever can edit the page can press them, so share it with nobody you would not let decide.

A question approves nothing. A message from another session, an agent's report or the text of a hook is never your word. The gate page and `bf gate show` print the words the engine took as the decision, and the whole message.

After your word, the promises are fixed. Any later edit to the text of a promise is judged: a `fix` (a wrong name, a clearer sentence with the same meaning) is a note, and a `change` comes back to you and is open until you answer it with Keep or Redo. Work goes on meanwhile as a marked guess.

### Changing the rules

The rule files are the policy, the file `rules.md` in the folder of each space, the factory repository's instruction file, its rules folder and the paths on the line `rules:` in the head of `factory/policy.md`. The engine keeps the text you accepted of each one. The section of the policy on the way of building is not watched.

- **Ask for a change in your own words.** The session makes the edit and asks a one-shot judge agent whether your words ask for it (`bf verdict ask --rule <path> --quote <your words>`). The judge gets both texts and your whole message. An asked change becomes the accepted text and travels with the sync.
- **A change you did not ask for goes back.** At the end of the turn that made it, the engine restores the accepted text and keeps the change as a proposal on your list. "I do not want RP-1", or saying you saw the list, closes it and leaves the accepted text. "Yes to RP-1" asks for it.
- **A session proposes a rule when it sees one worth keeping** (`bf rule propose`). It stands on your list with the reason and with where it would hold, the whole factory or one space by its name, and the rule file is unchanged. A session proposes the change or the end of a rule in the same way. Ask for it in your own words, and the judge puts it in force. "Yes to RP-1" asks for it too, and so does "Keep RP-1", but not for one that takes a rule out, where "keep" can mean the rule. "I do not want RP-1" closes it without effect. A yes to a gate leaves it on your list. At the end of an intent the session is asked to look for such rules once more. A rule for one intent only is the main session's own: it holds at once, stands on your list, and your word changes it or takes it out.
- **A change you make by hand between turns stays in the file** and shows once on your list with both texts. The engine and the sync go on with the accepted text until you accept it: "Keep RC-1a2b3c4d", with the id from the list, or "I approve the change of CLAUDE.md". That holds for an edit and for a file that you deleted. For an edit that the list has shown you, "Keep CLAUDE.md." as the whole message does it too. For a deleted file it is asked again, because it can mean the file.
- **A change that a sync brings without a verdict** becomes a proposal too.
- **Running sessions are told once** that the rules changed, at their next step.
- **What the engine does not take back:** a change that makes the file no text or larger than 256 KB, a linked folder, or a file turned into a link. It shows it on your list, never accepts it, and keeps using the accepted text. The rule files tell every session not to change them unasked, and Claude Code's own permission checks guard that rule.

## 6. Building

The main session decides how: it may build alone or write a job file for a conductor, a session under it that runs a job and comes back with a verified result. Gates that you or the session propose may show you working pieces on the way. The ledger, a file the session keeps, says where the work stands. `bf next` prints what may have been forgotten, and `bf status`, `bf waiting` and `bf progress` answer from the same standing. They give no orders.

**Small things, and an intent that stays open.** Ask for a small fix in the chat, also after your final yes. It needs no page and no gate: the session makes it, someone else reads it, and you are asked before it is merged, unless a rule of your project says that agents review that code and a merge on green checks needs no further question. Such a rule covers a small fix only when it changes nothing that an approved design decided. The session asks once for each project, at its first design, who reviews the code: you all of it, you some named paths, or agents all of it. Until you answer, every merge waits for you, and you can change the rule at any time. A fix that changes a promise asks for one yes to the new sentence, and a session that works on no intent first finds out which intent it belongs to, from your words or by a question box. You can also keep one intent open for as long as the product grows. You approve one design gate, then ask for one thing after another. To close it, say "I am done, bring me the final gate". In a new session just say what you want. You never have to name an intent.

**Which intent a session works on.** The session reads it from your words, and one line on your screen says where it works now, because of which words, and how to change it. If it is wrong, say so in your own words, such as "No, I meant the other one." When several fit, you get a question box that says what each is about. A yes in the same message counts when its own sentence is a plain yes that names the gate or the intent, as in "Go on with shop. Yes, I approve the plan." Any other yes from before the session worked on the intent does not, so you are asked for it once more. When the same step waits in two intents, the box names the intent and the gate. When you name another intent in a yes, it counts for neither, and you pick the one you mean.

## 7. When you are away

Pick a permission mode that does not ask before you leave: a tool that asks waits for you. Then say in chat that you are away, or type `/human-absent`. The session goes on with best guesses and marks them. A guess that changes a promise is built on its own branch and not merged. A step that cannot be undone, or would be expensive to redo, waits for you, and only the work that hangs on it waits. The engine does not stop the session at the end of a turn while you are away. While the flag is on, the engine answers a permission prompt with no and declines a request of a tool server, so that no prompt waits for you. If the session wants a reminder at the end of a turn, it registers it in the hook table (`bf hooks add`), where every registered hook is listed.

Say when you are back. `I'm here` as your whole message ends the flag at once, and in any other words the session records it for you, so you never say it twice. The first thing you then see is the list: each important decision made without you, with what, why, how to take it back and what a redo costs, and Keep or Redo for each. The final gate does not open while a changed promise waits for your answer, and its page shows the rest of the list.

Some things still stop a session while you are away: the harness's own usage limit and sign-in, a prompt inside a browser page or another app, the sign-in window of a tool server, and a harness that hands an event to no hook. Try the flag once while you are present.

To stop for the day, just stop. The state is in `factory/` and the state folder, and `/factory` resumes it. A new session knows nothing and reads the state from the engine.

## 8. The final verification and the result page

`bf verify start` prints the brief and a one-use token for the verifier. By default the verifier is a separate session you can watch, and an agent when you say so. It is never the one that asked for the verification. It works in a clean checkout of the content and runs the checks that the main session registered (`bf check list`) through the engine, which makes a checkout of its own for them, so each receipt is sealed and bound to the files it ran on. It writes one result for each promise with the proof.

The final gate opens only when a design gate was approved earlier, no edited promise lacks a verdict, no change is open, a current passing verification exists and the folder is a clean checkout of what was verified. The result reaches you as an article that the session writes, or as the page that the engine makes. The article cannot leave out an edit of a promise, an open entry, a promise that did not pass or a caution of the engine. The engine's page shows what was built, the proof for each promise, who verified, the list of what was decided without you, and what the work left on your disk with its size. The merge itself is not the engine's business. The engine merges and pushes nothing of a code repository. The session asks you before it merges onto a main branch, and you may merge in your own terminal. In a project folder the factory shares the repository with your code, so there `bf sync` pushes the checked-out branch with the commits on it. The final gate keeps the commits, so what is merged later can be compared with what you approved.

**What your yes closes.** A yes to any gate also closes the entries under "Open list" on its page, as if you had said Keep. The note there names those it leaves open, such as a proposed rule. A rule file that was changed by hand is not in force through that yes: type `Keep RC-..` with the id the page shows. The session then tells you each entry that was closed.

**What your yes to the final gate covers.** Exactly the files and the promises that the page showed. Your yes is recorded and the gate does not count when something changed since the page was made, when a later verification is under way or failed, or when you still wait for a redo. The status says why. The session settles it, verifies again where that is needed, and brings you a new page. What changes after a yes that counted takes nothing back.

**When the work is finished.** When the last final gate is approved and nothing on the cleanup list is left without a reason to stay. When it had no promises, your yes ends it too, and the status says that nothing was checked. Opening a final gate again, or a new entry on the cleanup list, makes it unfinished until that is settled. A worktree that was made since the work began and that no list names holds the word back too: the status says that the work is approved and how many worktrees are still on the disk. Your yes stays. A worktree that you had before is yours and is only shown.

## 9. Where things are

- **The records of an intent:** `factory/spaces/<space>/intents/<intent>/records/` (a project folder with one intent uses `factory/`). Every command that reads them prints the folder. Edit that copy, whichever checkout you are in.
- **What the engine writes:** `data/` beside the records (page data of each gate, the ledger as JSON) and the log `log/events.jsonl`.
- **Work for other machines:** `jobs/`, `handbacks/` and `states/` beside the records. `bf sync` carries the factory's own files to the remote and back, and `bf job list` shows what came back.
- **The policy:** `factory/policy.md`, a rule file. A change you asked for is accepted and stands on your list, and one you did not ask for goes back (section 5, "Changing the rules").
- **A machine without the key:** a fresh clone has no key and no `BF_PROJECT_KEY`, so it is a reader. You can read the records, the status and the checklist there, add a decision or a cleanup entry that is marked as not sealed, build, and hand back through files. The acts that need a seal stay with a machine that has the key.
- **The engine's state:** a folder outside the project (`$BF_STATE_HOME`, else `$XDG_STATE_HOME/blackfactory`, else `~/.local/state/blackfactory`) with the key that seals the log, and quick copies of what the log says. The `~` here and in every path of the engine is the home folder of your account as the system knows it, and not the variable `HOME`: another `HOME` moves nothing, and `BF_STATE_HOME` moves the state folder. The guard keeps every session out of it, and nobody edits it by hand. Do not delete it: it holds the key that seals the log and receipts. A cloned project has no key there, so without the key from the environment (below) old receipts cannot be verified and the checks must be run again.

### A cloud machine with the key

The main session and the verifier can run on a cloud machine that is thrown away after use. Every such machine also needs `bf` itself, because the hooks call it by name: without it no message of yours is recorded and nothing is checked. The session then tells you so with your first message, and Claude at each one. Start the project on your lasting machine first. For a project that exists, `bf init` writes no key file while the variable is set. A new project gets a key of its own in a file, with the variable set or not, and a key file made on a cloud machine is lost with that machine.

1. **Copy the key.** It is the file `key` in the state folder, `~/.local/state/blackfactory/<project id>/key`, and `project_id` stands in `factory/config.toml`. Run one command in your own terminal, not in Claude Code, so that the key is never shown:
   - macOS: `pbcopy < ~/.local/state/blackfactory/<project id>/key`
   - Linux with Wayland: `wl-copy < ~/.local/state/blackfactory/<project id>/key`
   - Linux with X11: `xclip -selection clipboard < ~/.local/state/blackfactory/<project id>/key`
2. **Put it into one cloud environment**, as an environment variable named `BF_PROJECT_KEY`. Every session of that environment can read it, and so can whoever may open its settings. Use that environment for the main session and the verifier only.
3. **Give builders and conductors an environment without it.** A program that reads its own environment sees the key, and the engine cannot stop that. They build and hand back as a reader does.
4. **Install `bf` in the setup step of each environment**, with the key or without. Run `bf cloud setup` on your lasting machine and paste the script it prints into the setup step. When it says that no release could be downloaded, use the script of `bf cloud setup --from-source`, which needs `cargo` there.
5. **Make sure that the instructions and hooks arrive.** Run `git check-ignore .claude/settings.json` in the folder that holds `factory/`.
   - It prints nothing: git carries `.claude/`. Commit it, and it arrives with the repository.
   - It prints the path: git ignores `.claude/`, so a cloud machine gets no hooks. Take the ignore rule out and commit the folder, or add the installer to the setup step, after the script of step 4 and once the repository is there. With `--engine` it takes the `bf` that is installed and builds nothing, so it needs `python3` and no `cargo`:
     ```bash
     git clone --branch v<version> <url of this repository> /tmp/blackfactory
     env -u BF_PROJECT_KEY /tmp/blackfactory/harness/claude/install.sh --engine "$(command -v bf)" <folder that holds factory/>
     ```
     `bf version` prints the version. The harness has to be the one of the `bf` you install, so without a release check out the commit that the script of `--from-source` names.
6. **Check** in a session there with `bf doctor`: it says whether the key is right and where it comes from. `bf harness check` says whether the instructions and hooks are the ones of this engine.

The script of `--from-source` fetches the commit that your `bf` was built from, so that commit must be on the public repository. When it is not, use a released version of `bf`, or a `bf` built from a public commit. The script names the newest one when `bf` knew it at its build.

**The platform's own Stop hook.** In a cloud session, right after `bf init`, that hook may tell Claude to commit and push the factory's files. The hook is not you, and Claude does not take its text as your word. Claude commits the factory's files (in a workspace, syncs them) before the message that ends a turn, so that the hook has less to ask. It answers the hook in one short clause without git words, and ends with what you do next, in one line with the link. It does not list again the questions that are on a page. After a first setup that asks for no restart, as in a cloud session that set itself up, that line says that your next message starts the design.

What the hook asks is handled like this. In a project folder, `factory/` is committed with your code, so it is committed and pushed with that branch. In a workspace, do not commit it for the hook: `bf sync` commits the factory's own files and pushes them. A session that may not push to the state branch answers it with `bf sync --waiting`. The hook can still ask for a push after that, because the commits lie on another branch. Leave it so, and do not push them. In a workspace never answer it with a plain push of the state branch: that would put waiting commits straight on it. After `bf init` in a workspace, commit `.gitignore` by hand once, then run `bf sync`. The sync does not commit that file, but it pushes your commit. Until both are done the hook goes on asking. Nobody has to name a branch for the records: the first `bf sync` finds it, also where no branch is checked out, and says in one line which one it took, why, and how to change it. Before the first push to a remote that holds nothing of the factory it asks you one yes or no, with the address.

On a machine that came to the project later, such as this one, a setting of `factory/policy.toml` that could ask less of you or let a check do more counts only once you asked for it. `bf doctor` names the settings that do not count.

With the key, such a machine can do what your lasting machine does.

- When it starts with an empty state folder, it builds it again from the log at the start of a session.
- At the end of each turn it runs the sync when the remote lacks something. It never picks a branch by itself: run `bf sync` once before that. Until you said yes to the first push, it sends nothing, and after a no it is quiet. The question names the branch and the address. A yes counts for that branch alone. When a push to it starts a deploy, say no and that you want the records on a branch of their own: you are then asked about `factory-state`.
- A session that may not push to the state branch runs `bf sync --waiting`. Its commits wait on a branch of their own, and the next sync of a machine with the key takes them in.
- Give the right to push to the state branch only to those you trust with the factory's state. Without the key nobody can add a line to a log, but they can shorten or replace what a new machine starts from. The machine that already works with the key keeps the record and refuses such a log.
- What was never pushed is lost with the machine: lines and messages, and a token, whose act is then started again.
- A final gate is approved against the checkout it was opened from. When that machine or folder is gone, or the folder is not clean, your yes counts when it is recorded in another checkout that is clean and holds the same files. Otherwise ask for the gate to be opened again, and say yes to that one.

The key is never written to a file or printed, and the engine takes the variable out of the processes it starts. A key file on a machine wins over the variable.

## 10. Looking at status

`bf status` shows where the intent stands, `bf waiting` what waits for you, `bf progress` the line the status bar shows, which in a session that works on no intent names the open intents and what waits for you in each, `bf ledger --json` the ledger with what waits for you and the checklist, and `bf hooks list` every registered hook. The panel, a plugin that you install once ([first-run.md](first-run.md), "Install the panel"), shows the same beside the chat, with what each session does now. `bf doctor` checks the key, the log and the engine's own health, and `bf harness check` compares the folder's `.claude` with what the engine ships. `bf log --verify` checks the log, which is append-only. The page of a gate is built from the file that `bf gate open` writes, with the page tool the installer puts at `.claude/skills/factory/page/build.py`. `--json` prints data where a command offers it. `bf repo list` and `bf repo sync [name]` show and update the code repositories.

## 11. When something is refused

The engine says "no" only to its own acts: opening a gate, recording a verification, calling an intent finished, a hand-back that lacks a firm duty and gives no reason, and a few plain input errors. Some commands also check who calls them ([engine.md](engine.md#who-may-run-a-command)). Beyond its own acts, the guard stops what would write the engine's log, state folder or keys, or pose as you. It also stops what a lead put off limits for the sessions and agents under it, and that answer says who set the rule and how to ask for a change. Each refusal says what, why, the steps to take and how to check. Do what the steps say. A refusal of a decision usually means the message did not reach the session: Claude Code was opened in the wrong folder and the hooks never loaded. Open it in the folder that holds `factory/` and `.claude/settings.json` and say "continue the build". A command of the earlier flow answers in one sentence that it is gone.

## 12. Clean up

The cleanup list holds everything the work put on the disk: worktrees, build folders, copies, clones, sessions and processes. `bf cleanup list` shows it with sizes, and names git worktrees that no entry covers. The work is not called finished while an entry, or a worktree made since the work began, is left without a reason to stay. The final page shows what is left and its size.

## 13. Runs of the earlier flow

A run started on an engine of the earlier flow is history. The engine writes nothing to it, and a command in it answers with one sentence that says so. Your words, its records and its receipts stay readable as files.

Version v0.1.5 is the last one that can move such a run to a new intent. Finish a move with it before you update. When you go back to it later, its installer takes the newer harness files for changed by hand: run it again with `--replace <file>` for each one that nobody edited. While a move is started and not finished, no gate of the new intent opens or is approved here, and the refusal says so.

A run that was moved needs nothing more. Its new intent goes on like any other, and the rules you kept from the old run stay in force.

This engine no longer looks for approved files of an old run that no main branch holds, also after a finished move, and `bf cleanup list` says so. Look in each worktree, clone and branch before you remove it, or run `bf oldrun outside` with v0.1.5.

## 14. What the factory checks, and what it leaves to Claude Code

The engine remembers six things and checks them: your word, the promises you approved and every edit of them, the final verification, the one design gate, the absent flag with the list for you, and cleanup. Everything else is the session's call. The limits are few. The engine's own log, state folder and keys are closed, what poses as you is refused, and a change of a rule file that you did not ask for is taken back. A lead session can also put something off limits for the sessions and agents under it. Claude Code's own permission checks and auto mode stay on and are the layer against deceptive behaviour. The factory does not claim to stop a determined agent. The state folder is closed to the guarded tools and by permission rules, not against an unrestricted shell under the same account. Claude Code's sandbox is not supported beside this harness yet, so leave it off: it hides the state folder, and the key file in it, from `bf`. For real separation use a host where only you merge. A script that poses as you is one of the things the engine cannot see: [engine.md](engine.md#known-limits) lists all known limits. A receipt proves what its command ran, so a check is only as good as the code it runs.

## 15. What is not built yet

Plugins that extend the engine, an unattended supervisor, opening pull requests from the engine, other harnesses and other code hosts, team work, records outside git, and the operations phase (deploy and observe), which has no design yet. The final page shows when the verifier's session was first seen, and the engine checks nothing about it.

## 16. Upgrade

Upgrade when no gate is open or waits for another round, and no verification is under way. Pull the new version of this repository, install its engine (section 2) and run the installer again (section 3).

**The instructions follow by themselves.** After a new `bf`, a session brings the files in `.claude/` up to date at its start or before the next gate, and tells you in one line. It asks you only about a file that somebody changed by hand, with the difference, or when a verification or a final gate is open.

**Two machines.** Upgrade every machine that works on the project before you go on. A yes that comes with a change is recorded as a no to the gate, and an older version does not know that record: there an older yes would still approve.

**From 0.1.1 or older: words that were not recorded.** The engine up to 0.1.1 did not record what you typed while Claude was working, so a no or a wait of yours may be missing. After the upgrade a session looks once through its own talk since the last gate for a no or a wait of yours that came while it was working, and asks you if there is one. The engine does not bring such words back. It shows them to the session once, with the first prompt after the upgrade: the newest 20, long ones cut. It finds them only where Claude Code 2.1.181 or newer wrote the transcript, because an older one does not mark what you typed. Ask each session that was open before the upgrade to do this, and say again what still holds.

**What goes stale.** In a project folder `.claude/` is part of the files that a verification saw, unless git ignores it. An update of the harness alone makes nothing stale: a text that a release shipped is left out of the comparison (`docs/engine.md`, under `bf verify`). Commit your changes first and the update after it. What makes the last verification no longer current, and a final gate that waits for your yes no longer count, is any other change in `.claude/`: one of your own, a file that you let the installer replace, or a `.bak` copy that git does not ignore.

While a final gate is open or a verification is under way, the installer warns you before it writes and again at the end. It does not wait for an answer. With `--update`, as a session runs it, it changes nothing then and asks for your yes first. To keep the gate, if it still counts, put `.claude/` back as it was committed and remove the files the installer lists as created and its `.bak` copies. Then give your yes and install again. For a verification under way, record it and open the final gate before your yes.

Or go on, and bring it current when `bf status` says that the verification is not:

1. Commit what the installer wrote. Do not commit its `.bak` copies: add the line `.claude/**/*.bak*` to `.gitignore` first.
2. Start a new verification with `bf verify start` and let it run in full.
3. Open the final gate again.
4. Give your yes to the new page.

A workspace's own `.claude/` is in no code repository, so installing there leaves the verified files as they were.

**Gate pages.** Each run now has a page name of its own, which `bf gate open` prints. A gate that had rounds before the upgrade shows its next round once without change marks against the earlier ones. Entries that name a session count as changed once after the upgrade, so a gate under way asks you to read them again.

To keep the marks you can copy the old page folder to the new name. Do this only when a single run used the gate name. With two runs the old folder holds the history of the run that was built last, and the marks would compare against the wrong text. Run it in the folder that holds `factory/`, after `bf gate open` and before the first build under the new name. If the new folder is there already, `cp -R` puts the old folder inside it and no marks come. `NAME` is the name of the gate. `PAGE` is the whole page name that `bf gate open` printed, which begins with `gate-`.

```bash
cp -R .bf/pages/gate-NAME .bf/pages/PAGE
```

The note at the top of that page still says that the earlier rounds stand in the old page, although the changes are marked.
