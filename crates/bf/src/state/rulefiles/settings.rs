//! The settings of a settings file as `section.name`, and which of them a change touched.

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
pub(crate) fn settings_changed_between(old: &str, new: &str) -> Vec<String> {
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
