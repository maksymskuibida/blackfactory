//! Jobs and hand-backs: a job is a text Claude writes by hand for another session, in `jobs/<name>` of
//! the intent's folder, and its hand-back is `handbacks/<name>` beside it. The shape is free. The engine
//! reads the head lines when they are there and requires none.

pub use crate::base::names::is_name;
use crate::refusal::{err, R};
use crate::store::Project;
use crate::strings::t;
use std::fs;
use std::path::{Path, PathBuf};

/// What the head lines of a job or a hand-back say.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Head {
    /// The role or session the job is for.
    pub for_who: Option<String>,
    pub repositories: Option<String>,
    pub records: Option<String>,
    pub branch: Option<String>,
    pub state: Option<String>,
    /// When it was handed back, as `bf job handback` writes it.
    pub at: Option<String>,
    /// What the finished work waits for, in the writer's words: a reader, a check, a ruling, the human.
    pub waits: Option<String>,
}

/// The keys of the head lines.
const KEYS: [&str; 8] = [
    "for",
    "repositories",
    "records",
    "branch",
    "state",
    "at",
    "waits",
    ANSWERS,
];

/// The head line of a hand-back with the version of the job that it answers, as `bf job handback` writes it.
pub const ANSWERS: &str = "answers";

/// The key of a head line, when the line is one.
fn head_key(line: &str) -> Option<String> {
    let key = line.split_once(':')?.0.trim().to_ascii_lowercase();
    KEYS.contains(&key.as_str()).then_some(key)
}

/// Whether the head ends before this line: at the first section or item.
fn ends_head(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("## ") || line.starts_with("- ")
}

/// The head lines: `key: value` lines before the first section or item.
pub fn head(text: &str) -> Head {
    let mut h = Head::default();
    for line in text.lines() {
        let line = line.trim();
        if ends_head(line) {
            break;
        }
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        let slot = match key.trim().to_ascii_lowercase().as_str() {
            "for" => &mut h.for_who,
            "repositories" => &mut h.repositories,
            "records" => &mut h.records,
            "branch" => &mut h.branch,
            "state" => &mut h.state,
            "at" => &mut h.at,
            "waits" => &mut h.waits,
            _ => continue,
        };
        slot.get_or_insert_with(|| value.to_string());
    }
    h
}

/// The title of a text: its first line, when that is one.
pub fn title(text: &str) -> Option<&str> {
    let first = text.lines().find(|l| !l.trim().is_empty())?;
    Some(first.strip_prefix("# ")?.trim()).filter(|t| !t.is_empty())
}

/// The lines of a text as they stand, and the end that a new line gets: the same as the first line has.
fn raw_lines(text: &str) -> (Vec<String>, &'static str) {
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let end = if lines.first().is_some_and(|l| l.ends_with('\r')) {
        "\r"
    } else {
        ""
    };
    (lines, end)
}

fn joined(lines: &[String]) -> String {
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

/// The text with a head line set. The line that is there is replaced; else the new one stands after the last head
/// line, or first in the text (below a title). Every other line stays as it is.
pub fn with_head(text: &str, key: &str, value: &str) -> String {
    let (mut lines, cr) = raw_lines(text);
    let new = format!("{key}: {value}{cr}");
    let end = lines
        .iter()
        .position(|l| ends_head(l))
        .unwrap_or(lines.len());
    let heads = |lines: &[String]| -> Vec<(usize, String)> {
        let of = lines[..end].iter().enumerate();
        of.filter_map(|(i, l)| Some((i, head_key(l)?))).collect()
    };
    let found = heads(&lines);
    if let Some((i, _)) = found.iter().find(|(_, k)| k == key) {
        lines[*i] = new;
    } else if let Some((i, _)) = found.last() {
        lines.insert(i + 1, new);
    } else {
        let at = usize::from(lines.first().is_some_and(|l| l.starts_with("# ")));
        if lines.get(at).is_some_and(|l| !l.trim().is_empty()) {
            lines.insert(at, cr.to_string());
        }
        lines.insert(at, new);
    }
    joined(&lines)
}

/// Where a section stands: the line of its heading, and the line after its last.
fn place_of(lines: &[String], heading: &str) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.trim_end() == heading)?;
    let rest = lines[start + 1..].iter().position(|l| l.starts_with("## "));
    Some((start, rest.map_or(lines.len(), |n| start + 1 + n)))
}

/// The lines of a section, without its heading.
pub fn section(text: &str, heading: &str) -> Vec<String> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    match place_of(&lines, heading) {
        Some((start, end)) => lines[start + 1..end].to_vec(),
        None => Vec::new(),
    }
}

