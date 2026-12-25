//! How much work one shell call may cost, in steps and in time.

use super::line;
use super::refusals::No;
use serde_json::Value;

/// The longest the judging of one call may take by the clock. It is no measure of the line: a loaded
/// machine spends it on a short line too. How tangled a line is, the limits below say. The clock is here
/// only because the hook's own limit is 5 s and a call that runs past it is let through, so the guard
/// answers (with a refusal) as late as it safely can and no sooner.
pub(super) const ANSWER_BY: std::time::Duration = std::time::Duration::from_millis(3800);

/// The steps (one for each command, word or variable value looked at) one call may take.
pub(super) const BASH_STEPS: u64 = 20_000_000;

/// The substitutions one line may hold. Reading a line costs the square of their number and takes no
/// step, so the steps do not stop a line made of them: this does.
pub(super) const BASH_SUBSTITUTIONS: usize = 2_000;

thread_local! {
    /// The steps taken for the call judged now, and the most it may take.
    pub(super) static STEPS: std::cell::Cell<(u64, u64)> = const { std::cell::Cell::new((0, BASH_STEPS)) };
}

/// Count `n` steps of work. False when the call has spent its budget.
pub(super) fn spend(n: usize) -> bool {
    STEPS.with(|s| {
        let (used, limit) = s.get();
        let used = used.saturating_add(n as u64);
        s.set((used, limit));
        used <= limit
    })
}

pub(super) fn budget_spent() -> bool {
    STEPS.with(|s| s.get().0 > s.get().1) || crate::shell::over_the_limit()
}

/// Judge a shell command line with the step budget of the call: a line that spends it is refused.
/// (The last moment to answer is held by `run_hook` for the whole call.)
pub(super) fn check_bash_budgeted(table: &Value, cwd: &str, cmd: &str) -> Result<(), No> {
    STEPS.with(|s| s.set((0, s.get().1)));
    crate::shell::limit_substitutions(Some(BASH_SUBSTITUTIONS));
    let d = line::judged(table, cwd, cmd);
    let spent = budget_spent();
    crate::shell::limit_substitutions(None);
    match spent {
        true => Err(No::Budget),
        false => d,
    }
}
