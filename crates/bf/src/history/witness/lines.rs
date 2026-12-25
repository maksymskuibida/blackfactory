//! The lines of a log against those of an older version of it.

use super::How;
use crate::events;
use crate::events::Place;
use crate::refusal::R;
use crate::store::Project;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;

/// A log as the disk holds it: the closed parts and the open one put together, and where each of them begins.
pub(super) struct Here {
    pub(super) text: Vec<u8>,
    starts: Vec<usize>,
}

impl Here {
    pub(super) fn read(p: &Project, place: Place) -> R<Here> {
        let (text, starts) = events::whole_text(p, place)?;
        Ok(Here::of(&text, &starts))
    }

    /// What stands after the last line break is no line yet: the engine reads up to there, and the next append takes
    /// the rest away. So a log that lost only its last byte lacks its last line.
    pub(super) fn of(text: &[u8], starts: &[usize]) -> Here {
        let whole = text.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let text = &text[..whole];
        let mut here = Here {
            text: Vec::new(),
            starts: Vec::new(),
        };
        let ends = starts.iter().skip(1).copied().chain([text.len()]);
        for (from, to) in starts.iter().zip(ends) {
            here.starts.push(here.text.len());
            here.text.extend(plain(&text[(*from).min(whole)..to]));
        }
        here
    }

    fn first_line(&self, at: usize) -> &[u8] {
        let rest = &self.text[at..];
        rest.split(|b| *b == b'\n').next().unwrap_or(rest)
    }

    /// How many lines of this version are not in the log.
    pub(super) fn lacks(&self, version: &str) -> usize {
        let ours: BTreeSet<&[u8]> = self.text.split(|b| *b == b'\n').collect();
        let theirs = version.split('\n').filter_map(|l| line_of(l.as_bytes()));
        theirs.filter(|l| !ours.contains(l)).count()
    }

    /// The part of the log that a version with this beginning is held to. An older version begins where the log
    /// began then, and that is where a closed part or the open one begins now.
    pub(super) fn beginning_at(&self, first: &[u8]) -> Option<&[u8]> {
        let at = self.starts.iter().find(|at| self.first_line(**at) == first);
        at.map(|at| &self.text[*at..])
    }
}

/// A line as it counts: without its end, which git may write in another way in each clone. A blank line is none.
pub(super) fn line_of(line: &[u8]) -> Option<&[u8]> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    (!line.trim_ascii().is_empty()).then_some(line)
}

/// Whether this is a last line that a killed process left half written. It is no line yet, as for the sync: the next
/// append takes it away.
fn is_torn(line: &[u8]) -> bool {
    !line.ends_with(b"\n")
        && line.starts_with(b"{")
        && serde_json::from_slice::<Value>(line.trim_ascii_end()).is_err()
}

/// A text with its lines as they count, each with one plain end.
pub(super) fn plain(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() + 1);
    for line in text.split(|b| *b == b'\n').filter_map(line_of) {
        out.extend_from_slice(line);
        out.push(b'\n');
    }
    out
}

/// Whether `version` is the beginning of `log`, line by line. The lines of both count as `line_of` says.
pub(super) fn begins(log: &[u8], version: &[u8]) -> bool {
    let whole = version
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |i| i + 1);
    let version = match is_torn(&version[whole..]) {
        true => &version[..whole],
        false => version,
    };
    plain(log).starts_with(&plain(version))
}

/// The same for a version that is read line by line, so that a long history costs no memory.
pub(super) fn begins_read(here: &Here, version: &mut dyn BufRead) -> std::io::Result<bool> {
    let mut rest: Option<&[u8]> = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if version.read_until(b'\n', &mut line)? == 0 || is_torn(&line) {
            return Ok(true);
        }
        let Some(line) = line_of(&line) else {
            continue;
        };
        let log = match rest {
            Some(rest) => rest,
            None => match here.beginning_at(line) {
                Some(log) => log,
                None => return Ok(false),
            },
        };
        let after = log.strip_prefix(line).and_then(|r| r.strip_prefix(b"\n"));
        let Some(after) = after else {
            return Ok(false);
        };
        rest = Some(after);
    }
}

