//! The guard table (component: the guard table): the writing of `.bf/guard.json`, one
//! signed file for the whole workspace. It holds one section for each intent that exists, each with the
//! space, the intent, the count and the last hash of the log it was built from, its working copies and
//! its human-absent entry, and the rows of the sessions (their space, intent and conductor mark).
//!
//! A command that changes an intent's state takes the workspace lock, reads the last table only then,
//! builds the section of the intent in hand again, carries every other section over only while its
//! count and hash equal that intent's head, signs the whole file and gives it the next number under the
//! same hold. A table that does not verify is built from the logs, section by section.
//! Without the key nothing is written: the table that is there stays as it is.

use crate::lock::guards;
use crate::refusal::R;
use crate::statecache::Cx;
use crate::store::layout;
use crate::store::Project;
use crate::strings::t;
use crate::util;
use serde_json::{json, Value};
use std::fs;

/// The commands the table refuses by their words. The one flow refuses only the call that speaks as the human.
fn deny_commands() -> serde_json::Value {
    let rows = vec![
        serde_json::json!({"words": ["bf", "human-turn"], "reason": t("guard_intents.deny.human_turn", &[])}),
    ];
    serde_json::Value::Array(rows)
}

/// The version of the table's form: a section for each intent.
pub const TABLE_VERSION: u64 = 2;

impl Project {
    /// The paths no agent may write: the list the signed table holds and the automatic sync reads.
    pub fn protected_paths(&self) -> Vec<String> {
        // The one flow closes the signed table's folder and the engine's logs, receipts and evidence; the
        // rest of the project is free.
        layout::engine_places(&self.root)
    }

    /// The path of the guard table's number counter.
    fn guard_gen_path(&self) -> std::path::PathBuf {
        self.state_dir().join("guard.gen")
    }

