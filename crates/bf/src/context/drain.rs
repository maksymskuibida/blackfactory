//! Writing the messages that wait in the spool to their logs, and the steps after each of them.

use crate::events::Place;
use crate::refusal::R;
use crate::store::Project;
use crate::turn_spool::{dir, files, for_old_run, place_waiting, put_aside, read_json};
use serde_json::{json, Value};

/// Write every spooled message of the workspace to its log. Returns the events written. A place that
/// cannot be written to (its lock is busy, its intent is gone) does not hold back the others; the
/// first such refusal is returned once every place was tried.
/// Messages for a run of the old flow are passed over; `catch_up` says so, because what it says is shown.
pub fn drain_all(p: &Project) -> R<Vec<Value>> {
    // A message that came while the state folder was made again may have missed its placing.
    if !crate::reader::is_reader(p) {
        place_waiting(p)?;
    }
    let mut out = Vec::new();
    let mut first_err = None;
    let mut seen: Vec<(bool, String, String)> = Vec::new();
    for f in files(&dir(p), "turn-") {
        let Some(v) = read_json(&f) else {
            put_aside(&f, "");
            continue;
        };
        let place = (
            v["workspace"] == json!(true),
            v["space"].as_str().unwrap_or("").to_string(),
            v["intent"].as_str().unwrap_or("").to_string(),
        );
        if for_old_run(p, &v) {
            continue;
        }
        if seen.contains(&place) {
            continue;
        }
        seen.push(place.clone());
        let written = if place.0 {
            let mut q = p.clone();
            q.layout.intent = None;
            crate::context::record::append_many_at(&q, Place::Workspace, Vec::new())
        } else {
            // An intent exists while its head does: it is written when the intent is created. A message
            // is never written into a log at the path of an intent that is not there.
            match p
                .clone()
                .with_intent(&place.1, &place.2)
                .ok()
                .filter(|q| Place::Intent.head_path(q).exists())
            {
                Some(q) => crate::context::record::append_many_at(&q, Place::Intent, Vec::new()),
                None => {
                    // The intent is gone: its messages can be written nowhere and count as lost.
                    for g in files(&dir(p), "turn-") {
                        let same = read_json(&g).is_some_and(|w| {
                            w["workspace"] == json!(false)
                                && w["space"].as_str() == Some(place.1.as_str())
                                && w["intent"].as_str() == Some(place.2.as_str())
                        });
                        if same {
                            put_aside(&g, "");
                        }
                    }
                    Ok(Vec::new())
                }
            }
        };
        match written {
            Ok(w) => out.extend(w),
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}
