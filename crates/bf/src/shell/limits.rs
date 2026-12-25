//! The bound on the substitutions of one parse, the readings kept for one call of the guard, and the numbers of the
//! subshells.

use super::{Call, Parsed};

thread_local! {
    /// The subshells the parse is inside of (a `$( )`, backticks, code run by a pattern), outermost
    /// first, and the next number to give one.
    pub(super) static FRAMES: std::cell::RefCell<(Vec<usize>, usize)> =
        const { std::cell::RefCell::new((Vec::new(), 1)) };
}

/// A new number for a subshell.
pub(super) fn fresh_frame() -> usize {
    FRAMES.with(|f| {
        let mut f = f.borrow_mut();
        f.1 += 1;
        f.1
    })
}

/// The subshells a command stands in: those the parse is inside of, then the `( )` open around it.
pub(super) fn frame_now(local: &[usize]) -> Vec<usize> {
    let mut v = FRAMES.with(|f| f.borrow().0.clone());
    v.extend_from_slice(local);
    v
}

thread_local! {
    /// The most substitutions one parse may read, the ones it read, and whether any parse passed it.
    pub(super) static SUBSTITUTIONS: std::cell::Cell<(Option<usize>, usize, bool)> =
        const { std::cell::Cell::new((None, 0, false)) };
}

/// Bound the parses of this thread from now on, or take the bound away with `None`. A parse that passes
/// the bound stops reading, so what it returns is part of the line: the caller must refuse the line.
pub(crate) fn limit_substitutions(limit: Option<usize>) {
    SUBSTITUTIONS.with(|s| s.set((limit, 0, false)));
}

/// Whether a parse passed the bound since it was set.
pub(crate) fn over_the_limit() -> bool {
    SUBSTITUTIONS.with(|s| s.get().2)
}

pub(super) fn past_the_limit() -> bool {
    SUBSTITUTIONS.with(|s| {
        let (limit, read, _) = s.get();
        limit.is_some_and(|l| read > l)
    })
}

/// One line as it was read: the text, the bound it was read under, whether it passed the bound, and what was found.
pub(super) struct Reading<T> {
    text: String,
    limit: Option<usize>,
    passed: bool,
    found: Vec<T>,
}

/// The readings of one guard call.
#[derive(Default)]
pub(super) struct Readings {
    pub(super) calls: Vec<Reading<Call>>,
    pub(super) commands: Vec<Reading<Parsed>>,
}

/// How many lines of each kind are kept. A call has one line, and few more that are carried in it.
pub(super) const KEPT_LINES: usize = 8;

thread_local! {
    static READINGS: std::cell::RefCell<Option<Readings>> = const { std::cell::RefCell::new(None) };
}

/// Read each line once on this thread from now on. Many checks of one guard call ask about the same line, and a
/// reading depends on nothing but the text and the bound. Off outside a guard call.
pub(crate) fn keep_readings() {
    READINGS.with(|r| *r.borrow_mut() = Some(Readings::default()));
}

/// What `read` finds in the line, or what it found before. A line that passed the bound passes it again.
pub(super) fn kept<T: Clone>(
    of: fn(&mut Readings) -> &mut Vec<Reading<T>>,
    text: &str,
    read: impl FnOnce() -> Vec<T>,
) -> Vec<T> {
    let (limit, count, over) = SUBSTITUTIONS.with(|s| s.get());
    let before = READINGS.with(|r| {
        let mut r = r.borrow_mut();
        let mut lines = of(r.as_mut()?).iter();
        let line = lines.find(|l| l.limit == limit && l.text == text)?;
        Some((line.passed, line.found.clone()))
    });
    if let Some((passed, found)) = before {
        SUBSTITUTIONS.with(|s| s.set((limit, count, over || passed)));
        return found;
    }
    // Whether this line passes the bound is asked apart from the lines before it.
    SUBSTITUTIONS.with(|s| s.set((limit, count, false)));
    let found = read();
    let passed = over_the_limit();
    SUBSTITUTIONS.with(|s| s.set((limit, s.get().1, over || passed)));
    READINGS.with(|r| {
        if let Some(r) = r.borrow_mut().as_mut() {
            let lines = of(r);
            if lines.len() == KEPT_LINES {
                lines.remove(0);
            }
            lines.push(Reading {
                text: text.to_string(),
                limit,
                passed,
                found: found.clone(),
            });
        }
    });
    found
}

#[cfg(test)]
mod tests {
    use super::super::{commands, engine_calls};
    use super::*;

    #[test]
    fn a_kept_reading_is_the_reading_and_passes_the_bound_again() {
        let many = format!("echo {} && bf next", "$(echo a)".repeat(20));
        let lines = [
            "bf next && git push > out.txt",
            "sh -c 'bf next' | cat",
            many.as_str(),
        ];
        let read = |line: &str| format!("{:?} {:?}", engine_calls(line), commands(line).len());
        for limit in [None, Some(5)] {
            READINGS.with(|r| *r.borrow_mut() = None);
            limit_substitutions(limit);
            let fresh = lines.map(read);
            keep_readings();
            for _ in 0..2 {
                for (line, fresh) in lines.iter().zip(&fresh) {
                    limit_substitutions(limit);
                    assert_eq!(&read(line), fresh);
                    assert_eq!(over_the_limit(), limit.is_some() && *line == many);
                }
            }
            // A line that stays inside the bound does not take back what an earlier one passed.
            read(&many);
            read(lines[0]);
            assert_eq!(over_the_limit(), limit.is_some());
        }
        // The same line under another bound is read anew.
        limit_substitutions(Some(5));
        read(&many);
        limit_substitutions(None);
        read(&many);
        assert!(!over_the_limit());
    }
}