    /// The last table, when it is whole, signed with the key and not older than the counter. `None` for
    /// any other table, which is then built again from the logs.
    pub(crate) fn last_table(&self) -> Option<Value> {
        let text = fs::read_to_string(self.guard_path()).ok()?;
        let mut table: Value = serde_json::from_str(&text).ok()?;
        if table["v"].as_u64() != Some(TABLE_VERSION) {
            return None;
        }
        let sig = table.as_object_mut()?.remove("sig")?;
        let key = self.read_key()?;
        let want = util::hmac_sha256_hex(
            key.as_bytes(),
            serde_json::to_string(&table).ok()?.as_bytes(),
        );
        if sig.as_str() != Some(want.as_str()) {
            return None;
        }
        let counter = fs::read_to_string(self.guard_gen_path())
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0);
        if table["gen"].as_u64().unwrap_or(0) < counter {
            return None;
        }
        Some(table)
    }

    /// The intents that exist and are not archived, in the registry's order. With a registry that
    /// cannot be read the folders decide.
    fn live_intents(&self, cx: &mut Cx) -> Vec<(String, String)> {
        let all = layout::intents_of(&self.root);
        match cx.registry() {
            Ok(reg) => all
                .into_iter()
                .filter(|(s, i)| {
                    reg.spaces.get(s).map(|x| !x.archived).unwrap_or(true)
                        && reg.intent(s, i).map(|x| !x.archived).unwrap_or(true)
                })
                .collect(),
            Err(_) => all,
        }
    }

    /// The count and the last hash of an intent's log, from its small head file.
    fn head_of(&self, space: &str, intent: &str) -> (u64, String) {
        self.clone()
            .with_intent(space, intent)
            .ok()
            .and_then(|q| crate::events::read_head(&q))
            .map(|h| (h.count, h.last_hash))
            .unwrap_or((0, String::new()))
    }

    /// The section of one intent, built from that intent's state: its working copies by path, space and
    /// intent, the files each may write, and its human-absent entry.
    fn build_section(&self, cx: &mut Cx, space: &str, intent: &str) -> R<Value> {
        let q = self.clone().with_intent(space, intent)?;
        // The head is read first, then the state: an append writes its line before it moves the head, so
        // the rows are never older than the stamp, and a stamp left behind by an append meanwhile makes
        // the next renewal build the section again, never stale rows that read as current. No lock
        // of the log is held across the replay: each load takes it only for its read of the file.
        let (count, hash) = q.head_of(space, intent);
        // The log of a run of the old flow is never replayed by the one flow: its section names no copy
        // and no flag.
        if crate::hook::shape::of(&q).is_closed() {
            return Ok(json!({
                "space": space,
                "intent": intent,
                "count": count,
                "hash": hash,
                "state": q.layout.intent_state(&q.state_dir()).to_string_lossy(),
                "worktrees": [],
                "absent": {"on": false, "returning": [], "deny_tools": []},
            }));
        }
        let here = self.layout.has_intent() && self.space() == space && self.intent() == intent;
        let mut other = (!here).then(|| cx.at(&q));
        let state = other.as_mut().unwrap_or(cx).state_now().ok();
        let absent = match state {
            Some(s) => json!({
                "on": crate::absent::is_on(s),
                "returning": s.absent.returning.keys().collect::<Vec<_>>(),
                "deny_tools": q.policy.absent.deny_tools,
            }),
            None => {
                json!({"on": false, "returning": Vec::<String>::new(), "deny_tools": q.policy.absent.deny_tools})
            }
        };
        Ok(json!({
            "space": space,
            "intent": intent,
            "count": count,
            "hash": hash,
            "state": q.layout.intent_state(&q.state_dir()).to_string_lossy(),
            "absent": absent,
        }))
    }

    /// Where an intent's own folders lie, as paths from the workspace root: the drafts, the pages and the
    /// idea file, the only paths an agent of a session tied to that intent writes there.
    fn intent_entry(&self, space: &str, intent: &str) -> R<Value> {
        let q = self.clone().with_intent(space, intent)?;
        Ok(json!({
            "space": space,
            "intent": intent,
            "flat": q.layout.is_flat(),
            "drafts": q.layout.root_relative(&q.drafts_dir()),
            "pages": q.layout.root_relative(&q.pages_dir()),
            "idea": q.layout.root_relative(&q.idea_path()),
        }))
    }

    /// The rows of the sessions: each session's id with its space, intent and conductor mark.
    fn session_rows(&self) -> Vec<Value> {
        let dir = self.state_dir();
        let mut rows: Vec<Value> = Vec::new();
        let Ok(rd) = fs::read_dir(dir.join("sessions")) else {
            return rows;
        };
        let mut ids: Vec<String> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                name.strip_suffix(".json").map(|s| s.to_string())
            })
            .collect();
        ids.sort();
        for id in ids {
            if let Ok(Some(f)) = crate::session::files::read_in(&dir, &id) {
                rows.push(json!({
                    "id": id,
                    "space": f.space,
                    "intent": f.intent,
                    "conductor": f.conductor,
                }));
            }
        }
        rows
    }

    /// Rewrite `.bf/guard.json`. Called by every command that changes state, and at a tie and a switch of
    /// a session. It takes the workspace lock first and reads the last table only then.
    pub fn write_guard(&self) -> R<()> {
        write(&mut Cx::uncached(self))
    }

    /// The transcript folder that the table closes. Where the state folder is hidden or lost, a folder that the
    /// policy names counts no more until somebody asks for it (`store::programs`). It stays closed while the last
    /// signed table closes it and the policy still names it. The harness's own folders are closed beside it.
    fn transcript_root_after(&self, last: Option<&Value>) -> String {
        let now = self.transcript_root();
        let before = last.and_then(|l| l["transcript_root"].as_str());
        let Some(before) = before.filter(|b| !b.is_empty() && *b != now) else {
            return now;
        };
        let named = Self::transcript_root_of(&crate::policy::space::load_space(self));
        if named == before {
            named
        } else {
            now
        }
    }

    /// The table, signed with `key`, with the workspace lock held by the caller's context.
    fn write_table(&self, cx: &mut Cx, key: &str) -> R<()> {
        let last = self.last_table();
        let acting: Option<(String, String)> = self
            .layout
            .intent
            .as_ref()
            .map(|i| (self.layout.space.clone(), i.clone()));
        let live = self.live_intents(cx);
        let mut sections: Vec<Value> = Vec::new();
        let mut entries: Vec<Value> = Vec::new();
        // The `.bf/work` folders of the worktrees that hold a copy a worktree session made: a path below
        // one is judged as a path below the main checkout's work folder.
        let mut work_prefixes: Vec<String> = Vec::new();
        for (space, intent) in &live {
            if let Ok(e) = self.intent_entry(space, intent) {
                entries.push(e);
            }
            if let Ok(q) = self.clone().with_intent(space, intent) {
                for w in q.worktree_work_roots() {
                    let w = w.to_string_lossy().to_string();
                    if !work_prefixes.contains(&w) {
                        work_prefixes.push(w);
                    }
                }
            }
            let is_acting = acting
                .as_ref()
                .map(|(s, i)| s == space && i == intent)
                .unwrap_or(false);
            // Another intent's section is carried over only while its count and hash equal its head.
            if !is_acting {
                if let Some(old) = last
                    .as_ref()
                    .and_then(|l| l["sections"].as_array())
                    .and_then(|a| {
                        a.iter().find(|s| {
                            s["space"].as_str() == Some(space)
                                && s["intent"].as_str() == Some(intent)
                        })
                    })
                {
                    let (count, hash) = self.head_of(space, intent);
                    if old["count"].as_u64() == Some(count)
                        && old["hash"].as_str() == Some(hash.as_str())
                    {
                        sections.push(old.clone());
                        continue;
                    }
                }
            }
            sections.push(self.build_section(cx, space, intent).unwrap_or_else(|_| {
                json!({"space": space, "intent": intent, "count": 0, "hash": "",
                    "state": "", "absent": {"on": false, "returning": [], "deny_tools": []}})
            }));
        }
        // Each table is newer than the last: the guard refuses a signed table older than the counter
        // kept next to the key, so putting an old table back loosens nothing. The counter may be missing or
        // behind: a sandbox that hides the state folder shows none. The last table then says where to go on.
        let of_last = last.as_ref().and_then(|l| l["gen"].as_u64()).unwrap_or(0);
        let gen_path = self.guard_gen_path();
        let gen = fs::read_to_string(&gen_path)
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .unwrap_or(0)
            .max(of_last)
            + 1;
        let mut table = json!({
            "v": TABLE_VERSION,
            "root": self.root.to_string_lossy(),
            "allow": self.policy.guard.allow,
            "protected": self.protected_paths(),
            "work_prefix": self.work_root().to_string_lossy(),
            "work_prefixes": work_prefixes,
            "deny_commands": deny_commands(),
            "command_tools": self.policy.guard.command_tools,
            "input_tools": self.policy.guard.input_tools,
            "transcript_root": self.transcript_root_after(last.as_ref()),
            "harness": harness_folders(),
            "gen": gen,
            "state_dir": self.state_dir().to_string_lossy(),
            "state_id": self.config.project_id,
            "sections": sections,
            "intents": entries,
            "sessions": self.session_rows(),
            "main_branch": self.repos.first().map(|r| r.branch.clone()).unwrap_or_else(|| self.config.main_branch.clone()),
            "workspace": self.workspace,
            "repos": self.repos.iter().map(|r| json!({"name": r.name, "path": r.path.to_string_lossy(), "branch": r.branch})).collect::<Vec<_>>(),
            "branch_prefix": self.config.branch_prefix,
        });
        // Sign the table with the key, so a table planted or emptied by hand does not pass.
        let sig = util::hmac_sha256_hex(key.as_bytes(), serde_json::to_string(&table)?.as_bytes());
        table["sig"] = json!(sig);
        util::atomic_write(
            &self.guard_path(),
            serde_json::to_string_pretty(&table)?.as_bytes(),
        )?;
        util::atomic_write(&gen_path, gen.to_string().as_bytes())?;
        Ok(())
    }
}

