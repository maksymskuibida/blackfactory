//! What somebody wrote by hand into the rule files of an old run's space, `rules/<layer>.md`. The old engine put each
//! rule that the human accepted between two marks with its id, and its log names it. Any other text there is in no log,
//! so only the file has it, and a move would lose it without a word. The engine puts such a text back when it looks at the
//! space, so what it kept of that is read too.

use super::facts::Rule;
use crate::gitx;
use crate::refusal::R;
use crate::rulefiles::{rule::one_line, stands};
use crate::spacefiles::{self, edit};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings;
use crate::util;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The start of the id that such a text gets here. No id of an old rule starts like it.
const PREFIX: &str = "by-hand-";
const OPEN: &str = "<!-- bf:rule ";
const CLOSE: &str = "<!-- bf:end ";

/// A heading, a paragraph, a list item or a comment that no line of the log names.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ByHand {
    /// Made from the name of the file and the text, so it is the same at every look.
    pub id: String,
    /// The file, from the folder of the space.
    pub file: String,
    /// The headings it stands under, the highest first. They can turn it around.
    pub under: Vec<String>,
    /// Its own words.
    pub words: String,
    /// The words with the headings before them, which is what a proposal says.
    pub text: String,
}

impl ByHand {
    fn new(file: &str, under: Vec<String>, words: String) -> ByHand {
        let line = one_line(&words);
        let text = match under.is_empty() {
            true => line,
            false => format!("{}: {line}", under.join(" > ")),
        };
        let layer = layer_of(file);
        let hash = util::sha256_hex(text.as_bytes());
        ByHand {
            id: format!("{PREFIX}{layer}-{}", &hash[..8]),
            file: file.to_string(),
            under,
            words,
            text,
        }
    }

    /// The same as a rule, to ask where it stands now.
    pub fn as_rule(&self) -> Rule {
        Rule {
            id: self.id.clone(),
            text: self.text.clone(),
            ..Rule::default()
        }
    }
}

/// Whether an old id is one that this look gave to a text written by hand.
pub fn is_id(old_id: &str) -> bool {
    old_id.starts_with(PREFIX)
}

/// A rule file as it lies there or as the engine kept it. `None` for a text that is not to be had here.
pub struct Source {
    pub file: String,
    pub text: Option<String>,
    /// The number of the line in the workspace log that says the engine put the text back.
    pub put_back: Option<u64>,
    /// The old run had the file, and it is not there.
    pub gone: bool,
}

fn is_layer(path: &str) -> bool {
    path.starts_with("rules/") && !path.starts_with("rules/.") && path.ends_with(".md")
}

/// The rule files of a space: each one on the disk, each one that is gone, and each text that the engine put back since
/// the last accepted edit. That a file was there is known from the accepted files, from the rules that were
/// written into it, and from git. One that the human took away with an accepted edit is not missed.
pub fn sources(cx: &Cx, space: &str, logged: &[Rule]) -> R<Vec<Source>> {
    let p = cx.project();
    let accepted = spacefiles::accepted(p, space)?;
    let root = spacefiles::space_dir(p, space);
    let mut files: BTreeSet<String> = accepted.keys().filter(|f| is_layer(f)).cloned().collect();
    let there = std::fs::read_dir(root.join("rules"));
    for entry in there.into_iter().flatten().flatten() {
        let path = format!("rules/{}", entry.file_name().to_string_lossy());
        if is_layer(&path) {
            files.insert(path);
        }
    }
    let taken_away = edit::removed_by_word(cx, space)?;
    let written = logged.iter().filter(|r| r.how == "accepted");
    let written = written.filter_map(|r| spacefiles::layer_path(&r.layer));
    let in_git = in_git(p, &root);
    files.extend(
        written
            .chain(in_git.keys().cloned())
            .filter(|f| !taken_away.contains(f)),
    );
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).to_string();
    let mut out: Vec<Source> = Vec::new();
    for file in files {
        let found = std::fs::read(root.join(&file));
        // Only a link that leads nowhere is there and not found.
        let gone = std::fs::symlink_metadata(root.join(&file)).is_err();
        out.push(Source {
            text: found.ok().map(text),
            put_back: None,
            gone,
            file: file.clone(),
        });
        if !gone {
            continue;
        }
        // What was kept of a file that is gone may be older than its last text, so the file stays missed.
        let kept = spacefiles::accepted_text_of(p, space, &file, &accepted).map(text);
        let from_git = in_git
            .get(&file)
            .and_then(|commit| text_in_git(p, &root, commit, &file));
        for old in [kept, from_git].into_iter().flatten() {
            out.push(Source {
                text: Some(old),
                put_back: None,
                gone: false,
                file: file.clone(),
            });
        }
    }
    for (file, seq, bytes) in edit::put_back_texts(cx, space)? {
        if is_layer(&file) {
            out.push(Source {
                text: bytes.map(text),
                put_back: Some(seq),
                gone: false,
                file,
            });
        }
    }
    Ok(out)
}

