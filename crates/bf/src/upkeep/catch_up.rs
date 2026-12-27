//! The steps after the record of a message of the human, done by whichever process has the time.

use crate::absent;
use crate::context::drain::drain_all;
use crate::statecache::Cx;
use crate::store::head::Place;
use crate::store::Project;
use crate::turn_spool::{
    dir, durable_write, files, for_old_run, read_json, sealed_text, tell_old_runs, waiting_in,
    Budget, FLAG_STEP_MS, GUARD_STEP_MS,
};
use crate::util;
use crate::words::done::words_of;
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The context for the log of `q`: the one in hand when that is its place, else one made from it, kept in `other`.
fn context_of<'a>(cx: &'a mut Cx, other: &'a mut Option<Cx>, q: &Project) -> &'a mut Cx {
    let at = |p: &Project| (p.space().to_string(), p.layout.intent.clone());
    if at(cx.project()) == at(q) {
        return cx;
    }
    other.insert(cx.at(q))
}

/// The event the log holds for the spooled message `id`, looked for in `fresh` first.
fn event_of(q: &Cx, place: Place, id: &str, fresh: &[Value]) -> Option<Value> {
    let hit = |e: &&Value| e.get("spool").and_then(|s| s.as_str()) == Some(id);
    if let Some(e) = fresh.iter().find(hit) {
        return Some(e.clone());
    }
    let log = q.log_at(place).ok()?;
    log.events.iter().rev().find(hit).cloned()
}

/// Whether the turn's part of the flag already wrote its event: every event it writes for a turn names
/// that turn (`turn`). A part that wrote nothing changes nothing when it runs again.
fn flag_part_ran(q: &Cx, tseq: u64) -> bool {
    q.log().is_ok_and(|log| {
        log.events.iter().any(|e| {
            e["kind"].as_str().is_some_and(|k| k.starts_with("absent."))
                && e["turn"].as_u64() == Some(tseq)
        })
    })
}

/// What the steps of each message need beside the context.
struct Steps<'a> {
    p: &'a Project,
    dir: &'a Path,
    mac: &'a util::HmacKey,
    /// The messages that this catch-up wrote to their logs.
    fresh: &'a [Value],
    budget: &'a Budget,
    /// The logs that take no message now, as one that does not verify. They hold back no step for another log.
    held: BTreeSet<String>,
}

impl Steps<'_> {
    /// The steps of the message that the note `f` names. `false` when they stay due and no later message may go on.
    fn of_message(&mut self, cx: &mut Cx, f: &Path, say: &mut absent::Say) -> bool {
        // Only a sealed note is followed; another is put aside.
        let Some(v) = read_json(f).filter(|v| {
            v["mac"].as_str() == Some(self.mac.hex(sealed_text(v).as_bytes()).as_str())
        }) else {
            let _ = fs::rename(f, f.with_extension("unsealed"));
            return true;
        };
        // The steps of a message that is passed over are never due, and hold back no later one.
        if for_old_run(self.p, &v) {
            return true;
        }
        let of_log = json!([v["workspace"], v["space"], v["intent"]]).to_string();
        if self.held.contains(&of_log) {
            return true;
        }
        let id = v["id"].as_str().unwrap_or("");
        let payload = &v["payload"];
        let recorded = v["recorded"].as_bool().unwrap_or(false);
        // The message's own place: the turn file is gone once written, so the event is looked for in
        // both logs the message can lie in.
        let session = crate::gates::payload_session(payload).to_string();
        let place = if v["workspace"] == json!(true) {
            let mut w = self.p.clone();
            w.layout.intent = None;
            Some((w, Place::Workspace))
        } else {
            self.p
                .clone()
                .with_intent(
                    v["space"].as_str().unwrap_or(""),
                    v["intent"].as_str().unwrap_or(""),
                )
                .ok()
                .map(|q| (q, Place::Intent))
        };
        let mut other = None;
        let found = place.and_then(|(q, pl)| {
            let q = context_of(cx, &mut other, &q);
            event_of(q, pl, id, self.fresh).map(|e| (q, e))
        });
        let Some((q, ev)) = found else {
            // Still in the spool: it stays due, and so does every later one of the same log. A message that is in no
            // log and no longer in the spool (put aside, or its intent is gone) has no steps left.
            if self.dir.join(format!("turn-{id}.json")).exists() {
                self.held.insert(of_log);
                return true;
            }
            let _ = fs::remove_file(f);
            return true;
        };
        // The steps act on the message as the log holds it: a note whose words differ is put aside.
        let words = |k: &str| payload.get(k).and_then(|x| x.as_str());
        let prompt = if ev["kind"] == "human.turn" {
            words("prompt").or_else(|| words("user_prompt"))
        } else {
            words("prompt")
        }
        .unwrap_or("");
        // The log holds the human's words, and the whole message beside them when Done sent it. A message an older build
        // recorded holds the whole prompt.
        let said = match words_of(&ev) {
            (text, whole) if whole.is_empty() => text,
            (_, whole) => whole,
        };
        if (said != prompt && said != crate::gates::typed_words(prompt))
            || ev["session"].as_str().is_some_and(|s| s != session)
        {
            let _ = fs::rename(f, f.with_extension("unsealed"));
            return true;
        }
        if q.project().layout.has_intent() && !self.flag_part(q, payload, recorded, &ev, say) {
            return false;
        }
        let _ = fs::remove_file(f);
        true
    }

    /// The turn's part of the human-absent flag. `false` when it is not done.
    fn flag_part(
        &self,
        q: &mut Cx,
        payload: &Value,
        recorded: bool,
        ev: &Value,
        say: &mut absent::Say,
    ) -> bool {
        if !self.budget.left(FLAG_STEP_MS) {
            return false;
        }
        let tseq = ev["seq"].as_u64().unwrap_or(0);
        // A message this catch-up just wrote has had no flag part yet: no read of the log to ask.
        let just_written = self.fresh.iter().any(|e| e.get("spool") == ev.get("spool"));
        // The table is renewed for a message only when it changed a row of it: while the flag is on
        // (it may mark the session returning). With the flag off the rows stay as they are, and the
        // section's stamp is brought up to date by the next renewal of any command.
        let mut renew = false;
        if just_written || !flag_part_ran(q, tseq) {
            match absent::on_turn_with(q, payload, recorded, ev) {
                Ok((s, r)) => {
                    say.human.extend(s.human);
                    say.conductor.extend(s.conductor);
                    renew = r;
                }
                Err(_) => return false,
            }
        } else if recorded {
            // The flag's part ran in an earlier catch-up that stopped before the renewal.
            renew = q.state_now().map_or(true, absent::turn_changes_guard);
        }
        // The renewal of the guard table is due for this intent (done below, once).
        if renew {
            let note = json!({"space": q.project().space(), "intent": q.project().intent()});
            let _ = durable_write(
                &self.dir.join(format!(
                    "guard-{}.json",
                    util::sha256_hex(note.to_string().as_bytes())
                )),
                note.to_string().as_bytes(),
            );
        }
        true
    }
}