/// What the human replaced when they took the log as it stood (`bf head accept`), as the sealed lines say: the last
/// seal of the log before, and the commits of the remote's state branch of then.
pub(super) fn replaced(lines: &[Value]) -> (Vec<String>, Vec<String>) {
    let lines = lines.iter().filter(|e| e["kind"] == "head.accept");
    let seals = lines.clone().filter_map(|e| e[events::REPLACED].as_str());
    let seals = seals.filter(|s| !s.is_empty()).map(str::to_string);
    (
        seals.collect(),
        lines.flat_map(events::commits_named).collect(),
    )
}

/// Whether `version` is a log that the human replaced: one of its own lines carries a replaced seal, and none says that
/// this seal was replaced. Each version from after that word names the seal too. `reads` gives the lines of a text, each
/// with whether its seal is good: a word that nobody sealed says nothing.
pub(super) fn was_replaced(
    version: &str,
    seals: &[String],
    reads: impl Fn(&str) -> Vec<(Value, bool)>,
) -> bool {
    // Most lines hold none of the seals, so few are read.
    let holds = |l: &&str| seals.iter().any(|s| l.contains(s.as_str()));
    let lines: Vec<&str> = version.lines().filter(holds).collect();
    let lines = reads(&lines.join("\n"));
    seals.iter().any(|s| {
        let is = |e: &Value, k: &str| e[k].as_str() == Some(s.as_str());
        let named = |e: &Value| e["kind"] == "head.accept" && is(e, events::REPLACED);
        lines.iter().any(|(e, _)| is(e, "h")) && !lines.iter().any(|(e, good)| *good && named(e))
    })
}

/// What a version that is no beginning of the log says of it.
pub(super) struct Against {
    /// How many of its lines are good and not in the log.
    pub(super) lacks: usize,
    /// Whether those that are in the log stand there in the same order, each once.
    pub(super) in_order: bool,
    /// Whether every line of it is good and stands on the one before, from the beginning of a log on.
    pub(super) whole: bool,
    /// Whether it names every line of the log.
    pub(super) holds_all: bool,
}

/// The seal that a line had before any join moved it. The caller knows that the line's own seal is good: that seal covers
/// what the line says here.
pub(super) fn first_seal(e: &Value) -> &str {
    e[events::FIRST_SEAL]
        .as_str()
        .or(e["h"].as_str())
        .unwrap_or("")
}

/// Both sides are lines with whether their seal is good. A bad line says nothing on either side.
pub(super) fn against(ours: &[(Value, bool)], version: &[(Value, bool)]) -> Against {
    let seal = |e: &Value| e["h"].as_str().unwrap_or("").to_string();
    let here: BTreeMap<&str, usize> = ours
        .iter()
        .enumerate()
        .filter(|(_, (_, good))| *good)
        .map(|(at, (e, _))| (first_seal(e), at))
        .collect();
    let (mut lacks, mut in_order, mut last) = (0, true, None);
    for (e, _) in version.iter().filter(|(_, good)| *good) {
        match here.get(first_seal(e)) {
            Some(at) => {
                in_order &= last.is_none_or(|last| at > last);
                last = Some(at);
            }
            None => lacks += 1,
        }
    }
    let theirs: BTreeSet<String> = version.iter().map(|(e, _)| seal(e)).collect();
    let follows = |two: &[(Value, bool)]| two[1].0["prev"] == two[0].0["h"];
    Against {
        lacks,
        in_order,
        whole: version.iter().all(|(_, good)| *good) && version.windows(2).all(follows),
        holds_all: ours.iter().all(|(e, _)| theirs.contains(&seal(e))),
    }
}

/// The numbers of the good lines of a version that the log here lacks, as far as `is_new` takes them.
pub(super) fn lacking_lines(
    version: &str,
    sealed: &[(Value, bool)],
    ours: &[(Value, bool)],
    mut is_new: impl FnMut(&Value) -> bool,
) -> Vec<usize> {
    let good = ours.iter().filter(|(_, good)| *good);
    let here: BTreeSet<&str> = good.map(|(e, _)| first_seal(e)).collect();
    let lines = version.lines().zip(1..);
    let lines = lines.filter(|(line, _)| !line.trim().is_empty());
    let lacking = lines.zip(sealed);
    let lacking = lacking.filter(|(_, (e, good))| *good && !here.contains(first_seal(e)));
    lacking
        .filter(|(_, (e, _))| is_new(e))
        .map(|((_, number), _)| number)
        .collect()
}

