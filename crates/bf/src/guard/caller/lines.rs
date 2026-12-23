//! The lines under way that may still call a command that needs its caller.
//!
//! A pass says who made a call, and the command takes the one it finds. A loop, or a line that waits, can make the
//! same call long after the guard looked at it, and would take the pass that somebody else gets in between. So the
//! guard notes each line that may make such a call beyond the pass it got, and a pass that another caller gets while
//! the line is under way serves nobody.
//!
//! The note ends with the tool call. A line in the background goes on after it, and nothing tells when it stops: its
//! note stays until the session ends, for a day at most. One whose words are not written out may call something else
//! altogether, so in the background its note ends after the ten minutes that a pass is good for.

use super::{Caller, CALL_SECS, PASS_SECS};
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

/// The folder of the notes, with one file for each caller.
const FOLDER: &str = "caller-lines";

fn note_of(sd: &Path, who: &Caller) -> PathBuf {
    sd.join(FOLDER)
        .join(&util::sha256_hex(who.who().as_bytes())[..16])
}

fn hash(ident: &str) -> String {
    util::sha256_hex(ident.as_bytes())
}

/// Note a call that the line may make. `dir` is where its pass would lie. One that `waits` goes on after its tool call.
pub fn note(sd: &Path, who: &Caller, dir: &Path, ident: &str, call: &str, waits: bool) {
    use std::io::Write;
    // The call may name a token, whose text lies in no file.
    let line = json!({"session": who.session, "ident": hash(ident), "command": super::command_of(ident),
        "any": super::unread(ident), "dir": dir, "call": call, "at": util::now_secs(), "waits": waits});
    let _ = fs::create_dir_all(sd.join(FOLDER));
    let file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(note_of(sd, who));
    if let Ok(mut f) = file {
        let _ = writeln!(f, "{line}");
    }
}

fn read(note: &Path) -> Vec<Value> {
    let text = fs::read_to_string(note).unwrap_or_default();
    text.lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn age(line: &Value) -> u64 {
    util::now_secs().saturating_sub(line["at"].as_u64().unwrap_or(0))
}

/// Whether the note of a line still counts.
fn counts(line: &Value) -> bool {
    let guessed_and_waits = line["any"] == true && line["waits"] == true;
    age(line)
        <= if guessed_and_waits {
            PASS_SECS
        } else {
            CALL_SECS
        }
}

/// Whether another caller has a line under way that may make this call and take the pass in `dir`.
pub fn held_by_another(sd: &Path, dir: &Path, ident: &str, who: &Caller) -> bool {
    let own = note_of(sd, who);
    let hash = hash(ident);
    let has_token = ident.split(' ').nth(2).is_some_and(|t| !t.is_empty());
    let notes = fs::read_dir(sd.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten();
    notes
        .map(|e| e.path())
        .filter(|note| *note != own)
        .flat_map(|note| read(&note))
        .filter(counts)
        .any(|l| {
            // A command looks in the folder of its intent and in the state folder.
            let there = dir == sd || l["dir"] == json!(dir);
            let may_be = l["any"] == true && l["command"] == super::command_of(ident).as_str();
            (l["ident"] == hash.as_str() && (has_token || there)) || (may_be && there)
        })
}

fn rewrite(note: &Path, change: impl FnMut(Value) -> Option<Value>) {
    // With no line under way this is one failed look.
    if !note.exists() {
        return;
    }
    let kept: Vec<String> = read(note)
        .into_iter()
        .filter_map(change)
        .map(|l| format!("{l}\n"))
        .collect();
    let _ = match kept.is_empty() {
        true => fs::remove_file(note),
        false => fs::write(note, kept.concat()),
    };
}

/// Drop the lines of the caller that are over, as `over` says of the id of the tool call and its age in seconds.
pub fn sweep(sd: &Path, who: &Caller, over: &dyn Fn(&str, u64) -> bool) {
    rewrite(&note_of(sd, who), |l| {
        let ends = l["waits"] != true && over(l["call"].as_str().unwrap_or(""), age(&l));
        (!ends && counts(&l)).then_some(l)
    });
}

/// The harness has put the tool call in the background: its lines go on.
pub fn goes_on(sd: &Path, who: &Caller, call: &str) {
    rewrite(&note_of(sd, who), |mut l| {
        if l["call"] == call {
            l["waits"] = json!(true);
        }
        Some(l)
    });
}

/// The session is over, and so are its lines and those of its agents.
pub fn session_ended(sd: &Path, session: &str) {
    for e in fs::read_dir(sd.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
    {
        rewrite(&e.path(), |l| (l["session"] != session).then_some(l));
    }
}
