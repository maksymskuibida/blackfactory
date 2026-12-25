//! The verifier's token: one for each verification. No file holds its text. The line `verify.started` holds its
//! hash, and the token counts while that verification is open: until it is recorded or abandoned, or its intent is
//! archived, and only while no newer one stands. A newer one that was given up gives the earlier token back.

use crate::events::{self, Place};
use crate::flowcmd::events::{VERIFY_ABANDONED, VERIFY_RECORDED, VERIFY_STARTED};
use crate::flowcmd::token;
use crate::store::Project;
use serde_json::Value;
use std::collections::HashSet;

/// The key of the verifier's token of verification `n`: what it is for.
pub fn key(n: u64) -> String {
    format!("verify-{n}:verifier")
}

/// The verification that a line of `kind` names.
fn number(e: &Value, kind: &str) -> Option<u64> {
    (e["kind"] == kind).then(|| e["n"].as_u64())?
}

/// The number of the open verification that `token` is the verifier's token of, from the lines of the intent's
/// log. `ended` says what the last archive of the intent ended.
pub fn open_in(lines: &[Value], ended: &token::Ended, token: &str) -> Option<u64> {
    let of =
        |kind: &str| -> HashSet<u64> { lines.iter().filter_map(|e| number(e, kind)).collect() };
    let (recorded, abandoned) = (of(VERIFY_RECORDED), of(VERIFY_ABANDONED));
    let given_up = |n: &u64| abandoned.contains(n) && !recorded.contains(n);
    let newest = lines
        .iter()
        .filter(|e| number(e, VERIFY_STARTED).is_some_and(|n| !given_up(&n)))
        .max_by_key(|e| e["n"].as_u64())?;
    let n = newest["n"].as_u64()?;
    let open = !recorded.contains(&n) && !ended.is_over(newest);
    (open && token::is_of(newest, token)).then_some(n)
}

/// The same for the intent in hand, from its log on disk. A log that does not verify names no token.
pub fn n_of(p: &Project, token: &str) -> Option<u64> {
    if !token::may_be_in(p, token) {
        return None;
    }
    let log = events::load_whole(p, Place::Intent).ok()?;
    (log.chain_ok && log.head_error.is_none())
        .then(|| open_in(&log.events, &token::ended_by_archive(p, &log.events), token))?
}

/// The same with no look at whether the log verifies: which intent a command with this token is about. The command
/// says "no" to a damaged log itself.
pub fn named_in(p: &Project, token: &str) -> Option<u64> {
    if !token::may_be_in(p, token) {
        return None;
    }
    let log = events::load_whole(p, Place::Intent).ok()?;
    open_in(&log.events, &token::ended_by_archive(p, &log.events), token)
}

/// The number of the verification that `token` was ever given out for, also when the token does not count any
/// more.
pub fn issued_for(lines: &[Value], token: &str) -> Option<u64> {
    lines
        .iter()
        .filter(|e| token::is_of(e, token))
        .find_map(|e| number(e, VERIFY_STARTED))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_token_counts_while_its_verification_is_open() {
        let started = |seq: u64, n: u64, t: &str| json!({"kind": VERIFY_STARTED, "seq": seq, "n": n, "token_hash": token::hash(t)});
        let none = token::Ended::default();
        let mut lines = vec![started(1, 1, "one")];
        assert_eq!(open_in(&lines, &none, " one\n"), Some(1));
        assert_eq!(open_in(&lines, &none, "other"), None);
        assert_eq!(open_in(&lines, &none, ""), None);
        assert_eq!(
            open_in(&lines, &token::Ended::after(1), "one"),
            None,
            "the intent was archived"
        );
        lines.push(started(2, 2, "two"));
        assert_eq!(
            open_in(&lines, &none, "one"),
            None,
            "a newer one was started"
        );
        assert_eq!(open_in(&lines, &none, "two"), Some(2));
        for kind in [VERIFY_RECORDED, VERIFY_ABANDONED] {
            let mut over = lines.clone();
            over.push(json!({"kind": kind, "seq": 3, "n": 2}));
            assert_eq!(open_in(&over, &none, "two"), None, "{kind}");
            assert_eq!(issued_for(&over, "two"), Some(2));
            let back = (kind == VERIFY_ABANDONED).then_some(1);
            assert_eq!(open_in(&over, &none, "one"), back, "{kind}");
        }
    }
}
