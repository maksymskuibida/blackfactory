//! The rule files and their accepted text: the policy files, the rule file of each space, the instruction file of the
//! factory's repository, its rules folder and the paths that the policy's head line `rules:` adds.
//!
//! The accepted text of a file is that of the newest line `rulefile.accepted` for its path. Any difference
//! between a file and its accepted text is a change, whoever made it. A change that happened during a turn and that
//! no verdict covers goes back at the end of the turn and waits as a proposal. The engine holds no edit and
//! refuses no command because of a rule file: only the end of a turn and the sync act.
//!
//! - [`watch`] says which files are watched and what they hold.
//! - [`quick`] is the copy of what the log says, so that a hook reads no log.
//! - [`turn`] acts at the start and at the end of a turn.
//! - [`propose`] writes a change down and puts the text back that stood there.
//! - [`rule`] is `bf rule propose`: a proposal that no edit of the file made.
//! - [`list`] puts what waits on the list for the human, and does what their word says of it.
//! - [`layer`] is the line under a rule that comes from a run of an earlier engine.
//! - [`ask`] is the judge's part: `bf verdict ask --rule` and its answer.
//! - [`carry`] is the sync's part.
//! - [`stands`] says whether the text of a rule stands in a file.
//! - [`told`] tells a running session that the rules changed.

pub mod ask;
pub mod carry;
pub mod layer;
pub mod list;
pub mod plain_answer;
pub mod propose;
pub mod quick;
pub mod rule;
pub mod stands;
pub mod told;
pub mod turn;
pub mod watch;

use crate::events;
use crate::refusal::R;
use crate::store::{layout, Project};
use crate::util;
use serde_json::{json, Value};
use std::fs;

/// The hash of a text of a rule file, and nothing for no file.
pub fn sha_of(text: Option<&str>) -> String {
    text.map(|t| util::sha256_hex(t.as_bytes()))
        .unwrap_or_default()
}

/// The payload of a line `rulefile.accepted`.
pub(crate) fn accepted_line(path: &str, text: Option<&str>, from: &str) -> Value {
    let mut v = json!({"path": path, "from": from});
    if let Some(t) = text {
        v["text"] = json!(t);
        v["sha256"] = json!(sha_of(text));
    }
    v
}

/// Accept a rule file that a command of the engine wrote itself, from accepted texts. Without this the end of the
/// turn would take it for a change.
pub fn accept_own(p: &Project, file: &std::path::Path) -> R<()> {
    let q = quick::fresh(p)?;
    let (Ok(text), Ok(below)) = (fs::read_to_string(file), file.strip_prefix(&p.root)) else {
        return Ok(());
    };
    if !q.begun() {
        return Ok(());
    }
    let path = format!("{}{}", q.prefix, below.to_string_lossy());
    let line = accepted_line(&path, Some(&text), "engine");
    events::append_many_at(
        p,
        events::Place::Workspace,
        vec![(events::RULEFILE_ACCEPTED.to_string(), line)],
    )?;
    quick::fresh(p)?;
    Ok(())
}

/// The settings file at `file` (`policy.toml` of the workspace or of a space) as the engine reads it: its
/// accepted text, or `Some(None)` for a file that is not accepted. A link that leads on to another link is
/// not watched, so it is not read either. `None` before the first sight, and for a file that was accepted by its hash:
/// it is then read as it is.
pub fn settings_text(p: &Project, file: &std::path::Path) -> Option<Option<String>> {
    let q = quick::read(&p.state_dir())?;
    let below = file.strip_prefix(&p.root).ok()?.to_string_lossy();
    let text = q.accepted(&format!("{}{below}", q.prefix));
    if !q.begun() || watch::is_raw(text.as_deref()) {
        return None;
    }
    Some(text.filter(|t| !watch::stands_for_other(Some(t))))
}

/// The settings of the settings file at `file`, as `section.name`, whose own lines a change on the human's words
/// touched. A first sight takes a file as it stands, and an asked change of one line says nothing of the others.
pub fn asked_settings(p: &Project, file: &std::path::Path) -> std::collections::BTreeSet<String> {
    let asked = || {
        let q = quick::read(&p.state_dir())?;
        let below = file.strip_prefix(&p.root).ok()?.to_string_lossy();
        let held = q.files.get(&format!("{}{below}", q.prefix))?;
        Some(held.asked.clone())
    };
    asked().unwrap_or_default()
}

/// The settings of a text in TOML as `section.name`, or `None` when it does not read.
fn settings_in(text: &str) -> Option<std::collections::BTreeMap<String, toml::Value>> {
    let mut out = std::collections::BTreeMap::new();
    for (section, of) in toml::from_str::<toml::Table>(text).ok()? {
        for (name, value) in of.as_table().cloned().unwrap_or_default() {
            out.insert(format!("{section}.{name}"), value);
        }
    }
    Some(out)
}

/// The one line that sets a setting by itself, its comment included. None when no line does, or more than one looks as
/// if it did, as a line inside a longer text can.
fn own_line<'a>(text: &'a str, setting: &str, value: &toml::Value) -> Option<&'a str> {
    let mut section = String::new();
    let mut found = Vec::new();
    for line in text.lines() {
        let Some((name, of)) = toml::from_str::<toml::Table>(line)
            .ok()
            .filter(|t| t.len() == 1)
            .and_then(|t| t.into_iter().next())
        else {
            continue;
        };
        if line.trim_start().starts_with('[') {
            section = name;
        } else if format!("{section}.{name}") == setting && of == *value {
            found.push(line);
        }
    }
    let [line] = found[..] else {
        return None;
    };
    // Without its own line the setting is gone. One inside a longer text takes nothing away.
    let without: Vec<&str> = text.lines().filter(|l| *l != line).collect();
    let rest = settings_in(&without.join("\n"))?;
    (!rest.contains_key(setting)).then_some(line)
}

