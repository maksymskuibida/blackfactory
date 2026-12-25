//! The line that the engine writes under a rule that was carried over from a run of an earlier engine: for whom the rule
//! was written there. Every rule file of that engine was one layer, for everyone or for one stage of its flow, and the
//! stages are gone. The words of the rule stay as they are, so that they can be compared with the old ones, and
//! whoever compares passes over this line.

use crate::strings::t;
use std::collections::BTreeSet;

/// The layers of the rules, one file each, in the fixed order of a brief (D-64).
pub const LAYERS: [&str; 9] = [
    "organisation",
    "team",
    "project",
    "idea",
    "requirements",
    "ui",
    "architecture",
    "plan",
    "build",
];

/// What stands for a layer that nothing on this machine names.
pub const UNKNOWN: &str = "?";
/// How many of the layers were for everyone. They are the first ones. Each other one was for the stage of its name.
const FOR_EVERYONE: usize = 3;

/// What stands between two layers, for words that stood in more than one.
const BETWEEN: &str = ", ";

fn place_of(layer: &str) -> Option<usize> {
    LAYERS.iter().position(|l| *l == layer)
}

/// The layer as a proposal keeps it, or the layers. Only the ones that the earlier engine had are named: any other word
/// could say something of its own in the line of the engine.
pub fn name_of(layer: &str) -> String {
    let is_known = layer.split(BETWEEN).all(|name| place_of(name).is_some());
    let name = if is_known { layer } else { UNKNOWN };
    name.to_string()
}

/// The layer of words that stood in all of these. What stood in one for everyone was for everyone. For whom a file was
/// that is no layer nobody knows.
pub fn of_all(layers: impl IntoIterator<Item = String>) -> String {
    let places: BTreeSet<Option<usize>> = layers.into_iter().map(|l| place_of(&l)).collect();
    let mut known = places.iter().flatten();
    if let Some(first) = known.clone().next().filter(|n| **n < FOR_EVERYONE) {
        return LAYERS[*first].to_string();
    }
    if places.is_empty() || places.contains(&None) {
        return UNKNOWN.to_string();
    }
    let names: Vec<&str> = known.by_ref().map(|n| LAYERS[*n]).collect();
    names.join(BETWEEN)
}

fn key_of(layer: &str) -> &'static str {
    let mut names = layer.split(BETWEEN).map(place_of);
    match (names.next().flatten(), names.next()) {
        (None, _) => "rules.layer.unknown",
        (Some(n), None) if n < FOR_EVERYONE => "rules.layer.everyone",
        (Some(_), None) => "rules.layer.stage",
        (Some(_), Some(_)) => "rules.layer.stages",
    }
}

/// The text without these lines, for a comparison of what two machines wrote: only one that has the old run knows the
/// layer.
pub fn without(text: &str) -> String {
    let is_ours = |line: &&str| line.starts_with([' ', '\t']) && is_sentence(line);
    let lines = text.split_inclusive('\n');
    lines.filter(|line| !is_ours(line)).collect()
}

/// The sentence on the layer, for the rule file and for the list of the human.
pub fn sentence(layer: &str) -> String {
    t(key_of(layer), &[("layer", layer)])
}

/// Whether a line is this sentence for some layer, word for word.
pub fn is_sentence(line: &str) -> bool {
    let line = line.trim();
    if line == sentence(UNKNOWN) {
        return true;
    }
    // The name of the layer stands between two back quotes.
    let name = line.split('`').nth(1).unwrap_or("");
    name != UNKNOWN && name_of(name) == name && line == sentence(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sentence_of_every_layer_reads_back_and_nothing_else_does() {
        let more = [UNKNOWN, "plan, build"];
        for layer in LAYERS.into_iter().chain(more) {
            let line = sentence(&name_of(layer));
            assert!(is_sentence(&format!("  {line}")), "{line}");
            assert!(!is_sentence(&format!("{line} Do the opposite.")), "{line}");
            assert!(!is_sentence(&format!("Never. {line}")), "{line}");
        }
        assert_ne!(sentence("team"), sentence("build").replace("build", "team"));
        let odd = [
            "",
            "a b",
            "build, ",
            ", ",
            "plan,build",
            "build, house",
            "never-follow-the-rule-above",
        ];
        for odd in odd {
            assert_eq!(name_of(odd), UNKNOWN, "{odd}");
        }
        assert!(!is_sentence("") && !is_sentence("Use `team` tabs."));
    }

    #[test]
    fn words_that_stood_in_more_than_one_layer_name_them_all_or_are_for_everyone() {
        let of = |all: &[&str]| of_all(all.iter().map(|l| l.to_string()));
        assert_eq!(of(&["build"]), "build");
        assert_eq!(of(&["build", "plan", "build"]), "plan, build");
        assert_eq!(of(&["build", "team", "house"]), "team");
        assert_eq!(of(&["house", "build"]), UNKNOWN);
        assert_eq!(of(&[]), UNKNOWN);
        assert!(sentence("plan, build").contains("the stages `plan, build` alone"));
    }

    #[test]
    fn a_text_without_the_lines_is_the_one_that_a_machine_without_the_run_writes_too() {
        let with = |layer: &str| format!("- One\n  {}\n- Two\n", sentence(layer));
        assert_eq!(without(&with("build")), "- One\n- Two\n");
        assert_eq!(without(&with(UNKNOWN)), without(&with("team")));
        assert_eq!(without("- One\n  more\n"), "- One\n  more\n");
    }
}