/// The rule files that a commit of any branch has touched, each with the newest such commit.
fn in_git(p: &Project, root: &Path) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Ok(below) = root.strip_prefix(&p.root) else {
        return out;
    };
    let folder = format!("{}/rules", below.to_string_lossy());
    let args = [
        "log",
        "--all",
        "--relative",
        "--name-only",
        "--format=commit %H",
    ];
    let said = gitx::must(&p.root, &[&args[..], &["--", &folder]].concat()).unwrap_or_default();
    let mut commit = "";
    for line in said.lines() {
        if let Some(hash) = line.strip_prefix("commit ") {
            commit = hash;
        } else if let Some(file) = line.strip_prefix(&format!("{}/", below.to_string_lossy())) {
            if is_layer(file) {
                out.entry(file.to_string()).or_insert(commit.to_string());
            }
        }
    }
    out
}

/// The text of a file as this commit has it, or as it was before the commit that took it away.
fn text_in_git(p: &Project, root: &Path, commit: &str, file: &str) -> Option<String> {
    let below = root.strip_prefix(&p.root).ok()?.to_string_lossy();
    [commit.to_string(), format!("{commit}^")]
        .iter()
        .find_map(|at| gitx::must(&p.root, &["show", &format!("{at}:./{below}/{file}")]).ok())
}

/// The texts of the rule files that are none of the rules the log holds.
pub fn read(sources: &[Source], logged: &[Rule]) -> Vec<ByHand> {
    // What a rule in force says once more needs no place of its own. One that was declined, retired or never decided
    // says nothing of the same words in the human's hand.
    let accepted = logged.iter().filter(|r| r.how == "accepted");
    let mut seen: BTreeSet<String> = accepted.map(|r| one_line(&r.text)).collect();
    let mut out = Vec::new();
    for source in sources {
        for found in texts_in(&source.file, source.text.as_deref().unwrap_or(""), logged) {
            if !one_line(&found.text).is_empty() && seen.insert(found.text.clone()) {
                out.push(found);
            }
        }
    }
    out
}

/// The layers whose files hold this text by hand. What the engine put back never held there. Such a file counts only for a
/// text that stood nowhere else, in no rule that was accepted and in no other file.
pub fn layers_with(sources: &[Source], logged: &[Rule], text: &str) -> BTreeSet<String> {
    let text = one_line(text);
    let holds = |s: &&Source| {
        let there = texts_in(&s.file, s.text.as_deref().unwrap_or(""), logged);
        there.iter().any(|x| one_line(&x.text) == text)
    };
    let (gone_back, stood): (Vec<&Source>, Vec<&Source>) = sources
        .iter()
        .filter(holds)
        .partition(|s| s.put_back.is_some());
    let mut accepted = logged.iter().filter(|r| r.how == "accepted");
    let files = match stood.is_empty() && !accepted.any(|r| one_line(&r.text) == text) {
        true => gone_back,
        false => stood,
    };
    files.iter().map(|s| layer_of(&s.file)).collect()
}

/// The name of the layer that a rule file holds.
fn layer_of(file: &str) -> String {
    let name = file.trim_start_matches("rules/");
    name.trim_end_matches(".md").to_string()
}

