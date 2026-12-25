//! What the old runs approved, and which files their words name.

use super::git;
use super::made::page_of;
use crate::oldrun::answers::answers_from;
use crate::oldrun::check::MACHINERY;
use crate::oldrun::facts::{Approved, Facts};
use crate::oldrun::{idea, is_old};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The words of one record or answer.
pub(super) struct Text {
    /// Its run and its id.
    pub(super) by: String,
    words: String,
    /// A record of the plan: it names files and folders to say where work goes, not what was approved.
    pub(super) plan: bool,
}

/// What the runs approved: words that may name a file, and the hashes of its mockups.
#[derive(Default)]
pub struct Sought {
    texts: Vec<Text>,
    /// The folder of the project.
    root: PathBuf,
    /// The hash of each attached mockup, with its run.
    pub(super) mockups: HashMap<String, String>,
    /// The records whose text neither the folder nor git has, each with its run.
    pub(super) not_read: Vec<String>,
    /// The records of which nobody knows whether git has the text, because git could not be read.
    pub(super) unknown: Vec<String>,
}

impl Sought {
    /// What the facts of a run and its log say, and the record files that the log does not hold the text of. Such a file
    /// can be gone, because the old records are removed before the clean-up. Then its last text in git counts.
    pub fn add(&mut self, f: &Facts, log: &Path, root: &Path) {
        // `<intent>/records` lies beside `<intent>/log/events.jsonl`.
        self.root = root.to_path_buf();
        let records = log.parent().and_then(Path::parent);
        let records = records.map(|x| x.join("records")).unwrap_or_default();
        let mut f = f.clone();
        let by = |id: &str| [&f.run, " ", id].concat();
        let missing = f.answers.iter().any(|a| a.record_missing);
        let mut texts = Vec::new();
        let mut not_read = BTreeSet::new();
        let removed = Removed::new(root, records.parent().unwrap_or(&records));
        for a in f.approved.iter().filter(|a| a.record.is_none()) {
            // The idea is approved by its hash, and the facts have looked for that text everywhere. Another text of
            // the file is not what was approved.
            let text = (a.id != IDEA)
                .then(|| {
                    let file = ["records/", &a.id, ".toml"].concat();
                    record_file(&records, a).or_else(|| removed.read(&file))
                })
                .flatten();
            if text.is_none() {
                if a.id == IDEA && idea::unread_by_git(&f, log) {
                    self.unknown.push(by(&a.id));
                } else {
                    not_read.insert(by(&a.id));
                }
            }
            texts.push(text.unwrap_or_default());
        }
        if missing {
            answers_from(&mut f, |file| removed.read(&["records/", file].concat()));
        }
        let gone = f.answers.iter().filter(|a| a.record_missing);
        not_read.extend(gone.map(|a| [&f.run, " ", &a.question].concat()));
        self.not_read.extend(not_read);
        let mut texts = texts.into_iter();
        let mut add = |id: &str, kind: &str, words: String| {
            self.texts.push(Text {
                by: [&f.run, " ", id].concat(),
                words,
                plan: MACHINERY.contains(&kind),
            })
        };
        for a in &f.approved {
            let mut text = String::new();
            match &a.record {
                // The record of the idea has the name of its own file for an id.
                Some(r) if a.id == IDEA => words_in(&r["text"], &mut text),
                Some(r) => words_in(r, &mut text),
                None => text = texts.next().unwrap_or_default(),
            }
            add(&a.id, &a.kind, text);
        }
        for c in &f.changed_by_judge {
            let mut text = String::new();
            if let Some(r) = &c.record {
                words_in(if c.id == IDEA { &r["text"] } else { r }, &mut text);
            }
            add(&c.id, &c.kind, text);
        }
        for a in &f.answers {
            let chosen = a.chosen.join("\n");
            let text = [&a.title, &a.context, &chosen, &a.other, &a.note, &a.words];
            add(&a.question, "", text.map(String::as_str).join("\n"));
        }
        // What the human said counts as well: at an approval, in another decision, and in a finding.
        let turns = crate::oldrun::places::events(log, "human.turn");
        let turns: HashMap<u64, &str> = turns
            .iter()
            .filter_map(|e| Some((e["seq"].as_u64()?, e["text"].as_str()?)))
            .collect();
        let mut approvals = BTreeSet::new();
        for a in &f.approved {
            // A later approval that left the text as it was has words of its own.
            let later = a.confirmed_by.as_ref();
            let later = later.map(|c| (&c.source, &c.quote, c.turn));
            for (source, quote, turn) in [Some((&a.source, &a.quote, a.turn)), later]
                .into_iter()
                .flatten()
            {
                let message = turn.and_then(|n| turns.get(&n)).copied().unwrap_or("");
                approvals.insert((source, [quote, "\n", message].concat()));
            }
        }
        for (source, words) in approvals {
            add(source, "", words);
        }
        for d in &f.decisions {
            add(
                &[&d.kind, " ", &d.seq.to_string()].concat(),
                "",
                [&*d.quote, "\n", &d.words].concat(),
            );
        }
        for r in f.rules.iter().filter(|r| r.how == "accepted") {
            let words = [&r.text, &r.quote, &r.words, &r.from_quote, &r.from_words];
            add(&r.id, "", words.map(String::as_str).join("\n"));
        }
        for x in &f.findings {
            let message = x.turn.and_then(|n| turns.get(&n)).copied().unwrap_or("");
            let words = [&*x.wording, "\n", &x.quote, "\n", message].concat();
            add(&[&x.checkpoint, " ", &x.id].concat(), "", words);
        }
        for hash in attached(log) {
            self.mockups.insert(hash, f.run.clone());
        }
    }

