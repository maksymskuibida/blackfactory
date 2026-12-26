//! The facts about the proof of each item of a results file, for the deciding function.
//!
//! The function counts a promise as passed only when its item passed and `receipts_ok` is true. This module
//! says whether that is so: it adds no rule. For one item it checks every receipt the item names:
//! the receipt exists, its seal is good, it is not out of count, it is a run made for this verification
//! and this intent, it ran in the checkout that the engine made of the commit the verification was started for, and, for a
//! `pass` item, it ended with exit 0. An item with no receipt and no steps has no proof at all.

use super::results::Said;
use crate::evidence::Receipt;
use crate::flow::decide::{Content, VerifyItem};
use crate::state::checks::{Book, Check, Lack, CHECK_LINE};

/// What the receipts must have been made for.
pub struct Wanted<'a> {
    pub intent: &'a str,
    /// The verification, as written in the receipts (`V-3`).
    pub verification: &'a str,
    /// The content the verification was started for.
    pub content: &'a Content,
    /// The checks of the intent as they stand.
    pub checks: &'a Book,
    /// Who records, and who asked for the verification.
    pub holder: &'a str,
    pub asker: &'a str,
}

/// The session of an identity: an agent of it stands after a slash.
fn session(who: &str) -> &str {
    who.split_once('/').map_or(who, |(session, _)| session)
}

impl Wanted<'_> {
    /// Whether the session that records registered the check itself. The one that asked for the verification may have: its
    /// agent records for it, and that agent registered nothing.
    fn is_own(&self, check: &Check) -> bool {
        let recorder = session(self.holder);
        !check.by.is_empty() && session(&check.by) == recorder && session(self.asker) != recorder
    }
}

/// One named receipt, and why it does not count (`None` when it does).
pub fn fault_of(
    receipt_id: &str,
    pass: bool,
    wanted: &Wanted,
    receipts: &[Receipt],
) -> Option<Fault> {
    let Some(r) = receipts.iter().find(|r| r.id() == receipt_id) else {
        return Some(Fault::Missing);
    };
    if !r.seal_ok {
        return Some(Fault::BadSeal);
    }
    if r.v
        .get("duty")
        .and_then(|d| d.as_str())
        .is_some_and(|d| !d.is_empty())
    {
        return Some(Fault::OfDuty);
    }
    if r.stale {
        return Some(Fault::OutOfCount);
    }
    if !r.is_run() {
        return Some(Fault::NotARun);
    }
    let said = |k: &str| r.v.get(k).and_then(|x| x.as_str()).unwrap_or("");
    if said("verification") != wanted.verification || said("intent") != wanted.intent {
        return Some(Fault::OtherVerification);
    }
    let Some(repo) = wanted.content.repos.iter().find(|c| c.repo == said("repo")) else {
        return Some(Fault::OtherRepository);
    };
    if r.content() != repo.files_hash {
        return Some(Fault::OtherContent);
    }
    if said("commit") != repo.commit {
        return Some(Fault::NotFresh);
    }
    let check = match wanted.checks.of_receipt(r) {
        Ok(check) => check,
        Err(Lack::NoCheck) => return Some(Fault::NoCheck),
        Err(Lack::Gone) => return Some(Fault::CheckGone),
        Err(Lack::Contested) => return Some(Fault::CheckContested),
        Err(Lack::Other) => return Some(Fault::OtherCheck),
    };
    if r.check() != check.name {
        return Some(Fault::OtherCheck);
    }
    if wanted.is_own(check) {
        return Some(Fault::OwnCheck);
    }
    if pass && r.v["exit"].as_i64() != Some(0) {
        return Some(Fault::DidNotEndWell);
    }
    None
}

/// Why a named receipt does not count as proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    Missing,
    BadSeal,
    /// A receipt of `bf duty run`: it carries a duty and never a verification.
    OfDuty,
    OutOfCount,
    NotARun,
    OtherVerification,
    OtherRepository,
    OtherContent,
    /// It did not run in the checkout that the engine makes.
    NotFresh,
    /// It names no check that the main session registered.
    NoCheck,
    /// Its check was taken off since.
    CheckGone,
    CheckContested,
    /// It is not of the command that stands under its name.
    OtherCheck,
    /// The session that records registered the check.
    OwnCheck,
    DidNotEndWell,
}

