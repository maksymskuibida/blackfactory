//! What a hand-back lacks when nobody wrote its text. `bf job handback` writes the time, the state and the lines of the
//! duties. The rest is the worker's, and one line says so with what the job asks for. It judges no text: any words of
//! the worker's own are enough, and nothing is refused.

use super::duties;
use crate::jobs;
use crate::store::Project;
use crate::strings::t;
use std::fs;

/// The most letters that are taken over from the job.
const MOST: usize = 240;

/// How a heading or a line of a job names the hand-back, with a hyphen for a blank.
const NAMES: [&str; 3] = ["report", "hand-back", "handback"];

/// The line for a hand-back that holds only what the engine wrote.
pub fn still_to_write(p: &Project, job: &str) -> Option<String> {
    let text = fs::read_to_string(p.layout.handbacks_dir().join(job)).ok()?;
    if jobs::has_words(&text, &duties::is_line) {
        return None;
    }
    let asked = jobs::read(p, job).ok().and_then(|text| asked_for(&text));
    Some(match asked {
        Some(parts) => t("jobs.back.to_write.asked", &[("parts", &parts)]),
        None => t("jobs.back.to_write", &[]),
    })
}

fn plain(words: &str) -> String {
    words.to_lowercase().replace(' ', "-")
}

fn is_heading(line: &str) -> bool {
    line.starts_with("##")
}

/// The words of a list item, without its mark.
fn item(line: &str) -> Option<&str> {
    let bullet = ["- ", "* "].iter().find_map(|mark| line.strip_prefix(mark));
    let numbered = || {
        let (n, rest) = line.split_once(". ")?;
        let is_number = !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
        is_number.then_some(rest)
    };
    bullet.or_else(numbered).map(str::trim)
}

/// What a job says belongs into its hand-back: the section that is named for it, or else a line such as
/// `Hand back: the commit and the outputs`.
fn asked_for(job: &str) -> Option<String> {
    let lines: Vec<&str> = job.lines().map(str::trim).collect();
    let is_named = |line: &str| {
        let line = plain(line);
        NAMES.iter().any(|name| line.contains(name))
    };
    let of_section = || {
        let at = lines.iter().position(|l| is_heading(l) && is_named(l))?;
        let inside = lines[at + 1..].iter().take_while(|l| !is_heading(l));
        let inside: Vec<&str> = inside.copied().filter(|l| !l.is_empty()).collect();
        let items: Vec<&str> = inside.iter().filter_map(|l| item(l)).collect();
        Some(match items.is_empty() {
            true => inside.join(" "),
            false => items.join("; "),
        })
    };
    let of_line = || {
        lines.iter().find_map(|line| {
            let (name, rest) = item(line).unwrap_or(line).split_once(':')?;
            let name = plain(name.trim());
            NAMES.contains(&name.as_str()).then(|| rest.to_string())
        })
    };
    let found = of_section().filter(|s| !s.is_empty()).or_else(of_line)?;
    let found = found.trim().trim_end_matches('.');
    let short: String = found.chars().take(MOST).collect();
    match short.is_empty() {
        true => None,
        false if short.len() < found.len() => Some([short.trim_end(), "..."].concat()),
        false => Some(short),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_job_asks_for_is_its_section_or_its_line() {
        let of = |job: &str| asked_for(job);
        assert_eq!(of("# A report on doors\nFix it.\n"), None);
        assert_eq!(
            of("# A\n\n## The hand-back\n\nSay:\n- the commit\n2. the outputs\n\n## Next\n- no\n")
                .as_deref(),
            Some("the commit; the outputs")
        );
        assert_eq!(
            of("## The report\n\nThe outcome first,\nthen the commit.\n").as_deref(),
            Some("The outcome first, then the commit")
        );
        assert_eq!(
            of("Fix it.\n- Hand back: the commit.\n").as_deref(),
            Some("the commit")
        );
        assert_eq!(of("## Report\n\n## Next\nx\n"), None);
        let long = of(&format!("Report: {}", "é".repeat(400))).unwrap();
        assert_eq!(long.chars().count(), MOST + 3);
    }
}