    /// `repos` are the names of the project's repositories and of their folders.
    pub(super) fn mentions(&self, repos: &[String]) -> Mentions<'_> {
        Mentions::of(&self.texts, repos)
    }

    /// Whether this file is a gate page of an intent of the new flow. No old run approved it, also when a record names a folder
    /// of the same name.
    pub(super) fn is_page(&self, path: &str) -> bool {
        page_of(path).is_some_and(|(space, intent)| !is_old(&self.root, space, intent))
    }

    pub(super) fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.mockups.is_empty()
    }
}

/// Every text in a record, on lines of its own.
fn words_in(v: &Value, out: &mut String) {
    match v {
        Value::String(s) => {
            out.push_str(s);
            out.push('\n');
        }
        Value::Array(a) => a.iter().for_each(|x| words_in(x, out)),
        Value::Object(o) => o.values().for_each(|x| words_in(x, out)),
        _ => {}
    }
}

/// The idea of a run, which stands beside its records.
const IDEA: &str = "idea.md";

/// The files of an intent that a commit removed. Git is asked once, and only when one is looked for.
struct Removed<'a> {
    root: &'a Path,
    /// The folder of the intent below the root.
    intent: Option<String>,
    /// The commit that removed each file last.
    by: std::cell::OnceCell<HashMap<String, String>>,
}

