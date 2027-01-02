# Working on Black Factory

Black Factory is a lights-out software factory: a Rust engine (`bf`) plus instructions for Claude Code. Read `README.md` first, then `docs/architecture.md`.

## This repository is public

Anything committed here is read by strangers. Never commit:

- names of people, or of private projects and products
- absolute paths into anyone's home directory, e-mail addresses, session ids
- links to private pages or artifacts, tokens, keys, `.env` files
- text copied from private requests, notes or planning files

Keep private notes out of the repository. Write as if the reader knows nothing about who built this.

## How changes land

- Work on a branch. Never commit to `main`.
- Every change goes through a pull request. The CI checks must pass before merge.
- One concern per pull request. Say what changed and how you checked it.
- A refusal from `bf` is a design feature (what, why, steps, how to check). Do not weaken a check to make a test pass.
- Before you land a change of ids, log lines or records, run released engines and your build in turns on one project: `BF=/path/to/bf tools/light-verify/record/versions-meet.py`, about 40 seconds and 1 minute more for each released engine the first time. People have several versions open on one project, and a released engine can never be mended. Red means that it does not land.
- To release, raise the version and merge: change `version` in `Cargo.toml`, run `cargo build` so that `Cargo.lock` follows, and land both on `main`.
- With it, write the same version into `harness/claude/panel/.claude-plugin/plugin.json` and `harness/claude/panel/src/version.ts`: people who installed the panel get a new one only when its version is raised. A test fails when they differ.
- With it, add what the release before shipped to `harness/claude/released.txt`: `git archive v<that version> harness/claude | tar -x -C <empty folder>`, then `python3 harness/claude/released.py <that version> <empty folder>/harness/claude`. A test names a version that is missing.
- With it, add the release before to `tools/light-verify/record/released-engines.txt`: its version and the commit that its tag names.
- With it, write a few plain lines of what is new under `## <version>` in `RELEASE_NOTES.md`: they become the text of the release, and without them it is published with none.

<details><summary>What happens then</summary>

- After all of `ci` has passed on that push, `.github/workflows/release.yml` builds both programs from that commit and publishes the release `v<version>`, which sets the tag.
- A push whose version already has a release or a tag releases nothing.
- On a push to `main` the tests are skipped when the pull request it merges passed them with the very same files. The nightly run is always a whole one.
- One job answers whether exactly these files passed every required check here: `.github/workflows/tested.yml`, by `tools/ci/tested.py`. The run on `main`, the release and a tag pushed by hand all ask it. Without a yes nothing is released.
- The required checks are the jobs that `check` needs in `ci.yml`. A new job goes on that line, and a test fails until it does.
- The first push to main with this workflow releases the version it holds, if that version has no release.
- A run that fails before it publishes leaves no published release and no tag. Run its failed jobs again.
- A run that fails after it published says why: the commit of the tag could not be read, or it is not the commit of the programs.
- When the commit could not be read, delete nothing and run the failed job again: it compares the release with the tag.
- A re-run cannot work when a workflow file changed on `main` meanwhile, because GitHub can then refuse the tag. The next green push to `main` releases.
- Only the repository that `Cargo.toml` names releases this way. A `v*` tag pushed by hand releases too, once its files passed the checks.

</details>

<details><summary>When no release comes</summary>

Look at the newest run of `ci` on `main`, then at its jobs `release / ...`.

- **The release did not start, and `check` is green.** Release by a tag, which needs no run on `main` to start it: `git tag v<version> <commit on main>`, then `git push origin v<version>`. The tag asks the same question, builds and publishes.
- **The job `gate` says that the checks are not green.** Its one line names the reason.
  - A run is red: run that run again until it is green, since no other run makes it good.
  - A run is not over: wait for it.
  - Anything else, such as a pull request that does not count: start `ci` by hand on `main` (Actions, `ci`, Run workflow). It runs every check whatever happened before, and when it is green it is enough for the commit that `main` is at.
  - Then open the run whose gate said no and choose "Re-run all jobs", because "Re-run failed jobs" can keep the old answer. It skips the tests that are green by now and makes the release.
  - Do not push a tag instead: the run on `main` whose gate said no is red itself, so a tag on that commit is refused until that run is green. This holds also when `main` has moved on since.
  - A red run that can no longer be run again needs a new commit: merge one through a pull request, and the release is made from it. So does a commit that needs a run by hand when `main` has moved past it.
- **The job `gate` says that the runs could not be read.** That says nothing about the files. Run all jobs again. When it stays so, look whether every job that asks has `actions: read`, and mend it in a pull request: a tag asks the same question, and there is no way around it.
- **Before a merge.** The job `tested` of every pull request prints what the answer would be, and is red only when the runs cannot be read.
- **How to check.** The release `v<version>` is published with five files, and its `.commit` files name the commit of the tag.

</details>

## Build and test

```bash
CARGO_BUILD_JOBS=4 cargo build --release   # binary: target/release/bf
CARGO_BUILD_JOBS=4 cargo nextest run       # default suite, about 7 min on 4 cores, not counting the first build (about 5 min): everything except timing and documentation tests
CARGO_BUILD_JOBS=4 cargo test --doc        # documentation tests
CARGO_BUILD_JOBS=4 cargo nextest run --profile extended   # timing tests too, only on a quiet machine
cargo fmt --check && cargo clippy          # style
```

Use nextest for the suite, as CI does. Plain `cargo test` also runs every timing test in one process and takes several minutes. See `crates/bf/tests/README.md`.

Do not install anything globally. The engine opens no network connection itself. Its only network traffic is git: `bf repo sync` fetches a code repository's own remote, `bf sync` fetches from and pushes to the remote of the factory's repository, and `bf watch --remote` fetches the branches of every repository. `cargo` fetches crates when you build. Rust crates must be permissively licensed (MIT, Apache-2.0, BSD or similar) and listed in `NOTICE.md`.

## Where things live

| Path | What |
|---|---|
| `crates/` | The `bf` engine |
| `harness/claude/` | Skills of the main session and the conductor, knowledge skills, the four agent files, the page tool, UI/UX guides, the panel, hook settings, `install.sh`. See `harness/claude/README.md` |
| `views/` | The tokens that the colours and sizes of the panel and of the gate page are made from |
| `docs/` | `first-run.md`, `using.md`, `architecture.md`, `engine.md`, `records.md` |

What must hold is decided by the engine, and no text claims to enforce more than the engine does. The harness texts say how to call it, and hold advice, defaults and knowledge. Target T-7: each file under `harness/claude/skills` and `harness/claude/agents` stays at most 200 lines, counted with `wc -l` before you add to one.

## Wording

Everything a human reads (docs, pages, messages from the engine, refusals) is plain, direct English. No em dashes. One sentence per item, detail behind a fold. Do not put user-facing copy in code as a fallback: it belongs with the page or record data.

## Changing the design

`docs/architecture.md` is the design of record. A change to a decision there needs a pull request that says what changed and why, and updates the targets and tests that depend on it.