/// The settings that a change touched: another value, or another comment on the setting's own line. Where the old text
/// did not read, nobody saw what the new one lets in, so nothing counts as touched.
fn settings_changed_between(old: &str, new: &str) -> Vec<String> {
    let Some(was) = settings_in(old) else {
        return Vec::new();
    };
    let touched = |name: &str, value: &toml::Value| {
        if was.get(name) != Some(value) {
            return true;
        }
        let lines = (own_line(old, name, value), own_line(new, name, value));
        matches!(lines, (Some(old), Some(new)) if old.trim() != new.trim())
    };
    settings_in(new)
        .unwrap_or_default()
        .into_iter()
        .filter(|(name, value)| touched(name, value))
        .map(|(name, _)| name)
        .collect()
}

/// The settings that a change touched, one a line, as they were and as they are. Both whole texts where one
/// does not read, or where the change touched only what stands between the settings.
pub(crate) fn settings_shown(old: &str, new: &str) -> (String, String) {
    let whole = (old.to_string(), new.to_string());
    let (Some(was), Some(now)) = (settings_in(old), settings_in(new)) else {
        return whole;
    };
    let mut names = settings_changed_between(old, new);
    names.extend(was.keys().filter(|n| !now.contains_key(*n)).cloned());
    if names.is_empty() {
        return whole;
    }
    let lines = |text: &str, of: &std::collections::BTreeMap<String, toml::Value>| {
        let line = |name: &String| {
            let Some(value) = of.get(name) else {
                return crate::strings::t("rulefiles.setting.none", &[("name", name)]);
            };
            // The setting's own line has its comment too.
            let own =
                own_line(text, name, value).map(|l| format!("[{}] {}", section(name), l.trim()));
            own.unwrap_or_else(|| format!("{name} = {value}"))
        };
        names.iter().map(line).collect::<Vec<_>>().join("\n")
    };
    (lines(old, &was), lines(new, &now))
}

fn section(setting: &str) -> &str {
    setting.split('.').next().unwrap_or(setting)
}

/// The advisor's text in force: the accepted text of `policy.md` with the section on the way of building as it
/// stands in the file now. The file as it is on a machine without the key, and where no text is accepted yet.
pub fn advice_text(p: &Project) -> Option<String> {
    let now = fs::read_to_string(layout::advice_file(&p.root)).ok();
    if crate::reader::is_reader(p) {
        return now;
    }
    let Some(q) = quick::read(&p.state_dir()) else {
        return now;
    };
    let path = watch::advice_path(&q.prefix);
    let Some(held) = q.files.get(&path) else {
        return now;
    };
    if watch::stands_for_other(held.text.as_deref())
        || watch::canon(&q.prefix, &path, now.clone()) == held.text
    {
        return now;
    }
    watch::render(&q.prefix, &path, held.text.as_deref(), now.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_touched_only_by_a_change_of_its_own_lines() {
        let old =
            "[exec]\nnetwork = true\nenv = [\n  \"A\",\n]\n\n# words\n[guard]\nallow = \"allow\"\n";
        let between = |new: &str| settings_changed_between(old, new);
        assert!(between(old).is_empty());
        assert!(between(&old.replace("# words", "# other words")).is_empty());
        assert_eq!(between(&old.replace("\"A\"", "\"B\"")), ["exec.env"]);
        assert_eq!(
            between(&old.replace("true", "true # wanted")),
            ["exec.network"]
        );
        assert_eq!(
            between(&format!("{old}input_tools = []\n")),
            ["guard.input_tools"]
        );
        assert_eq!(settings_changed_between("", old).len(), 3);
        // A name in quotes is a setting of its own, and not a part of the one above it.
        let quoted = format!("{old}\"input_tools\" = []\n");
        assert_eq!(between(&quoted), ["guard.input_tools"]);
        let more = quoted.replace("= []", "= [\"Say\"]");
        assert_eq!(
            settings_changed_between(&quoted, &more),
            ["guard.input_tools"]
        );
        // A line inside a longer text looks like the setting and is not it.
        let twice = format!("{old}note = \"\"\"\nallow = \"allow\"\n\"\"\"\n");
        let changed = twice.replacen("allow = \"allow\"\n\"", "allow = \"allow\" # x\n\"", 1);
        assert_eq!(settings_changed_between(&twice, &changed), ["guard.note"]);
        // The same for a setting that is written with its section in front.
        let dotted = "guard.allow = \"allow\"\n[guard.x]\ny = 1\n[z]\nnote = \"\"\"\n[guard]\nallow = \"allow\"\n\"\"\"\n";
        let changed = dotted.replace("\nallow = \"allow\"", "\nallow = \"allow\" # x");
        assert_eq!(settings_changed_between(dotted, &changed), ["z.note"]);
        // Mending a text that did not read lets nothing in.
        let broken = format!("{old}oops =\n");
        assert!(settings_changed_between(&broken, old).is_empty());
    }
}
