# Black Factory

Black Factory is a lights-out software factory: a small Rust engine called `bf`, and instructions for Claude Code. You say what you want and make the design decisions. Claude plans and orders the work itself. The engine is Claude's own checklist: it remembers the few things that must stay honest, so that no session, conductor or agent forgets one along the way.

## Status

First working version of the one-flow engine. It is tested by automated tests and is in use on real projects.

## What the factory checks

The engine remembers six things and says "no" only to its own acts (opening a gate, recording a verification, calling the work finished):

1. **Your word.** Only what you typed in the chat, picked in a question box, or pressed on the page of a gate is your approval. A message from another session, an agent's report or a hook's text never is.
2. **Promises.** What you approve is a set of promises. Every later edit to one is judged by a one-shot agent: a fix is a note, a change comes back to you.
3. **The final verification.** Someone who did not build it checks the result against the promises, with proof for each.
4. **One design gate** before the final one.
5. **The absent flag** and the list of what was decided without you.
6. **Cleanup.** What the work put on your disk is listed, and the work is not called finished until it is removed or marked to stay, also a worktree that nobody listed.

Everything else is the session's call, with these limits. The engine's own log, state folder and keys are closed, what poses as you is refused, and a change of a rule file that you did not ask for is taken back. A lead session can also put something off limits for the sessions and agents under it. Claude Code's own permission checks and auto mode stay on and are the layer against deceptive behaviour; the factory does not claim to stop a determined agent.

Not built yet: plugins that extend the engine, the unattended supervisor, opening pull requests, other harnesses and hosts, team work. Details: [docs/using.md](docs/using.md).

## Quick start

Two layouts: a **project folder** (the factory's files live in your code repository) or a **workspace** (the factory in a folder of its own, normally private, pointing at code repositories; nothing but branches and commits is written into them: use it for a public project).

```bash
cargo build --release                                  # binary: target/release/bf, or take a released program, see below
# Project folder:
harness/claude/install.sh /path/to/your/project        # skills, agents, hooks
cd /path/to/your/project && bf init --name myproject   # creates factory/
git add -A && git commit -m "Add Black Factory"        # then start Claude Code here and type /factory
# Workspace (code repositories inside it, ignored by its git):
mkdir myapp-factory && cd myapp-factory && bf init --workspace --name myapp
git clone <url> app && bf repo add app ./app           # once per code repository
/path/to/blackfactory/harness/claude/install.sh --workspace "$PWD"
git add -A && git commit -m "Add Black Factory"        # then start Claude Code in this folder and type /factory
```

You need Claude Code, `git` and `python3`, and Rust to build. Without Rust, on Linux x86-64 or a Mac with Apple silicon, download the released program and install with `install.sh --engine`: [docs/using.md](docs/using.md), section 2, has the commands. Put `bf` on your `PATH` first, and give each code repository one commit before you start. To come back later, open Claude Code in the same folder and say "continue the build". Design and result pages are published as private pages through the Claude app's artifact feature, which needs a Claude app that supports it. Without it the main session asks in chat instead. Your first run: [docs/first-run.md](docs/first-run.md). The full walkthrough: [docs/using.md](docs/using.md).

## Layout

| Path | What |
|---|---|
| `crates/` | The `bf` engine, in Rust |
| `harness/claude/` | The Claude Code skills, agents, page tool, hook settings, panel and installer |
| `views/` | The colours and sizes that the panel and the page of a gate are built with |
| `docs/first-run.md` | The steps for a first try on your own project |
| `docs/using.md` | How to run a factory |
| `docs/architecture.md` | The design of record: what the engine remembers, and why |
| `docs/engine.md`, `docs/records.md` | The engine's commands, and the record and log formats |
| `CLAUDE.md` | Rules for working on this repository |

## Licence

Apache-2.0. See [LICENSE](LICENSE). Third-party crates and their licences are listed in `NOTICE.md`. The design was inspired by AI-DLC (https://github.com/awslabs/aidlc-workflows).