/// The renewals of the guard table that are due.
fn renew_the_tables(cx: &mut Cx, p: &Project, d: &Path, budget: &Budget) {
    for g in files(d, "guard-") {
        if !budget.left(GUARD_STEP_MS) {
            break;
        }
        let Some(v) = read_json(&g) else {
            let _ = fs::remove_file(&g);
            continue;
        };
        let q = p.clone().with_intent(
            v["space"].as_str().unwrap_or(""),
            v["intent"].as_str().unwrap_or(""),
        );
        // An intent that is gone needs no table of its own: the note goes.
        let renewed = |q: &Project| {
            let mut other = None;
            crate::guardtable::write(context_of(cx, &mut other, q)).is_ok()
        };
        if q.as_ref().map_or(true, renewed) {
            let _ = fs::remove_file(&g);
        }
    }
}

/// Run the steps after the record that are still due, oldest message first, while the budget allows:
/// write the spooled messages to their logs, then for each message the cost note and the turn's part of
/// the human-absent flag, and last the renewal of the guard table of each intent a message went to. A
/// step that fails or is not reached stays due; a renewal not reached is noted (`guard-*`). Only one
/// process catches up at a time; another finds the work taken and returns.
pub fn catch_up(cx: &mut Cx, budget: Budget) -> (absent::Say, Vec<Value>) {
    let p = &cx.project().clone();
    let mut say = absent::Say::default();
    let d = dir(p);
    let due = |prefix: &str| !files(&d, prefix).is_empty();
    if !due("follow-") && !waiting_in(&d) && !due("guard-") {
        return (say, Vec::new());
    }
    let Ok(lockf) = fs::create_dir_all(&d).and_then(|_| {
        fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(d.join("follow.lock"))
    }) else {
        return (say, Vec::new());
    };
    if lockf.try_lock().is_err() || !budget.may_start() {
        return (say, Vec::new());
    }
    // Said here only: a hook's text is shown to the human, and what another command writes to standard error,
    // such as a status asked for by a timer, may be read by nobody.
    say.human.extend(tell_old_runs(p));
    let fresh = drain_all(p).unwrap_or_default();
    let Some(key) = p.read_key() else {
        return (say, fresh);
    };
    let mac = util::HmacKey::new(key.as_bytes());
    let mut steps = Steps {
        p,
        dir: &d,
        mac: &mac,
        fresh: &fresh,
        budget: &budget,
        held: BTreeSet::new(),
    };
    for f in files(&d, "follow-") {
        if !budget.may_start() || !steps.of_message(cx, &f, &mut say) {
            break;
        }
    }
    renew_the_tables(cx, p, &d, &budget);
    // The steps wrote to the logs beside what the context holds.
    cx.freshen();
    (say, fresh)
}
