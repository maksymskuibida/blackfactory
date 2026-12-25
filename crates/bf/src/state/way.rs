//! The way of building: the section of the policy that says how work gets built and lands here. The text is
//! free. The engine reads one line of it, `trunk: <branch>`, and no other code looks for the heading.

use crate::store::{layout, Project};
use crate::strings::t;
use std::fs;

/// The policy's text in two parts: everything but the section, and the section with its heading. The section
/// ends at the next line that starts with `## `. An empty section is none, and its heading is in neither part.
pub fn split(text: &str) -> (String, Option<String>) {
    let heading = t("around.way.heading", &[]);
    let lines: Vec<&str> = text.lines().collect();
    let Some(start) = lines.iter().position(|l| l.trim_end() == heading) else {
        return (text.to_string(), None);
    };
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.starts_with("## "))
        .map_or(lines.len(), |n| start + 1 + n);
    let section = lines[start..end].join("\n").trim_end().to_string();
    let rest = [&lines[..start], &lines[end..]].concat().join("\n");
    (rest, (section != heading).then_some(section))
}

/// The section with its heading, or `None` when it is empty.
pub fn section(p: &Project) -> Option<String> {
    let text = fs::read_to_string(layout::advice_file(&p.root)).ok()?;
    split(&text).1
}

/// The branch that the section names as the trunk, in a line `trunk: <branch>`. A list mark before it and
/// quotes around the name are no part of it.
pub fn trunk(section: &str) -> Option<String> {
    section.lines().find_map(|l| {
        let l = l.trim().trim_start_matches(['-', '*', ' ']);
        let (key, value) = l.split_once(':')?;
        if !key.eq_ignore_ascii_case("trunk") {
            return None;
        }
        let name = value.split_whitespace().next()?;
        let quotes = ['`', '"', '\''];
        let name = name
            .trim_start_matches(quotes)
            .trim_end_matches(|c| quotes.contains(&c) || ".,;".contains(c));
        (!name.is_empty() && !name.starts_with('-')).then(|| name.to_string())
    })
}

/// Whether an open intent has no way of building written down.
pub fn missing(p: &Project) -> Option<bool> {
    Some(p.layout.has_intent() && section(p).is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_section_ends_at_the_next_heading_or_at_the_end() {
        let (rest, way) =
            split("a\n\n## The way of building\n\nOne.\n### Sub\nTwo.\n\n## Next\nb\n");
        assert_eq!(rest, "a\n\n## Next\nb");
        assert_eq!(
            way.as_deref(),
            Some("## The way of building\n\nOne.\n### Sub\nTwo.")
        );
        let (rest, way) = split("## The way of building \r\nOne.\r\n");
        assert_eq!(rest, "");
        assert!(way.unwrap().ends_with("One."));
    }

    #[test]
    fn a_missing_heading_and_blank_lines_are_an_empty_section() {
        assert_eq!(split("a\nb\n"), ("a\nb\n".to_string(), None));
        assert_eq!(split("## The way of building\n \n\n").1, None);
        assert_eq!(split("## The way of building\n\n## Next\n").1, None);
        assert_eq!(split("## The way of building it\nOne.\n").1, None);
    }

    #[test]
    fn the_trunk_is_read_from_its_own_line() {
        assert_eq!(trunk("x\ntrunk: dev\n").as_deref(), Some("dev"));
        assert_eq!(trunk("- Trunk: `a/b`.").as_deref(), Some("a/b"));
        for none in ["", "The trunk: dev", "trunk:", "trunk: -x"] {
            assert_eq!(trunk(none), None, "{none}");
        }
    }
}
