//! Putting back what no commit held and what something took away: a `git reset --hard`, a stash, `git clean`. The copies
//! are those of `log::open_copy`, and the seals say which of them fit.

use crate::log::load::{seals_of, whole_text};
use crate::log::once::{is_let_go, GONE};
use crate::log::open_copy::{self, Back, Copy, Of};
use crate::refusal::{from_key, R};
use crate::state::receipts::is_sealed;
use crate::store::head::Place;
use crate::store::Project;
use crate::strings::t;
use crate::upkeep::take::word_that_takes;
use crate::upkeep::told::ends_with_a_bring_back;
use serde_json::Value;
use std::fs;

/// How many receipts are named. The others are counted.
const NAMED: usize = 5;

/// What came back.
#[derive(Default)]
pub struct Done {
    pub logs: Vec<Back>,
    /// The paths of the receipts.
    pub receipts: Vec<String>,
}

impl Done {
    /// The same in words, a line for each log and one for the receipts.
    pub fn lines(&self) -> Vec<String> {
        let logs = self.logs.iter().map(|l| {
            let n = l.lines.to_string();
            t("cli.log.bring_back.log", &[("log", &l.log), ("n", &n)])
        });
        let receipts = (!self.receipts.is_empty()).then(|| {
            let names = self.receipts.join(", ");
            t("cli.log.bring_back.receipts", &[("names", &names)])
        });
        let lines: Vec<String> = logs.chain(receipts).collect();
        match lines.is_empty() {
            true => vec![t("cli.log.bring_back.nothing", &[])],
            false => lines,
        }
    }
}

/// Put back what fits. It is a "no" when something is left that does not, and that one says what came back too.
pub fn run(p: &Project) -> R<Done> {
    open_copy::tidy(p);
    let (mut done, mut left) = (Done::default(), Vec::new());
    let all = open_copy::all(p);
    let logs = || all.iter().filter_map(|c| Some((c, c.log()?)));
    // Looked at for every log before the first one is written: the human's word takes all that is wrong in one step.
    for (copy, place) in logs().filter(|(c, place)| open_copy::is_back_near(c, *place)) {
        if let Some(word) = word_that_takes(&copy.p, place)? {
            return Err(from_key("cli.log.bring_back.taken", &[("message", &word)]));
        }
    }
    for (copy, place) in logs() {
        // Before, so that a command that is cut off leaves no old word that counts, and after for one that came meanwhile.
        if open_copy::is_back_near(copy, place) {
            ends_with_a_bring_back(&copy.p, place)?;
        }
        let Some(back) = open_copy::put_log_back(copy, place)? else {
            continue;
        };
        if back.lacks > 0 {
            let of = [
                ("log", back.log.as_str()),
                ("n", &back.lacks.to_string()),
                ("copy", &shown(copy)),
            ];
            left.push(t("cli.log.bring_back.left.log", &of));
        }
        if back.lines > 0 {
            ends_with_a_bring_back(&copy.p, place)?;
            done.logs.push(back);
        }
    }
    for copy in missing(p) {
        match put_receipt_back(&copy)? {
            true => done.receipts.push(copy.shown()),
            false => {
                let of = [("name", copy.shown()), ("copy", shown(&copy))];
                let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
                left.push(t("cli.log.bring_back.left.receipt", &of));
            }
        }
    }
    if left.is_empty() {
        return Ok(done);
    }
    let of = [("done", done.lines().join(" ")), ("left", left.join("; "))];
    let of = of.each_ref().map(|(k, v)| (*k, v.as_str()));
    Err(from_key("cli.log.bring_back", &of))
}

fn shown(copy: &Copy) -> String {
    let name = copy.file.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn put_receipt_back(copy: &Copy) -> R<bool> {
    let Of::Receipt(id) = &copy.of else {
        return Ok(false);
    };
    let text = fs::read(&copy.file)?;
    let is_ours = std::str::from_utf8(&text).is_ok_and(|text| is_sealed(&copy.p, id, text));
    if !is_ours {
        return Ok(false);
    }
    fs::create_dir_all(copy.p.receipts_dir())?;
    // Another one that came meanwhile stays.
    super::put_text(&copy.p, id, &text)
}

/// The receipts that are not here, but for those that the human let go: their copies are thrown away.
fn missing(p: &Project) -> Vec<Copy> {
    let mut all = open_copy::gone(p);
    all.retain(|copy| {
        let text = whole_text(&copy.p, Place::Intent).unwrap_or_default().0;
        let sealed = seals_of(&copy.p, Place::Intent, &String::from_utf8_lossy(&text));
        let good = sealed.into_iter().flatten().filter(|(_, good)| *good);
        let lines: Vec<Value> = good.map(|(line, _)| line).collect();
        let is_let_go = is_let_go(&lines, &copy.shown(), GONE, None);
        if is_let_go {
            open_copy::drop_copy(copy);
        }
        !is_let_go
    });
    all
}

/// After a command: throw away the copies of what a commit holds by now, and name the receipts that are not here, in one
/// line. `may_have_committed`: the command makes commits itself. Git is asked only when a copy was written, a commit may
/// have been made or a receipt is not here.
pub fn after_a_command(p: &Project, may_have_committed: bool) -> Option<String> {
    if crate::reader::is_reader(p) {
        return None;
    }
    let is_tidy = open_copy::is_written() || may_have_committed;
    if is_tidy {
        open_copy::tidy(p);
    }
    let mut gone = missing(p);
    if !gone.is_empty() && !is_tidy {
        open_copy::tidy(p);
        gone = missing(p);
    }
    if gone.is_empty() {
        return None;
    }
    let all: Vec<String> = gone.iter().map(Copy::shown).collect();
    let mut names = all[..all.len().min(NAMED)].join(", ");
    if all.len() > NAMED {
        let more = (all.len() - NAMED).to_string();
        names = t("events.open_copy.more", &[("names", &names), ("n", &more)]);
    }
    let is_stashed = |c: &Copy| open_copy::is_stashed(&c.p, &c.place(), |_| true);
    let key = match gone.iter().any(is_stashed) {
        true => "events.open_copy.receipts.stash",
        false => "events.open_copy.receipts",
    };
    Some(t(key, &[("names", &names)]))
}