/// The text with `new` as the engine's lines of a section. `ours` knows the lines the engine wrote before: they
/// are replaced, and every other line stays. With nothing to write no section is made.
pub fn with_section(
    text: &str,
    heading: &str,
    new: &[String],
    ours: &dyn Fn(&str) -> bool,
) -> String {
    let (mut lines, cr) = raw_lines(text);
    let new: Vec<String> = new.iter().map(|l| format!("{l}{cr}")).collect();
    let blank = cr.to_string();
    let Some((start, end)) = place_of(&lines, heading) else {
        if new.is_empty() {
            return text.to_string();
        }
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(blank.clone());
        }
        lines.extend([format!("{heading}{cr}"), blank]);
        lines.extend(new.iter().cloned());
        return joined(&lines);
    };
    let old = &lines[start + 1..end];
    let at = old.iter().position(|l| ours(l));
    let kept = |l: &[String]| -> Vec<String> { l.iter().filter(|l| !ours(l)).cloned().collect() };
    let mut inside;
    match at {
        // Where the engine's lines stood before.
        Some(at) => {
            inside = kept(&old[..at]);
            inside.extend(new.iter().cloned());
            inside.extend(kept(&old[at..]));
        }
        None => {
            inside = if new.is_empty() {
                Vec::new()
            } else {
                vec![blank.clone()]
            };
            inside.extend(new.iter().cloned());
            if !new.is_empty()
                && old.first().is_none_or(|l| !l.trim().is_empty())
                && end < lines.len()
            {
                inside.push(blank);
            }
            inside.extend(old.iter().cloned());
        }
    }
    lines.splice(start + 1..end, inside);
    joined(&lines)
}

/// Whether a text says anything but head lines, headings and the lines that `ours` knows as the engine's.
pub fn has_words(text: &str, ours: &dyn Fn(&str) -> bool) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    let head = lines.iter().position(|l| ends_head(l));
    let head = head.unwrap_or(lines.len());
    lines.iter().enumerate().any(|(i, l)| {
        let is_head = i < head && head_key(l).is_some();
        !(l.trim().is_empty() || l.starts_with('#') || is_head || ours(l))
    })
}

/// A job is open unless its head says it is closed.
pub fn is_open(h: &Head) -> bool {
    !h.state
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("closed"))
}

/// One job of the list.
#[derive(Clone, Debug)]
pub struct Job {
    pub name: String,
    pub head: Head,
    /// The head of its hand-back, when there is one.
    pub handback: Option<Head>,
}

/// The files of the jobs folder: those that are jobs by name, and the other names.
fn names(dir: &Path) -> (Vec<String>, Vec<String>) {
    let (mut jobs, mut others) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with('~') || !entry.path().is_file() {
            continue;
        }
        if is_name(&name) {
            jobs.push(name);
        } else {
            others.push(name);
        }
    }
    jobs.sort();
    others.sort();
    (jobs, others)
}

/// The files of the states folder of the intent in hand, by name.
pub fn states(p: &Project) -> Vec<String> {
    let (mut named, others) = names(&p.layout.states_dir());
    named.extend(others);
    named
}

/// Every job of the intent in hand, and the files of the jobs folder whose name is no job's name.
pub fn list(p: &Project) -> (Vec<Job>, Vec<String>) {
    let dir = p.layout.jobs_dir();
    let back = p.layout.handbacks_dir();
    let (found, others) = names(&dir);
    let jobs = found
        .into_iter()
        .map(|name| {
            let text = fs::read_to_string(dir.join(&name)).unwrap_or_default();
            let handback = fs::read_to_string(back.join(&name)).ok().map(|t| head(&t));
            Job {
                head: head(&text),
                handback,
                name,
            }
        })
        .collect();
    (jobs, others)
}

/// The files of the hand-backs folder that belong to no job: those whose name is no job's name, and those with no
/// job of that name.
pub fn stray_handbacks(p: &Project) -> (Vec<String>, Vec<String>) {
    let dir = p.layout.jobs_dir();
    let (found, others) = names(&p.layout.handbacks_dir());
    let alone = found
        .into_iter()
        .filter(|name| !dir.join(name).is_file())
        .collect();
    (others, alone)
}

/// The jobs that have a hand-back and are still open.
pub fn waiting(p: &Project) -> Vec<String> {
    list(p)
        .0
        .into_iter()
        .filter(|j| j.handback.is_some() && is_open(&j.head))
        .map(|j| j.name)
        .collect()
}