impl<'a> Removed<'a> {
    fn new(root: &'a Path, intent: &Path) -> Removed<'a> {
        let below = intent.strip_prefix(root).ok();
        Removed {
            root,
            intent: below.map(|x| x.to_string_lossy().into_owned()),
            by: Default::default(),
        }
    }

    fn commits(&self, intent: &str) -> HashMap<String, String> {
        let how = ["log", "--all", "--no-renames", "--diff-filter=D"];
        let records = [intent, "/records"].concat();
        let what = ["--format=commit %H", "--name-only", "--", &records];
        let said = git(self.root, &[&how[..], &what].concat()).unwrap_or_default();
        let mut by = HashMap::new();
        let mut commit = "";
        for line in said.lines() {
            match line.strip_prefix("commit ") {
                Some(hash) => commit = hash,
                None => {
                    let name = line.rsplit('/').next().unwrap_or("").trim_end_matches('"');
                    let file = ["records/", name].concat();
                    let first = by.entry(file);
                    first.or_insert_with(|| commit.to_string());
                }
            }
        }
        by
    }

    /// The last text of this file: of the commit before it was removed, or of the last commit when only the folder lost
    /// it.
    fn read(&self, file: &str) -> Option<String> {
        let intent = self.intent.as_deref()?;
        let of = |commit: &str| {
            let at = [commit, ":./", intent, "/", file].concat();
            git(self.root, &["show", &at])
        };
        of("HEAD").or_else(|| {
            let by = self.by.get_or_init(|| self.commits(intent));
            of(&[by.get(file)?, "^"].concat())
        })
    }
}

fn record_file(records: &Path, a: &Approved) -> Option<String> {
    let plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    if !a.id.chars().all(plain) {
        return None;
    }
    std::fs::read_to_string(records.join(format!("{}.toml", a.id))).ok()
}

/// The hashes of the mockups that were attached in an old log.
fn attached(log: &Path) -> Vec<String> {
    crate::oldrun::places::events(log, "mockup.attached")
        .iter()
        .filter_map(|e| Some(e["hash"].as_str()?.to_string()))
        .collect()
}

/// A path that a text names, as its parts in lower case.
pub(super) type Parts = Vec<String>;

pub(super) fn parts(path: &str) -> Parts {
    path.split('/')
        .filter(|x| !x.is_empty() && *x != ".")
        .map(str::to_lowercase)
        .collect()
}

/// The texts, with a place for every word, so that a name is looked up and not searched. Writers put paths beside any
/// sign and folders have spaces, so a path is never cut out of a text: the text around a name is compared with the path.
pub(super) struct Mentions<'a> {
    texts: Vec<(&'a Text, String)>,
    /// What a path can begin with where a text writes the name of the repository before it.
    repos: Vec<String>,
    /// Where each run of letters and digits starts: the text, and the place in it.
    words: HashMap<String, Vec<(usize, usize)>>,
}

/// Which files are asked about. Where there are many files of common names, a bare name says little.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Among {
    /// Files somebody put there and did not commit.
    Loose,
    /// Files that git passes over, or of a build folder. Installed packages have every common name and folder, so only
    /// the whole path in the working copy names one.
    Ignored,
    /// Committed files. The files that the plan names are the work itself, and are not asked for.
    Commits,
}

/// Whether a name with this many folders of its path before it says enough. The path has `parts` parts in the working
/// copy.
fn counts(among: Among, folders: usize, parts: usize) -> bool {
    let whole = folders + 1 >= parts;
    match among {
        Among::Loose | Among::Commits => true,
        Among::Ignored => whole,
    }
}

/// The signs that can stand inside a name.
fn joins(c: char) -> bool {
    matches!(c, '-' | '_' | '.')
}

/// A text as it is searched: in lower case, with one kind of slash, and without the backslash of Markdown.
fn searched(text: &str) -> String {
    let text = text.to_lowercase().replace("%20", " ");
    let mut out = String::with_capacity(text.len());
    let mut signs = text.chars().peekable();
    while let Some(c) = signs.next() {
        if c != '\\' {
            out.push(c);
        } else if signs.peek().is_none_or(|n| n.is_alphanumeric()) {
            out.push('/');
        }
    }
    out
}

/// The runs of letters and digits, each with its place. A letter outside ASCII ends a run of ASCII, because some
/// languages write no space before a path.
fn runs(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let kind = |c: char| c.is_alphanumeric().then_some(c.is_ascii());
    let mut at = 0;
    std::iter::from_fn(move || loop {
        let rest = &text[at..];
        let first = rest.chars().next()?;
        let of = kind(first);
        let end = rest.find(|c| kind(c) != of).unwrap_or(rest.len());
        let start = at;
        at += end;
        if of.is_some() {
            return Some((start, &rest[..end]));
        }
    })
}

/// Whether the signs beside a name, from the nearest on, leave it on its own: `x-a.html` does not name `a.html`, and
/// `(a.html`, `x--a.html` and `x...a.html` do. `edge` is the sign of the name beside them.
fn stands_alone(signs: impl Iterator<Item = char>, edge: Option<char>) -> bool {
    let ascii = edge.is_some_and(|c| c.is_ascii());
    let letter = |c: char| c.is_alphanumeric() && c.is_ascii() == ascii;
    let mut signs = signs.peekable();
    match signs.next() {
        Some(c) if joins(c) => !signs.peek().is_some_and(|c| letter(*c)),
        Some(c) => !letter(c),
        None => true,
    }
}

