//! What one repository holds of the factory's own files: the paths of `project::own_files` with the rule files that the
//! policy names and the files that the installer lists.

use super::Factory;
pub use crate::project::own_files::{
    factory_kind, inside, is_rule, listed, rules_line, space_of, space_of_rules, space_rules,
    spelled, Kind, INSTALL_LIST, RULE_ROOTS, SPACE_RULES,
};
use crate::project::own_files::{taken_out, LOCAL_SETTINGS};
use crate::refusal::R;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

/// The factory's own files of one repository. Every path is below the repository's top, with `/`.
pub struct Own {
    /// `<prefix>factory`.
    factory: String,
    /// The rule files and rule folders outside `factory/`.
    rules: Vec<String>,
    /// The installer's list and the files it names.
    installed: BTreeSet<String>,
}

impl Own {
    /// Read the list: the rule paths from the policy, the installed files from the installer's list on
    /// disk and in the last commit, so that a file a newer installer retired is carried as removed.
    pub fn read(f: &Factory) -> R<Own> {
        let rel = |path: &Path| -> String {
            let below = path.strip_prefix(&f.p.root).unwrap_or(path);
            format!("{}{}", f.prefix, below.to_string_lossy())
        };
        let factory = rel(&f.p.factory());
        // The accepted text of the policy is asked for its head line, not the file as it is now.
        let q = crate::rulefiles::quick::fresh(f.p).unwrap_or_default();
        let policy = q.policy().or(crate::rulefiles::watch::advice_now(f.p));
        let rules = crate::rulefiles::watch::roots_in(&f.top, policy.as_deref());
        let claude = format!("{}.claude", f.prefix);
        let list = format!("{claude}/{INSTALL_LIST}");
        let on_disk = fs::read_to_string(f.top.join(&list)).ok();
        let committed = f.blob("HEAD", &list)?;
        let mut installed = BTreeSet::new();
        if on_disk.is_some() || committed.is_some() {
            installed.insert(list);
            let gone = on_disk.as_deref().map(taken_out).unwrap_or_default();
            for text in [on_disk, committed].into_iter().flatten() {
                installed.extend(listed(&text).iter().map(|p| format!("{claude}/{p}")));
            }
            // Of a file the installer took out only the removal is carried: one that stands there again is
            // the person's own.
            for path in gone.iter().map(|p| format!("{claude}/{p}")) {
                if f.top.join(&path).symlink_metadata().is_ok() {
                    installed.remove(&path);
                }
            }
        }
        Ok(Own {
            factory,
            rules,
            installed,
        })
    }

    /// What the file at `path` is, or `None` when it is not one of the factory's own. The human's local
    /// settings never are, whatever names the folder they lie in.
    pub fn kind(&self, path: &str) -> Option<Kind> {
        if path.rsplit('/').next() == Some(LOCAL_SETTINGS) {
            return None;
        }
        let under = |dir: &str| path.strip_prefix(dir).and_then(|r| r.strip_prefix('/'));
        if let Some(rest) = under(&self.factory) {
            return factory_kind(rest);
        }
        if is_rule(&self.factory, &self.rules, path) {
            return Some(Kind::Rules);
        }
        self.installed.contains(path).then_some(Kind::Instructions)
    }

    /// The paths to give git to look at. What lies under them and is not the factory's own is left out by
    /// [`Own::kind`].
    pub fn roots(&self) -> Vec<String> {
        let mut out = vec![self.factory.clone()];
        out.extend(self.rules.iter().cloned());
        out.extend(self.installed.iter().cloned());
        out.sort();
        out.dedup();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_humans_local_settings_are_never_carried() {
        let own = Own {
            factory: "factory".to_string(),
            rules: vec![".claude".to_string()],
            installed: BTreeSet::from([".claude/settings.local.json".to_string()]),
        };
        assert_eq!(own.kind(".claude/settings.json"), Some(Kind::Rules));
        assert_eq!(own.kind(".claude/settings.local.json"), None);
    }
}