/// The text of the job named `name`.
pub fn read(p: &Project, name: &str) -> R<String> {
    if !is_name(name) {
        return Err(err(t("jobs.name.bad", &[("name", name)])));
    }
    let path = p.layout.jobs_dir().join(name);
    fs::read_to_string(&path).map_err(|_| {
        err(t(
            "jobs.name.unknown",
            &[("name", name), ("path", &path.display().to_string())],
        ))
    })
}

/// A record a job names: its name, and its file when it is on this machine. A name is the path below the
/// records folder, with or without `.md`, or the name of a record file in a folder below it.
pub fn records_named(dir: &Path, head: &Head) -> Vec<(String, Option<PathBuf>)> {
    let Some(named) = &head.records else {
        return Vec::new();
    };
    named
        .split([',', ' ', '\t'])
        .filter(|n| !n.is_empty())
        .map(|name| (name.to_string(), record_file(dir, name)))
        .collect()
}

fn record_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let rel = Path::new(name);
    let inside = rel
        .components()
        .all(|c| matches!(c, std::path::Component::Normal(_)));
    if !inside {
        return None;
    }
    let md = format!("{name}.md");
    if let Some(found) = [name, md.as_str()]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file())
    {
        return Some(found);
    }
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if entry.file_name().to_string_lossy() == md.as_str() {
                return Some(path);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_lower_case_and_starts_with_a_letter_or_digit() {
        for good in ["a", "1", "fix-the.door_2", "notes.md"] {
            assert!(is_name(good), "{good}");
        }
        for bad in ["", "-a", ".a", "A", "a b", "a/b", "../x"] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_head_line_is_set_and_every_other_line_stays() {
        assert_eq!(with_head("", "at", "T"), "at: T\n");
        assert_eq!(
            with_head("# Done\n\nIt works.\n", "at", "T"),
            "# Done\nat: T\n\nIt works.\n"
        );
        assert_eq!(with_head("It works.\n", "at", "T"), "at: T\n\nIt works.\n");
        let once = with_head("# A\nbranch: b\nNote: x\n\n## Do\nat: y\n", "at", "T");
        assert_eq!(once, "# A\nbranch: b\nat: T\nNote: x\n\n## Do\nat: y\n");
        assert_eq!(with_head(&once, "at", "U"), once.replace("at: T", "at: U"));
        assert_eq!(head(&once).at.as_deref(), Some("T"));
    }

    #[test]
    fn a_section_keeps_what_the_engine_did_not_write() {
        let ours = |l: &str| l.starts_with("- E");
        let set = |text: &str, new: &[&str]| {
            let new: Vec<String> = new.iter().map(|l| l.to_string()).collect();
            with_section(text, "## Duties", &new, &ours)
        };
        assert_eq!(set("a\n", &[]), "a\n");
        let one = set("a\n\n## Next\nb\n", &["- E1", "- E2"]);
        assert_eq!(one, "a\n\n## Next\nb\n\n## Duties\n\n- E1\n- E2\n");
        assert_eq!(
            set(&one, &["- E3"]),
            "a\n\n## Next\nb\n\n## Duties\n\n- E3\n"
        );
        let mixed = "## Duties\n\nmine\n- E1\nalso mine\n\n## Next\nb\n";
        assert_eq!(set(mixed, &["- E9"]), mixed.replace("E1", "E9"));
        assert_eq!(
            section(mixed, "## Duties"),
            ["", "mine", "- E1", "also mine", ""]
        );
        let windows = mixed.replace('\n', "\r\n");
        assert_eq!(set(&windows, &["- E9"]), windows.replace("E1", "E9"));
        let head = with_head(&with_head(&windows, "at", "T"), "state", "done");
        assert!(
            head.starts_with("at: T\r\nstate: done\r\n\r\n## Duties\r\n"),
            "{head:?}"
        );
        let bare = "## Duties\nmine\n## Next\n";
        assert_eq!(set(bare, &["- E1"]), "## Duties\n\n- E1\n\nmine\n## Next\n");
    }

    #[test]
    fn head_lines_stand_before_the_first_section_or_item() {
        let h = head("# A job\nfor: reviewer\nState: Closed\nbranch:\n\n## Do\nrecords: a\n");
        assert_eq!(h.for_who.as_deref(), Some("reviewer"));
        assert!(!is_open(&h));
        assert_eq!(h.branch, None);
        assert_eq!(h.records, None);
        assert!(is_open(&head("free text\n- an item\nstate: closed\n")));
    }
}