/// The numbers of the lines of a version that have no good seal, without those that `named` holds already.
pub(super) fn bad_lines(
    version: &str,
    sealed: &[(Value, bool)],
    named: &mut BTreeSet<String>,
) -> Vec<usize> {
    let lines = version.lines().zip(1..);
    let lines = lines.filter(|(line, _)| !line.trim().is_empty());
    let bad = lines.zip(sealed).filter(|(_, (_, good))| !good);
    bad.filter(|((line, _), _)| named.insert(line.to_string()))
        .map(|((_, number), _)| number)
        .collect()
}

/// How `version`, which is no beginning of the log here, is not one.
pub(super) fn how(here: &Here, version: &[u8]) -> How {
    let version = &plain(version);
    let first = version.split(|b| *b == b'\n').next().unwrap_or(version);
    match here.beginning_at(first) {
        Some(log) if begins(version, log) => How::Cut,
        Some(_) => How::Apart,
        // An empty log, or one without its beginning, holds nothing that is lost with it.
        None if here.text.trim_ascii().is_empty() => How::Cut,
        None => How::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_a_beginning_only_at_the_end_of_a_line() {
        let log = "{\"seq\":1}\n{\"seq\":2}\n{\"seq\":21}\n";
        let both = |log: &str, version: &str| {
            let text: Vec<u8> = log.into();
            let here = Here::of(&text, &[0]);
            let read = begins_read(&here, &mut version.as_bytes()).unwrap();
            assert_eq!(
                read,
                begins(log.as_bytes(), version.as_bytes()),
                "{version}"
            );
            read
        };
        assert!(both(log, "{\"seq\":1}"));
        assert!(both(log, "{\"seq\":1}\n{\"seq\":2}\n"));
        assert!(both(log, ""));
        assert!(both(log, log));
        // The end of a line may differ from clone to clone, and a blank line says nothing.
        let other = log.replace('\n', "\r\n");
        assert!(both(&other, log) && both(log, &other));
        assert!(both(log, &log.replacen('\n', "\n\n", 1)));
        assert!(both(&log.replacen('\n', "\r\n\r\n", 1), log));
        // Half a line that a killed process left is none, and any other line has to be the same.
        assert!(both(log, "{\"seq\":1}\n{\"seq\":2"));
        assert!(!both(log, "{\"seq\":1}\n{\"seq\":3}"));
        assert!(!both(log, "{\"seq\":2}"));
        assert!(!both("{\"seq\":1}\n", log));
    }

    #[test]
    fn a_version_from_before_a_log_was_split_is_held_to_the_part_it_became() {
        let text: Vec<u8> = b"a\nb\nc\nd\n".to_vec();
        let here = Here::of(&text, &[0, 4]);
        let is = |v: &str| begins_read(&here, &mut v.as_bytes()).unwrap();
        assert!(is("a\nb\n") && is("a\nb\nc\n") && is("c\nd\n"));
        assert!(!is("b\nc\n") && !is("c\nx\n"));
    }

    #[test]
    fn only_a_log_whose_own_seal_was_replaced_is_from_before() {
        let seals = ["s2".to_string()];
        let reads = |good: bool| {
            move |text: &str| -> Vec<(Value, bool)> {
                let lines = text.lines();
                lines
                    .map(|l| (serde_json::from_str(l).unwrap(), good))
                    .collect()
            }
        };
        let was_replaced = |v: &str, s: &[String]| super::was_replaced(v, s, reads(true));
        let old = "{\"seq\":1,\"h\":\"s1\"}\n{\"seq\":2,\"h\":\"s2\"}\n";
        assert!(was_replaced(old, &seals));
        assert!(!was_replaced("{\"seq\":1,\"h\":\"s1\"}\n", &seals));
        // From after the word: the line of the word names the seal, and other words may too.
        let word = "{\"seq\":3,\"h\":\"n3\",\"kind\":\"head.accept\",\"replaced\":\"s2\"}\n";
        let new = format!(
            "{{\"seq\":1,\"h\":\"n1\"}}\n{word}{{\"seq\":4,\"h\":\"n4\",\"text\":\"s2\"}}\n"
        );
        assert!(!was_replaced(&new, &seals));
        assert!(!was_replaced(&format!("{old}{word}"), &seals));
        assert!(!was_replaced(
            "{\"seq\":1,\"h\":\"n1\",\"text\":\"s2\"}\n",
            &seals
        ));
        assert!(!was_replaced(old, &[]));
        // Such a word that nobody sealed says nothing.
        assert!(super::was_replaced(
            &format!("{old}{word}"),
            &seals,
            reads(false)
        ));
    }

    #[test]
    fn a_version_speaks_only_with_its_good_lines() {
        let line = |h: &str, prev: &str| serde_json::json!({"h": h, "prev": prev});
        let log = [(line("1", ""), true), (line("2", "1"), true)];
        let of = |version: &[(&str, &str, bool)]| {
            let lines = version.iter().map(|(h, prev, good)| (line(h, prev), *good));
            let a = against(&log, &lines.collect::<Vec<_>>());
            (a.lacks, a.whole, a.holds_all)
        };
        let (one, two, three) = (("1", "", true), ("2", "1", true), ("3", "2", true));
        assert_eq!(of(&[one, two]), (0, true, true));
        assert_eq!(of(&[one, two, ("x", "2", false)]), (0, false, true));
        assert_eq!(of(&[one, ("x", "1", false), two, three]), (1, false, true));
        assert_eq!(of(&[one, ("2", "1", false), three]), (1, false, true));
        assert_eq!(of(&[one, two, three]), (1, true, true));
        assert_eq!(of(&[one, three]), (1, false, false));
        assert_eq!(of(&[]), (0, true, false));
    }

    #[test]
    fn a_moved_line_is_held_only_by_the_good_line_it_became() {
        let line = |h: &str, first: Option<&str>| match first {
            Some(first) => serde_json::json!({"h": h, "first_h": first}),
            None => serde_json::json!({"h": h}),
        };
        let lacks = |log: &[(Value, bool)], version: &[(Value, bool)]| against(log, version).lacks;
        let before = [(line("1", None), true), (line("old", None), true)];
        let one = (line("1", None), true);
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), true)], &before),
            0
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), false)], &before),
            1
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("other")), true)], &before),
            1
        );
        assert_eq!(lacks(&[one.clone(), (line("new", None), true)], &before), 1);
        // Joined twice: both name the same first seal. A bad line of the older version says nothing.
        let between = [one.clone(), (line("x", Some("old")), true)];
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("old")), true)], &between),
            0
        );
        assert_eq!(
            lacks(&[one.clone(), (line("new", Some("else")), true)], &between),
            1
        );
        assert_eq!(lacks(&[one], &[(line("x", Some("old")), false)]), 0);
    }

    #[test]
    fn the_good_lines_of_a_version_stand_in_the_order_of_the_log() {
        let of = |seals: &[&str]| -> Vec<(Value, bool)> {
            let line = |h: &&str| (serde_json::json!({ "h": h }), true);
            seals.iter().map(line).collect()
        };
        let in_order =
            |version: &[&str]| against(&of(&["1", "2", "3", "4"]), &of(version)).in_order;
        assert!(in_order(&["1", "2"]) && in_order(&["1", "3"]) && in_order(&["2", "4"]));
        assert!(!in_order(&["2", "1"]) && !in_order(&["1", "3", "2", "4"]));
        assert!(!in_order(&["1", "1"]) && !in_order(&["1", "2", "3", "3"]));
    }

    #[test]
    fn a_cut_log_is_told_from_one_with_lines_of_its_own() {
        let of = |text: &str, version: &str| {
            let text: Vec<u8> = text.into();
            let here = Here::of(&text, &[0]);
            how(&here, version.as_bytes())
        };
        assert_eq!(of("a\nb\n", "a\nb\nc\n"), How::Cut);
        assert_eq!(of("a\nx\n", "a\nb\nc\n"), How::Apart);
        assert_eq!(of("", "a\nb\n"), How::Cut);
        assert_eq!(of("x\nb\n", "a\nb\n"), How::Other);
    }
}
