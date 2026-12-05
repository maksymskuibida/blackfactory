//! The guard table (component: the guard table): the writing of `.bf/guard.json`, moved out of `store.rs` with no change of behaviour (C-1).

use crate::refusal::R;
use crate::schema;
use crate::store::Project;
use crate::util;
use serde_json::{json, Value};
use std::fs;

impl Project {
    /// The paths no agent may write: the list the signed table holds and the automatic sync reads.
    pub fn protected_paths(&self) -> Vec<String> {
        let mut protected: Vec<String> = vec![
            "factory/".into(),
            ".bf/".into(),
            ".claude/settings.json".into(),
            ".claude/settings.local.json".into(),
            ".claude/skills/factory-panel/".into(),
            ".git/hooks/".into(),
            ".git/config".into(),
        ];
        protected.extend(self.policy.guard.protected_extra.iter().cloned());
        protected
    }

    /// Rewrite `.bf/guard.json`. Called by every command that changes state.
    pub fn write_guard(&self) -> R<()> {
        let state = crate::events::replay(self).ok();
        let protected = self.protected_paths();

        let mut worktrees: Vec<Value> = Vec::new();
        let units = self
            .list_records(schema::kind_by_name("unit"))
            .unwrap_or_default();
        let cps = self
            .list_records(schema::kind_by_name("checkpoint"))
            .unwrap_or_default();
        let pl = crate::plan::load(self).ok();
        for u in &units {
            let id = u["id"].as_str().unwrap_or("");
            let active = state
                .as_ref()
                .and_then(|s| s.units.get(id))
                .map(|us| !matches!(us.state.as_str(), "landed" | "parked"))
                .unwrap_or(false);
            if !active {
                continue;
            }
            worktrees.push(json!({
                "kind": "unit",
                "id": id,
                "path": self.work_dir().join(id).to_string_lossy(),
                // The record's list plus the grants of the run log (R-84).
                "files": match state.as_ref() {
                    Some(s) => json!(crate::scope::unit_files(s, u)),
                    None => u["files"].clone(),
                },
            }));
        }
        for k in &cps {
            let id = k["id"].as_str().unwrap_or("");
            // While a sync of the main branch into this checkpoint waits for its resolver, the resolver may
            // write exactly the conflicted files here (and report); nothing else changes in a
            // checkpoint's working copy.
            let sync_files: Vec<String> = state
                .as_ref()
                .and_then(|s| s.sync_open.as_ref())
                .filter(|o| o.checkpoint == id && o.phase == "resolve")
                .map(crate::run::sync_allowed)
                .unwrap_or_default();
            // The audits of this checkpoint and the role each directive names: that role reports the audit
            // from here with `--check` and its token, whether or not it has a role of its own (the verifier).
            let audits: Vec<Value> = pl
                .as_ref()
                .map(|pl| {
                    crate::ckaudit::sources(pl, id)
                        .into_iter()
                        .map(|c| json!({"check": c, "role": crate::ckaudit::role_of(pl, &c)}))
                        .collect()
                })
                .unwrap_or_default();
            worktrees.push(json!({
                "kind": "checkpoint",
                "id": id,
                "audits": audits,
                "path": self.work_dir().join(id).to_string_lossy(),
                "files": sync_files,
                "sync": state
                    .as_ref()
                    .and_then(|s| s.sync_open.as_ref())
                    .map(|o| o.checkpoint == id && matches!(o.phase.as_str(), "resolve" | "review"))
                    .unwrap_or(false),
            }));
        }
        // Each table is newer than the last: the guard refuses a signed table older than the counter
        // kept next to the key, so putting an old table back loosens nothing.
        let gen_path = self.state_dir().join("guard.gen");
        let gen = fs::read_to_string(&gen_path)
            .ok()
            .and_then(|t| t.trim().parse::<u64>().ok())
            .unwrap_or(0)
            + 1;
        let table = json!({
            "v": 1,
            "root": self.root.to_string_lossy(),
            "allow": self.policy.guard.allow,
            "protected": protected,
            "work_prefix": self.work_root().to_string_lossy(),
            "deny_commands": [
                {"words": ["bf", "human-turn"], "reason": "Only the harness hook may record a human turn; an agent that records one could approve its own gate."},
                {"words": ["git", "push"], "reason": "Nothing is pushed until the human decides; no engine command touches the network."},
                {"words": ["git", "update-ref"], "reason": "Branch pointers are moved by the engine only."},
                {"words": ["git", "merge"], "reason": "Merging onto a checkpoint branch or the main branch is done by `bf unit land` and `bf checkpoint close`.", "outside_units_only": true}
            ],
            "command_tools": self.policy.guard.command_tools,
            "input_tools": self.policy.guard.input_tools,
            "absent": match state.as_ref() {
                Some(s) => json!({"on": crate::absent::is_on(s), "returning": s.absent.returning.keys().collect::<Vec<_>>(), "deny_tools": self.policy.absent.deny_tools}),
                None => json!({"on": false, "returning": Vec::<String>::new(), "deny_tools": self.policy.absent.deny_tools}),
            },
            "transcript_root": self.transcript_root(),
            "gen": gen,
            "state_dir": self.state_dir().to_string_lossy(),
            "worktrees": worktrees,
            "main_branch": self.repos.first().map(|r| r.branch.clone()).unwrap_or_else(|| self.config.main_branch.clone()),
            "workspace": self.workspace,
            "repos": self.repos.iter().map(|r| json!({"name": r.name, "path": r.path.to_string_lossy(), "branch": r.branch})).collect::<Vec<_>>(),
            "branch_prefix": self.config.branch_prefix,
        });
        // Sign the table with the key, so a table planted or emptied by hand does not pass.
        let mut table = table;
        if let Some(key) = self.read_key() {
            let sig =
                util::hmac_sha256_hex(key.as_bytes(), serde_json::to_string(&table)?.as_bytes());
            table["sig"] = json!(sig);
        }
        util::atomic_write(
            &self.guard_path(),
            serde_json::to_string_pretty(&table)?.as_bytes(),
        )?;
        util::atomic_write(&gen_path, gen.to_string().as_bytes())?;
        Ok(())
    }
}
