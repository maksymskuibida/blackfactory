//! The end of a turn, in its fixed order: record the spooled messages, take back unasked changes of rule files,
//! answer the reminders of the hook table, sync. A turn that a reminder holds is not over, so the sync waits for
//! the end that goes through.

use super::{named_event, shape, MakeCx};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use serde_json::{json, Value};

/// The part of the stop hook's limit (60 s in the harness's settings) the catch-up may use.
const CATCH_UP_MS: u64 = 10_000;

/// When the calls of the sync that reach the remote have to be over, from the start of the hook. What is left until
/// the harness's limit is for moving the files, which is never cut off.
const REMOTE_MS: u64 = 45_000;

/// How long the sync waits for a lock.
const SYNC_WAIT_MS: u64 = 5_000;

/// The file of the state folder with the last "no" of the sync that was handed to Claude.
const SAID: &str = "sync-said";
/// The same for what a sync that went through had to say.
const TOLD: &str = "sync-told";
/// The commits with a product file that were named already, a hash of each in a line, the newest last.
const PRODUCT: &str = "sync-product";
/// How many of them are kept.
const PRODUCT_KEPT: usize = 2_000;
/// What waits for the next prompt of a session. The name goes on with a hash of the session.
const WAITS: &str = "sync-waits";

/// The end of a turn that the harness asked about.
struct End<'a> {
    session: &'a str,
    /// The harness says that this end was turned back before. A "no" does not turn it back again.
    again: bool,
}

/// What a step has to say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Said {
    /// Lines the human sees.
    pub human: Vec<String>,
    /// Lines handed to Claude. The end of a turn has one way to hand Claude a line: the turn goes on with it.
    pub claude: Vec<String>,
}

pub(super) fn run(p: &Project, payload: &Value, make_cx: &MakeCx, warm: &MakeCx) -> Option<Value> {
    // A machine without the key records nothing. The table's reminders are shown there.
    let reader = crate::reader::is_reader(p);
    let mut spooled = Said::default();
    if !reader {
        crate::around::hooktable::mark_reached(&p.state_dir(), "stop");
        // A session tied to no intent has no message to catch up, and a run of the old flow is never written to.
        if shape::writable(p) {
            spooled = record_spooled(&mut make_cx(p));
        }
    }
    // Asked before the next step, which writes down what stands now.
    let way = crate::rulefiles::turn::way_edited(p, crate::gates::payload_session(payload));
    let rules = take_back_rule_changes(p, payload);
    // An edit of the way of building stays, so it goes on the list for the human here.
    if way && !reader && shape::writable(p) && p.layout.has_intent() {
        let _ = crate::around::view::note_policy_change(&mut make_cx(p));
    }
    let reminded = match reader {
        true => super::around::on_reader(p, "stop", payload, make_cx),
        false => named_event(p, "stop", payload, make_cx, warm),
    };
    let again = payload["stop_hook_active"] == true;
    crate::around::states::turn_ends(p, crate::gates::payload_session(payload), again);
    let before = answer(reminded, &[spooled, rules]);
    if held(before.as_ref()) {
        return before;
    }
    let said = answer(before, &[sync(p, payload, make_cx)]);
    if !held(said.as_ref()) {
        crate::rulefiles::turn::over(p, crate::gates::payload_session(payload));
    }
    said
}

/// Whether the answer turns the end of the turn back.
fn held(answer: Option<&Value>) -> bool {
    answer.is_some_and(|v| v["decision"] == "block")
}

/// Step 1: the human's messages that wait in the spool go into their logs.
fn record_spooled(cx: &mut Cx) -> Said {
    let _cap = crate::lock::cap_wait(CATCH_UP_MS);
    let budget = crate::turn_spool::Budget::of_ms(CATCH_UP_MS);
    let (say, _) = crate::upkeep::catch_up::catch_up(cx, budget);
    Said {
        human: say.human,
        claude: say.conductor,
    }
}

/// Step 2: a change of a rule file that nobody asked for goes back. It runs on a reader, in a run of the old flow
/// and in a session with no intent too.
fn take_back_rule_changes(p: &Project, payload: &Value) -> Said {
    let said = crate::rulefiles::turn::end(p, crate::gates::payload_session(payload));
    Said {
        human: said.human.into_iter().collect(),
        claude: said.claude.into_iter().collect(),
    }
}

