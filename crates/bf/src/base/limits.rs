//! The limits of time that more than one part of the engine keeps to.

/// The time limit the harness gives the prompt hook, in seconds. `harness/claude/settings.fragment.json`
/// sets the same number for `bf human-turn`; a test compares the two.
pub const PROMPT_HOOK_TIMEOUT_S: u64 = 5;

/// The wait of the prompt hook for all its locks together, in milliseconds: a quarter of its limit.
pub const HOOK_WAIT_MS: u64 = PROMPT_HOOK_TIMEOUT_S * 1_000 / 4;