impl Fault {
    /// The key of the sentence that says it.
    pub fn key(self) -> &'static str {
        match self {
            Fault::Missing => "verify.record.why.receipt.missing",
            Fault::BadSeal => "verify.record.why.receipt.bad_seal",
            Fault::OfDuty => "verify.record.why.receipt.of_duty",
            Fault::OutOfCount => "verify.record.why.receipt.out_of_count",
            Fault::NotARun => "verify.record.why.receipt.not_a_run",
            Fault::OtherVerification => "verify.record.why.receipt.other_verification",
            Fault::NotFresh => "verify.record.why.receipt.not_fresh",
            Fault::OtherRepository => "verify.record.why.receipt.other_repository",
            Fault::OtherContent => "verify.record.why.receipt.other_content",
            Fault::NoCheck => "verify.record.why.receipt.no_check",
            Fault::CheckGone => "verify.record.why.receipt.check_gone",
            Fault::CheckContested => "verify.record.why.receipt.check_contested",
            Fault::OtherCheck => "verify.record.why.receipt.other_check",
            Fault::OwnCheck => "verify.record.why.receipt.own_check",
            Fault::DidNotEndWell => "verify.record.why.receipt.did_not_end_well",
        }
    }
}

/// The items of a results file as the function reads them.
pub fn items(said: &[Said], wanted: &Wanted, receipts: &[Receipt]) -> Vec<VerifyItem> {
    said.iter()
        .map(|s| {
            let has_proof = !s.receipts.is_empty() || !s.steps.trim().is_empty();
            let receipts_ok = has_proof
                && s.receipts
                    .iter()
                    .all(|id| fault_of(id, s.pass, wanted, receipts).is_none());
            VerifyItem {
                id: s.id.clone(),
                pass: s.pass,
                receipts_ok,
            }
        })
        .collect()
}