/// `Project::write_guard` for a command that has its context: the state of the intent in hand is not read again.
/// Without the key it writes nothing. The guard refuses every call over an unsigned table, and a sandbox can hide
/// the key from one command of a machine that holds it. The next command with the key writes the table.
pub fn write(cx: &mut Cx) -> R<()> {
    let p = cx.project().clone();
    let Some(key) = p.read_key() else {
        return Ok(());
    };
    let mut hold = guards::workspace(cx, &t("guard_intents.table.lock_step", &[]))?;
    p.write_table(hold.cx(), &key)
}

/// The harness's session folder and transcript folder as the signed table carries them: each
/// as an absolute folder resolved by the one resolver and, beside it, its real path, and the names
/// of the two session variables. With no home for the account no folder is written, and the guard then
/// denies by the `~` form and the parts below the home alone.
pub(crate) fn harness_folders() -> Value {
    let one = |kind: &str, path: &str| -> Option<Value> {
        let abs = crate::session::home::resolve_tilde(path)?;
        let real = fs::canonicalize(&abs).unwrap_or_else(|_| abs.clone());
        Some(json!({
            "kind": kind,
            "abs": abs.to_string_lossy(),
            "real": real.to_string_lossy(),
        }))
    };
    let folders: Vec<Value> = [
        one("session", crate::adapter::DATA.session_dir),
        one("transcript", crate::adapter::DATA.transcript_dir),
    ]
    .into_iter()
    .flatten()
    .collect();
    json!({
        "folders": folders,
        "variables": [crate::adapter::DATA.fallback_variable, "BF_SESSION"],
    })
}