/// Whether a name can start after this text. The number of a list, as in `1.a.html`, is no part of a name.
pub(super) fn starts_after(before: &str, name: &str) -> bool {
    let number = before.strip_suffix('.').map(|x| {
        let rest = x.trim_end_matches(|c: char| c.is_ascii_digit());
        rest.len() < x.len() && !rest.ends_with(|c: char| c.is_alphanumeric() || joins(c))
    });
    number == Some(true) || stands_alone(before.chars().rev(), name.chars().next())
}

/// Whether a name can end before this text. `a.html.old` does not name `a.html`, and `a.html.` does.
pub(super) fn ends_before(after: &str, name: &str) -> bool {
    stands_alone(after.chars(), name.chars().last())
}

/// How many parts of `path`, from its end, stand before a slash at the end of `before`, and whether the path in the
/// text begins there.
fn folders_before(before: &str, path: &[String]) -> (usize, bool) {
    let mut rest = before;
    let mut n = 0;
    for part in path.iter().rev() {
        let Some(folder) = rest.strip_suffix('/') else {
            break;
        };
        match folder.strip_suffix(part.as_str()) {
            Some(more) if more.ends_with('/') || starts_after(more, part) => {
                rest = more;
                n += 1;
            }
            _ => break,
        }
    }
    if !rest.ends_with('/') {
        return (n, true);
    }
    (n, begins(rest))
}

/// Whether a path can begin at the slash that this text ends with.
pub(super) fn begins(before: &str) -> bool {
    let mut rest = before;
    // A path can begin with a slash, `./`, `../` or `~/`.
    while let Some(more) = rest.strip_suffix('/') {
        rest = more.trim_end_matches(['.', '~']);
    }
    // What stands there now can only be the end of another folder, or no part of the path.
    !rest.ends_with(char::is_alphanumeric) && starts_after(rest, "a")
}

/// A folder that a text names: how many parts of the path it has, and who names it.
type InFolder = (usize, BTreeSet<String>);

impl<'a> Mentions<'a> {
    fn of(texts: &'a [Text], repos: &[String]) -> Mentions<'a> {
        let texts: Vec<_> = texts.iter().map(|x| (x, searched(&x.words))).collect();
        let mut words: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        for (n, (_, text)) in texts.iter().enumerate() {
            for (at, word) in runs(text) {
                match words.get_mut(word) {
                    Some(all) => all.push((n, at)),
                    None => drop(words.insert(word.to_string(), vec![(n, at)])),
                }
            }
        }
        let repos = repos.iter().map(|x| x.to_lowercase()).collect();
        Mentions {
            texts,
            repos,
            words,
        }
    }

    /// Every place where a text names this path: the text, what follows the name, and how many folders stand before it.
    /// `whole` is the path from the root of the disk, `inside` how many of its parts lie in the working copy.
    fn places<'b>(
        &'b self,
        whole: &'b [String],
        inside: usize,
    ) -> impl Iterator<Item = (&'a Text, &'b str, usize)> {
        let (name, above) = whole
            .split_last()
            .map_or(("", whole), |(n, a)| (n.as_str(), a));
        self.named(name).filter_map(move |(of, before, after)| {
            if !ends_before(after, name) || !(before.ends_with('/') || starts_after(before, name)) {
                return None;
            }
            let (folders, begins) = folders_before(before, above);
            // A text can name the path from a folder further up than the working copy.
            let longer = inside > 1 && folders + 1 >= inside;
            // A worktree has another name than the repository, so a file at its root is told by that name alone.
            let of_repo = || {
                let above = before
                    .strip_suffix('/')
                    .filter(|_| inside == 1 && folders == 0);
                let mut names = self.repos.iter().filter_map(|x| Some((x, above?)));
                names.any(|(x, above)| {
                    let more = above.strip_suffix(x.as_str());
                    more.is_some_and(|more| more.ends_with('/') || starts_after(more, x))
                })
            };
            (begins || longer || of_repo()).then_some((of, after, folders))
        })
    }