/// The lines of the checks whose receipts count here, by the seal each had first.
pub fn lines_counted(said: &[Said], wanted: &Wanted, receipts: &[Receipt]) -> Vec<String> {
    let mut out = Vec::new();
    for s in said {
        for id in &s.receipts {
            let counts = fault_of(id, s.pass, wanted, receipts).is_none();
            let of = receipts.iter().find(|r| counts && r.id() == id);
            let line = of.and_then(|r| r.v[CHECK_LINE].as_str());
            if let Some(line) = line.filter(|l| !out.iter().any(|o| o == l)) {
                out.push(line.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flow::decide::RepoContent;
    use serde_json::json;

    fn content() -> Content {
        Content {
            repos: vec![
                RepoContent {
                    repo: "app".into(),
                    commit: "c1".into(),
                    files_hash: "h-app".into(),
                },
                RepoContent {
                    repo: "api".into(),
                    commit: "c2".into(),
                    files_hash: "h-api".into(),
                },
            ],
            clean: true,
        }
    }

    fn line(name: &str, repo: &str, by: &str) -> serde_json::Value {
        let seal = [name, repo].join(" of ");
        json!({"kind": "check.added", "name": name, "repo": repo, "argv": ["true"], "by": by, "h": seal})
    }

    /// The checks `t` of both repositories and of one that is none of them, and `own`, which the verifier registered.
    fn wanted(c: &Content) -> Wanted<'_> {
        let log = [
            line("t", "app", "main"),
            line("u", "api", "main"),
            line("w", "web", "main"),
            line("own", "app", "verifier"),
        ];
        Wanted {
            intent: "one",
            verification: "V-1",
            content: c,
            checks: Box::leak(Box::new(crate::state::checks::fold(&log))),
            holder: "verifier/a1",
            asker: "main",
        }
    }

    fn receipt(id: &str, repo: &str, hash: &str, exit: i64) -> Receipt {
        let commit = if repo == "api" { "c2" } else { "c1" };
        let name = match repo {
            "app" => "t",
            "api" => "u",
            _ => "w",
        };
        let line = [name, repo].join(" of ");
        Receipt {
            v: json!({"id": id, "type": "run", "verification": "V-1", "intent": "one", "repo": repo,
                      "content_hash": hash, "commit": commit, "exit": exit, "check": name, "argv": ["true"],
                      "check_line": line}),
            seal_ok: true,
            stale: false,
        }
    }

    fn said(id: &str, pass: bool, receipts: &[&str], steps: &str) -> Said {
        Said {
            id: id.into(),
            pass,
            sentence: "Seen.".into(),
            receipts: receipts.iter().map(|r| r.to_string()).collect(),
            steps: steps.into(),
            line: 1,
        }
    }

    fn ok_of(s: Said, rs: &[Receipt]) -> bool {
        let c = content();
        items(&[s], &wanted(&c), rs)[0].receipts_ok
    }

    #[test]
    fn a_receipt_of_this_verification_on_this_content_counts() {
        let rs = [
            receipt("rc-1", "app", "h-app", 0),
            receipt("rc-2", "api", "h-api", 0),
        ];
        assert!(ok_of(said("P-1", true, &["rc-1", "rc-2"], ""), &rs));
    }

    #[test]
    fn an_item_with_no_receipt_and_no_steps_has_no_proof_and_steps_alone_are_proof() {
        assert!(!ok_of(said("P-1", true, &[], ""), &[]));
        assert!(!ok_of(said("P-1", true, &[], "  \n"), &[]));
        assert!(ok_of(said("P-1", true, &[], "Opened it and looked."), &[]));
    }

    #[test]
    fn a_receipt_that_is_not_on_file_or_has_a_bad_seal_or_is_out_of_count_does_not_count() {
        let mut bad = receipt("rc-1", "app", "h-app", 0);
        bad.seal_ok = false;
        let mut old = receipt("rc-2", "app", "h-app", 0);
        old.stale = true;
        assert!(!ok_of(said("P-1", true, &["rc-9"], ""), &[]));
        assert!(!ok_of(said("P-1", true, &["rc-1"], ""), &[bad]));
        assert!(!ok_of(said("P-1", true, &["rc-2"], ""), &[old]));
    }

    #[test]
    fn a_receipt_of_another_verification_intent_repository_or_content_does_not_count() {
        let c = content();
        let w = wanted(&c);
        let mut other_v = receipt("rc-1", "app", "h-app", 0);
        other_v.v["verification"] = json!("V-2");
        let mut other_i = receipt("rc-2", "app", "h-app", 0);
        other_i.v["intent"] = json!("two");
        let unknown_repo = receipt("rc-3", "web", "h-app", 0);
        let other_content = receipt("rc-4", "app", "h-elsewhere", 0);
        let wrong_repo = receipt("rc-5", "api", "h-app", 0);
        let rs = [other_v, other_i, unknown_repo, other_content, wrong_repo];
        for (id, why) in [
            ("rc-1", Fault::OtherVerification),
            ("rc-2", Fault::OtherVerification),
            ("rc-3", Fault::OtherRepository),
            ("rc-4", Fault::OtherContent),
            ("rc-5", Fault::OtherContent),
        ] {
            assert_eq!(fault_of(id, true, &w, &rs), Some(why), "{id}");
        }
    }

    #[test]
    fn a_receipt_of_a_run_outside_the_engines_checkout_does_not_count() {
        let c = content();
        for commit in [json!(null), json!("c9")] {
            let mut r = receipt("rc-1", "app", "h-app", 0);
            r.v["commit"] = commit;
            assert_eq!(
                fault_of("rc-1", true, &wanted(&c), &[r]),
                Some(Fault::NotFresh)
            );
        }
    }

    #[test]
    fn a_receipt_counts_only_for_the_check_as_the_main_session_registered_it() {
        let c = content();
        let w = wanted(&c);
        let with = |key: &str, value: serde_json::Value| {
            let mut r = receipt("rc-1", "app", "h-app", 0);
            r.v[key] = value;
            fault_of("rc-1", true, &w, &[r])
        };
        assert_eq!(with("exit", json!(0)), None);
        assert_eq!(with("check_line", json!(null)), Some(Fault::NoCheck));
        assert_eq!(with("check_line", json!("nothing")), Some(Fault::CheckGone));
        assert_eq!(
            with("check_line", json!("u of api")),
            Some(Fault::OtherCheck)
        );
        assert_eq!(with("argv", json!(["true", "x"])), Some(Fault::OtherCheck));
        assert_eq!(with("check", json!("other")), Some(Fault::OtherCheck));
        assert_eq!(
            with("check_line", json!("own of app")),
            Some(Fault::OtherCheck)
        );
    }

    #[test]
    fn the_session_that_records_did_not_register_the_check_unless_it_asked_too() {
        let c = content();
        let mut r = receipt("rc-1", "app", "h-app", 0);
        r.v["check"] = json!("own");
        r.v["check_line"] = json!("own of app");
        let rs = [r];
        assert_eq!(
            fault_of("rc-1", true, &wanted(&c), &rs),
            Some(Fault::OwnCheck)
        );
        let asked = Wanted {
            asker: "verifier",
            ..wanted(&c)
        };
        assert_eq!(fault_of("rc-1", true, &asked, &rs), None);
    }

    #[test]
    fn a_pass_needs_exit_zero_and_a_fail_may_name_a_failing_run() {
        let rs = [receipt("rc-1", "app", "h-app", 1)];
        assert!(!ok_of(said("P-1", true, &["rc-1"], ""), &rs));
        assert!(ok_of(said("P-1", false, &["rc-1"], ""), &rs));
    }

    #[test]
    fn a_receipt_that_is_not_a_run_does_not_count() {
        let mut a = receipt("rc-1", "app", "h-app", 0);
        a.v["type"] = json!("attach");
        assert!(!ok_of(said("P-1", true, &["rc-1"], ""), &[a]));
    }

    #[test]
    fn one_bad_receipt_among_good_ones_spoils_the_item() {
        let rs = [
            receipt("rc-1", "app", "h-app", 0),
            receipt("rc-2", "app", "h-nope", 0),
        ];
        assert!(!ok_of(said("P-1", true, &["rc-1", "rc-2"], ""), &rs));
    }
}
