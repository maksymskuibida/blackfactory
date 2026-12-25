# Notices

Black Factory is licensed under the Apache License 2.0 (see `LICENSE`).

The engine (`crates/bf`) is original code. It depends on the Rust crates below. Each is used under its permissive licence; where a crate offers a choice, the choice used is the first permissive one listed. The versions in use are pinned in `Cargo.lock`.

## Direct dependencies

| Crate | Used for | Licence |
|---|---|---|
| serde, serde_derive | Reading policy and config into typed values | MIT OR Apache-2.0 |
| serde_json | Records in memory, the run log, hook input and output, page data | MIT OR Apache-2.0 |
| toml | Records, config and policy files | MIT OR Apache-2.0 |
| sha2 | Content hashes, receipt seals, the log's hash chain | MIT OR Apache-2.0 |
| libc | System calls the standard library does not offer | MIT OR Apache-2.0 |
| memchr | Search in the log of an old run | MIT |
| tempfile (tests only) | Temporary git repositories in tests | MIT OR Apache-2.0 |

## Indirect dependencies

Pulled in by the crates above (from `Cargo.lock`):

| Crate | Licence |
|---|---|
| bitflags, block-buffer, cfg-if, cpufeatures, crypto-common, digest, errno, getrandom, itoa, once_cell, proc-macro2, quote, serde_core, serde_spanned, syn, toml_datetime, toml_parser, toml_writer, typenum, windows-link, windows-sys | MIT OR Apache-2.0 |
| equivalent, fastrand, indexmap | Apache-2.0 OR MIT |
| hashbrown | MIT OR Apache-2.0 |
| generic-array, winnow, zmij | MIT |
| linux-raw-sys, rustix | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |
| r-efi | MIT OR Apache-2.0 OR LGPL-2.1-or-later (used under MIT or Apache-2.0) |
| unicode-ident | (MIT OR Apache-2.0) AND Unicode-3.0 |
| version_check | MIT/Apache-2.0 |

The engine contains no network code and starts no background process. It calls the `git` command-line tool, which is not bundled.

The proofs in `crates/bf/src/flow/proofs.rs` are run with the proof tool Kani (MIT OR Apache-2.0). It is installed separately, is not bundled, and no build of the engine contains it.

## UI/UX mode contracts

The files under `harness/claude/ux/` (`journey-contract.md`, `report-contract.md` and `accessibility-checklist.md`) were written new for this harness. No text was copied or adapted from any other project, so no third-party licence applies to them. The accessibility checklist was written against WCAG 2.2 (a W3C Recommendation); it quotes no WCAG text.

The seven driver guides under `harness/claude/ux/drivers/` use only command-line tools that are not bundled: Playwright, `simctl`, `adb`, `claude`, a plain shell, and the tools that ship with macOS (`open`, `osascript`, `screencapture`). The default guide, `default.md`, names no tool: it uses only the tools the human approves for a project at its ui gate.

## Ideas taken from AI-DLC v2

The words `space` and `intent`, and the shape of the layers, the templates and the learning loop, are taken as ideas from AI-DLC v2 (the AI-Driven Development Life Cycle method). They are ideas, not text. No code and no text of AI-DLC v2 was copied into this repository, so no licence of it applies to any file here and no copyright line of it is carried. If a later change copies any text of it, this entry must name that text, its source, its licence and its copyright line.

## Role files and the conductor's instructions

The role files under `harness/claude/agents/` and the conductor's instructions under `harness/claude/skills/` were written new for this project. No text was copied or adapted from another project or from a private note, so no third-party licence applies to them.