    /// Whether a text may have this name, wherever it stands there. `name` is in lower case. A name of signs alone is
    /// not looked up, and counts as there.
    pub(super) fn has(&self, name: &str) -> bool {
        let Some((offset, word)) = runs(name).next() else {
            return true;
        };
        self.words.get(word).is_some_and(|at| {
            at.iter().any(|(n, at)| {
                let after = at
                    .checked_sub(offset)
                    .and_then(|x| self.texts[*n].1.get(x..));
                after.is_some_and(|x| x.starts_with(name))
            })
        })
    }

    /// Who names this path. `whole` is the path from the root of the disk, `inside` the one in the working copy.
    pub(super) fn of_file(&self, whole: &Parts, inside: &Parts, among: Among) -> BTreeSet<String> {
        let asked = |x: &Text| !x.plan || matches!(among, Among::Loose | Among::Ignored);
        let counts = |folders: usize| counts(among, folders, inside.len());
        let named = self.places(whole, inside.len());
        named
            .filter(|(of, _, folders)| asked(of) && counts(*folders))
            .map(|(of, _, _)| of.by.clone())
            .collect()
    }

    /// Whether a text gives the whole path of the file in its working copy.
    pub(super) fn is_whole(&self, whole: &Parts, inside: &Parts) -> bool {
        !self.of_file(whole, inside, Among::Ignored).is_empty()
    }

    /// Every place where a text has this name: the text, and what stands before and after it. Nothing says yet whether
    /// the name stands there on its own.
    pub(super) fn named<'b>(
        &'b self,
        name: &str,
    ) -> impl Iterator<Item = (&'a Text, &'b str, &'b str)> {
        let first = runs(name).next();
        let at = first.and_then(|(offset, word)| Some((offset, self.words.get(word)?)));
        let (offset, at) = at.map_or((0, &[][..]), |(offset, all)| (offset, all.as_slice()));
        let name = name.to_string();
        at.iter().filter_map(move |(n, at)| {
            let (of, text) = &self.texts[*n];
            let start = at.checked_sub(offset)?;
            let after = text.get(start..)?.strip_prefix(name.as_str())?;
            Some((*of, &text[..start], after))
        })
    }

    /// The outermost folder of this file that a text names as a folder, by how many parts it has, and who names it.
    /// Only the folders of the first `most` parts are asked about.
    pub(super) fn of_folder(
        &self,
        whole: &Parts,
        inside: &Parts,
        among: Among,
        most: usize,
    ) -> Option<InFolder> {
        let above = whole.len() - inside.len();
        (1..inside.len().min(most + 1)).find_map(|n| {
            let named = self.places(&whole[..above + n], n);
            let by: BTreeSet<String> = named
                .filter(|(of, after, folders)| {
                    !of.plan && counts(among, *folders, n) && names_a_folder(after, *folders)
                })
                .map(|(of, _, _)| of.by.clone())
                .collect();
            (!by.is_empty()).then_some((n, by))
        })
    }
}

/// The answer for the folder asked about last. Git and a walk give the files of one folder one after another, and the
/// answer is the same for all of them.
#[derive(Default)]
pub(super) struct LastFolder(Option<(Parts, Option<InFolder>)>);

impl LastFolder {
    /// As [`Mentions::of_folder`].
    pub(super) fn ask(
        &mut self,
        names: &Mentions<'_>,
        whole: &Parts,
        inside: &Parts,
    ) -> Option<InFolder> {
        let folder = &inside[..inside.len().saturating_sub(1)];
        if let Some((_, said)) = self.0.as_ref().filter(|(of, _)| of == folder) {
            return said.clone();
        }
        let said = names.of_folder(whole, inside, Among::Loose, inside.len());
        self.0 = Some((folder.to_vec(), said.clone()));
        said
    }
}