/// Step 4: a cloud key machine syncs. It runs only when the turn really ends. A "no" is handed to Claude once, and
/// the human sees one line each time the state stays behind.
fn sync(p: &Project, payload: &Value, make_cx: &MakeCx) -> Said {
    use crate::remote::{compare, sync};
    if !matches!(
        crate::key::find(&p.state_dir(), &p.root),
        crate::key::Found::Environment(_)
    ) {
        return Said::default();
    }
    let end = End {
        session: crate::gates::payload_session(payload),
        again: payload["stop_hook_active"] == true,
    };
    if crate::remote::notice::is_off(p) {
        return Said::default();
    }
    if p.config.state_branch.trim().is_empty() {
        let text = t("join.turn.no_branch", &[]);
        return once(p, &end, "join.turn.no_branch", text.clone(), text);
    }
    let _settled = crate::gitx::settled();
    match compare::to_send(p) {
        Ok(false) => return Said::default(),
        Ok(true) => {}
        Err(e) => return refused(p, &end, &e),
    }
    let until = crate::turn_spool::hook_start() + std::time::Duration::from_millis(REMOTE_MS);
    let _end = crate::gitx::end_remote_calls_at(until);
    let _cap = crate::lock::cap_wait(SYNC_WAIT_MS);
    let mut others: Vec<String> = Vec::new();
    match sync::run(&mut make_cx(p), &mut |subjects| others = subjects.to_vec()) {
        Ok(report) => {
            let _ = std::fs::remove_file(p.state_dir().join(SAID));
            use crate::remote::told::{news_of, rules_of};
            let (news, rules) = (news_of(&report), rules_of(&report));
            let mut human = [news.clone(), rules.clone()].concat();
            if !others.is_empty() {
                human.push(t("sync.push.also", &[]));
                human.extend(others);
            }
            if report.first_push {
                human.push(t("sync.notice.leak", &[("remote", &report.remote)]));
            }
            // Claude goes on with ids and verifications that the join may have changed, and hears of the rule files.
            let mut claude = if report.joined.is_empty() {
                Vec::new()
            } else {
                news
            };
            claude.extend(rules);
            let whole = |lines: Vec<String>| -> Vec<String> {
                (!lines.is_empty())
                    .then(|| lines.join("\n"))
                    .into_iter()
                    .collect()
            };
            Said {
                human: whole(human),
                claude: match claude.is_empty() {
                    true => Vec::new(),
                    false => {
                        let text = claude.join("\n");
                        handed(p, &end, TOLD, &text.clone(), text)
                    }
                },
            }
        }
        Err(e) => refused(p, &end, &e),
    }
}

fn refused(p: &Project, end: &End, e: &crate::refusal::Fail) -> Said {
    let why = match e {
        crate::refusal::Fail::Refused(r) => &r.because,
        crate::refusal::Fail::Error(e) => e,
    };
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    let human = t("join.turn.human", &[("why", &why)]);
    if let crate::refusal::Fail::Refused(no) = e {
        if let Some(news) = crate::remote::sync::product::of_product(no) {
            return over_product(p, end, no, news, human);
        }
    }
    once(p, end, &which(e), e.to_string(), human)
}

/// The "no" over product files stands until a person decides, so it is said once for the same commits, to the human too. The
/// reason names them. What a later sync did here before it stopped is said by itself.
fn over_product(
    p: &Project,
    end: &End,
    no: &crate::refusal::Refusal,
    news: Option<String>,
    human: String,
) -> Said {
    if !has_new_product(p, no) {
        let news = news.filter(|news| is_new(p, TOLD, news));
        return match news {
            Some(news) => Said {
                human: vec![news.clone()],
                claude: to_claude(p, end, news),
            },
            None => Said::default(),
        };
    }
    // The text holds the news too.
    if let Some(news) = news {
        is_new(p, TOLD, &news);
    }
    Said {
        human: vec![human],
        claude: to_claude(
            p,
            end,
            crate::refusal::Fail::Refused(no.clone()).to_string(),
        ),
    }
}

/// Whether the "no" is over a commit that no turn end named yet. All of them are noted. Another "no" in between, or a sync that
/// went through from another branch, forgets none.
fn has_new_product(p: &Project, no: &crate::refusal::Refusal) -> bool {
    let commits = crate::remote::sync::product::told_apart(p).unwrap_or_default();
    let mut commits: Vec<String> = commits.into_iter().collect();
    if commits.is_empty() {
        commits.push(without_hashes(&no.because));
    }
    let file = p.state_dir().join(PRODUCT);
    let was = std::fs::read_to_string(&file).unwrap_or_default();
    let mut all: Vec<String> = was.lines().map(str::to_string).collect();
    let hashes = commits
        .iter()
        .map(|c| crate::util::sha256_hex(c.as_bytes()));
    let new: Vec<String> = hashes.filter(|h| !all.contains(h)).collect();
    if new.is_empty() {
        return false;
    }
    all.extend(new);
    let from = all.len().saturating_sub(PRODUCT_KEPT);
    // What cannot be noted is not new, or the turn would never end.
    crate::util::atomic_write(&file, all[from..].join("\n").as_bytes()).is_ok()
}

/// What makes this "no" another one than the last: its own words and steps. git's words stand in the reason and change
/// from try to try, and so do the numbers in an error.
fn which(e: &crate::refusal::Fail) -> String {
    match e {
        crate::refusal::Fail::Refused(r) => without_hashes(
            &[vec![r.refused.clone()], r.do_this.clone()]
                .concat()
                .join("\n"),
        ),
        crate::refusal::Fail::Error(e) => without_numbers(e),
    }
}