/// The texts of one rule file. What stands between the marks of a rule is one text, unless it is what the log says of
/// that rule. Of the rest each piece is one, and a heading only when nothing stands under it.
fn texts_in(file: &str, text: &str, logged: &[Rule]) -> Vec<ByHand> {
    let mut out = Vec::new();
    let mut rest = String::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(id) = line.trim().strip_prefix(OPEN) else {
            rest.push_str(line);
            rest.push('\n');
            continue;
        };
        // A blank line parts what stands around the marks. The words of a heading before them still hold after them.
        rest.push_str("\n\n");
        let close = format!("{CLOSE}{id}");
        let body: Vec<&str> = lines.by_ref().take_while(|l| l.trim() != close).collect();
        let body = body.join("\n");
        let id = id.trim_end_matches("-->").trim();
        let says = |r: &Rule| r.id == id && one_line(&r.text) == one_line(&body);
        if !logged.iter().any(says) {
            out.push(ByHand::new(file, Vec::new(), body));
        }
    }
    let (visible, comments) = stands::comments_apart(&rest, false);
    let units = stands::units(&visible);
    for (n, unit) in units.iter().enumerate() {
        let next = units.get(n + 1);
        let has_more = next.is_some_and(|x| x.under.len() > unit.under.len());
        if unit.heading && has_more {
            continue;
        }
        let words = match unit.heading {
            true => unit.text.trim().trim_start_matches('#').trim().to_string(),
            false => unit.text.clone(),
        };
        out.push(ByHand::new(file, unit.under.clone(), words));
    }
    for comment in comments {
        let mark = format!("<!-- {comment}");
        if comment.is_empty() || mark.starts_with(CLOSE) {
            continue;
        }
        let words = strings::t("oldrun.by_hand.comment", &[("text", &one_line(&comment))]);
        out.push(ByHand::new(file, Vec::new(), words));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(text: &str, logged: &[Rule]) -> Vec<String> {
        let source = Source {
            file: "rules/project.md".into(),
            text: Some(text.into()),
            put_back: None,
            gone: false,
        };
        let found = read(&[source], logged);
        assert!(found
            .iter()
            .all(|x| x.file == "rules/project.md" && is_id(&x.id)));
        found.into_iter().map(|x| x.text).collect()
    }

    fn rule(id: &str, how: &str, text: &str) -> Rule {
        Rule {
            id: id.into(),
            how: how.into(),
            text: text.into(),
            ..Rule::default()
        }
    }

    fn block(id: &str, text: &str) -> String {
        format!("<!-- bf:rule {id} -->\n{text}\n<!-- bf:end {id} -->\n")
    }

    #[test]
    fn a_text_outside_the_marks_is_split_into_what_can_be_a_rule() {
        let text = "Be kind\nto all.\n\n- One\n  goes on.\n  - Under it.\n- Two.\n\n\
            Never do these:\n\n- Push on Friday.\n- Skip a test.\n\nLast.\n";
        assert_eq!(
            texts(text, &[]),
            [
                "Be kind to all.",
                "One goes on. - Under it.",
                "Two.",
                "Never do these: - Push on Friday. - Skip a test.",
                "Last.",
            ]
        );
        let fenced = "Run it so:\n\n```\n# first\n\nmake\n```\n\nThen rest.\n";
        assert_eq!(
            texts(fenced, &[]),
            ["Run it so: ``` # first make ```", "Then rest."]
        );
    }

    #[test]
    fn a_text_brings_the_headings_it_stands_under() {
        let text = "# Git\n\n## Never do any of these\n\n- Push to main.\n- Use tabs.\n\n## Always\n\nBe kind.\n";
        assert_eq!(
            texts(text, &[]),
            [
                "Git > Never do any of these: Push to main.",
                "Git > Never do any of these: Use tabs.",
                "Git > Always: Be kind.",
            ]
        );
    }

    #[test]
    fn a_heading_with_nothing_under_it_is_a_text() {
        let text = "# Git\n\n## Never deploy at night\n\n## Style\n\nBe kind.\n\n# Last\n";
        assert_eq!(
            texts(text, &[]),
            [
                "Git: Never deploy at night",
                "Git > Style: Be kind.",
                "Last"
            ]
        );
        let only_a_mark = format!("## Never deploy at night\n{}", block("P-1", "Ask."));
        let logged = [rule("P-1", "accepted", "Ask.")];
        assert_eq!(texts(&only_a_mark, &logged), ["Never deploy at night"]);
    }

    #[test]
    fn a_comment_and_what_follows_an_open_one_are_texts() {
        let text = "Write `<!--` first.\n\nOne. <!-- Never push. -->\n\n<!-- Two.\n\nThree.\n";
        assert_eq!(
            texts(text, &[]),
            [
                "Write `<!--` first.",
                "One. <!-- Never push. -->",
                "<!-- Two.",
                "Three."
            ]
            .map(|x| x.replace(" <!-- Never push. -->", ""))
            .into_iter()
            .chain(["In a comment: Never push.".to_string()])
            .collect::<Vec<_>>()
        );
    }

    #[test]
    fn only_the_words_of_an_accepted_rule_and_a_rule_between_its_own_marks_are_known() {
        let logged = [
            rule("P-1", "accepted", "Ask first."),
            rule("P-2", "accepted", "Old."),
            rule("P-3", "declined", "Never push."),
            rule("P-4", "retired", "Rest."),
            rule("P-5", "proposed", "Sing."),
        ];
        let text = format!(
            "{}{}{}\nAsk  first.\n\nNever push.\n\nRest.\n\nSing.\n",
            block("P-1", "Ask\nfirst."),
            block("P-2", "Changed.\n\nIn two parts."),
            block("P-4", "Rest."),
        );
        assert_eq!(
            texts(&text, &logged),
            ["Changed. In two parts.", "Never push.", "Rest.", "Sing."]
        );
    }
}