/// Whether what follows a name says that the folder itself is meant, and not a file in it. A single word is a folder
/// only with a slash.
pub(super) fn names_a_folder(after: &str, folders: usize) -> bool {
    match after.strip_prefix('/') {
        Some(more) => !more.starts_with(char::is_alphanumeric) && ends_before(more, "a"),
        None => folders > 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &str) -> Vec<Text> {
        vec![Text {
            by: "x".into(),
            words: words.into(),
            plan: false,
        }]
    }

    fn names(words: &str, path: &str) -> bool {
        let texts = text(words);
        let (whole, inside) = (parts(&["/top/copy/", path].concat()), parts(path));
        !Mentions::of(&texts, &["project".to_string()])
            .of_file(&whole, &inside, Among::Loose)
            .is_empty()
    }

    fn folder(words: &str, path: &str) -> Option<usize> {
        let texts = text(words);
        let (whole, inside) = (parts(&["/top/copy/", path].concat()), parts(path));
        let found = Mentions::of(&texts, &["project".to_string()]).of_folder(
            &whole,
            &inside,
            Among::Loose,
            inside.len(),
        );
        found.map(|(n, _)| n)
    }

    #[test]
    fn a_path_is_found_beside_any_sign() {
        for words in [
            "looks/a.html",
            "See `looks/a.html`.",
            "\u{201c}looks/a.html\u{201d}",
            "\u{2018}looks/a.html\u{2019}",
            "\u{ab}looks/a.html\u{bb}",
            "this\u{2014}looks/a.html\u{2014}is it",
            "looks/a.html\u{2026}",
            "look--looks/a.html--is",
            "See...looks/a.html...",
            "1.looks/a.html",
            "looks/a.html:12-20",
            "looks/a.html:12:5",
            "looks/a.html#L3?x",
            "_looks/a.html_",
            "**looks/a.html**",
            "__looks/a.html__",
            "mockup:looks/a.html",
            "file=looks/a.html",
            "@looks/a.html",
            "file:///top/copy/looks/a.html",
            "./looks/a.html",
            "../looks/a.html",
            "/looks/a.html",
            "~/looks/a.html",
            "code/web/looks/a.html",
            "web://example.com/looks/a.html",
            "Looks\\A.html",
            "\u{898b}looks/a.html\u{898b}",
            "the file a.html",
        ] {
            assert!(names(words, "looks/a.html"), "{words}");
        }
    }

    #[test]
    fn names_with_spaces_and_signs_are_found() {
        for (words, path) in [
            ("See Design Files/home.html.", "Design Files/home.html"),
            ("See `Design Files/home.html`", "Design Files/home.html"),
            ("See Design%20Files/home.html", "Design Files/home.html"),
            ("the look (final).html is it", "x/the look (final).html"),
            ("see .hidden", "x/.hidden"),
            ("see my\\_page.html", "x/my_page.html"),
            ("see _draft.html", "x/_draft.html"),
            (
                "\u{e9}t\u{e9}/caf\u{e9}.html",
                "\u{c9}t\u{e9}/Caf\u{e9}.html",
            ),
        ] {
            assert!(names(words, path), "{words}");
        }
    }

    #[test]
    fn a_file_at_the_root_is_named_with_the_name_of_the_repository() {
        for words in ["Project/home.html", "code/project/home.html", "home.html"] {
            assert!(names(words, "home.html"), "{words}");
        }
        for words in ["other/home.html", "my-project/home.html"] {
            assert!(!names(words, "home.html"), "{words}");
        }
        assert!(!names("project/home.html", "deep/home.html"));
    }

    #[test]
    fn another_file_is_not_named() {
        for words in [
            "other/a.html",
            "looks/a.html.old",
            "looks/a.html_old",
            "looks/a.html-2",
            "looks/aa.html",
            "looks/x-a.html",
            "x-a.html",
            "looks/a.htm",
            "looks/deep/a.html",
            "v1.a.html",
            "",
        ] {
            assert!(!names(words, "looks/a.html"), "{words}");
        }
    }

    #[test]
    fn a_folder_is_named_with_a_slash_or_inside_a_path() {
        for words in [
            "all of looks/",
            "looks/.",
            "design/looks",
            "looks/*.html",
            "\u{201c}looks/\u{201d}",
        ] {
            assert_eq!(folder(words, "design/looks/a.html"), Some(2), "{words}");
        }
        assert_eq!(folder("in My Looks/ now", "My Looks/a.html"), Some(1));
        for words in ["the looks", "looks/b.html", "other/looks/"] {
            assert_eq!(folder(words, "design/looks/a.html"), None, "{words}");
        }
    }
}