/// A text without the hashes of commits in it, which change when the remote moves.
fn without_hashes(text: &str) -> String {
    let is_hash = |w: &&str| w.len() >= 7 && w.bytes().all(|b| b.is_ascii_hexdigit());
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty() && !is_hash(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// A text without its digits: a process, a time or a count in it does not make it another one.
fn without_numbers(text: &str) -> String {
    text.chars().filter(|c| !c.is_ascii_digit()).collect()
}

/// The text for Claude, unless it is the one that was handed over last, and the line for the human. `which` says which
/// "no" it is.
fn once(p: &Project, end: &End, which: &str, text: String, human: String) -> Said {
    Said {
        human: vec![human],
        claude: handed(p, end, SAID, which, text),
    }
}

/// `text` for Claude, unless the thing that `which` names was handed over last. An end that was turned back already is
/// not turned back again: the text then waits for the next prompt.
fn handed(p: &Project, end: &End, name: &str, which: &str, text: String) -> Vec<String> {
    match is_new(p, name, which) {
        true => to_claude(p, end, text),
        false => Vec::new(),
    }
}

fn to_claude(p: &Project, end: &End, text: String) -> Vec<String> {
    if end.again {
        keep(p, end.session, &text);
        return Vec::new();
    }
    vec![text]
}

/// Whether `which` differs from what was handed over last under this name, noted at once. What cannot be noted is not
/// new, or the turn would never end.
fn is_new(p: &Project, name: &str, which: &str) -> bool {
    let file = p.state_dir().join(name);
    let hash = crate::util::sha256_hex(which.as_bytes());
    let known = std::fs::read_to_string(&file).is_ok_and(|was| was.trim() == hash);
    !known && crate::util::atomic_write(&file, hash.as_bytes()).is_ok()
}

/// The file with what waits for this session.
fn waits(p: &Project, session: &str) -> std::path::PathBuf {
    let hash = crate::util::sha256_hex(session.as_bytes());
    p.state_dir().join([WAITS, &hash[..16]].join("-"))
}

/// Keep a text for Claude until the next prompt of the session.
fn keep(p: &Project, session: &str, text: &str) {
    let file = waits(p, session);
    let was = std::fs::read_to_string(&file).unwrap_or_default();
    let whole = match was.trim() {
        "" => text.to_string(),
        was => [was, text].join("\n\n"),
    };
    let _ = crate::util::atomic_write(&file, whole.as_bytes());
}

/// What the end of a turn could not hand to Claude in this session, once.
pub(super) fn waiting(p: &Project, session: &str) -> Option<String> {
    let file = waits(p, session);
    let text = std::fs::read_to_string(&file).ok()?;
    std::fs::remove_file(&file).ok()?;
    (!text.trim().is_empty()).then_some(text)
}

/// The answer with the lines of the steps added.
fn answer(before: Option<Value>, steps: &[Said]) -> Option<Value> {
    let lines = |of: fn(&Said) -> &Vec<String>| {
        let all: Vec<&str> = steps.iter().flat_map(of).map(String::as_str).collect();
        all.join("\n\n")
    };
    let (human, claude) = (lines(|s| &s.human), lines(|s| &s.claude));
    if human.is_empty() && claude.is_empty() {
        return before;
    }
    let mut v = before.filter(Value::is_object).unwrap_or_else(|| json!({}));
    let mut add = |field: &str, text: &str| {
        if !text.is_empty() {
            let was = v[field].as_str().unwrap_or("");
            v[field] = json!(if was.is_empty() {
                text.to_string()
            } else {
                format!("{was}\n\n{text}")
            });
        }
    };
    add("systemMessage", &human);
    add("reason", &claude);
    if !claude.is_empty() {
        v["decision"] = json!("block");
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(human: &str, claude: &str) -> Said {
        let one = |s: &str| (!s.is_empty()).then(|| s.to_string()).into_iter().collect();
        Said {
            human: one(human),
            claude: one(claude),
        }
    }

    #[test]
    fn the_lines_of_the_steps_join_the_answer_of_the_reminders() {
        assert_eq!(answer(None, &[Said::default()]), None);
        let reminder = json!({"decision": "block", "reason": "look at the list"});
        assert_eq!(
            answer(Some(reminder.clone()), &[Said::default()]),
            Some(reminder.clone())
        );
        assert_eq!(
            answer(
                Some(reminder),
                &[said("one line", ""), said("two", "a file went back")]
            ),
            Some(
                json!({"decision": "block", "reason": "look at the list\n\na file went back",
                "systemMessage": "one line\n\ntwo"})
            )
        );
        assert_eq!(
            answer(None, &[said("one line", "")]),
            Some(json!({"systemMessage": "one line"}))
        );
    }

    #[test]
    fn only_a_turn_that_ends_is_synced() {
        assert!(!held(None));
        assert!(!held(Some(&json!({"systemMessage": "x"}))));
        assert!(held(answer(None, &[said("", "go on")]).as_ref()));
    }

    #[test]
    fn two_different_errors_are_two_and_the_same_with_other_numbers_is_one() {
        let of = |text: &str| which(&crate::refusal::Fail::Error(text.to_string()));
        assert_eq!(of("process 12 broke"), of("process 13 broke"));
        assert_ne!(of("process 12 broke"), of("the disk is full"));
    }
}
