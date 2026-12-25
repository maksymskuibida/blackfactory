//! The look at every version of one log that the history holds, the newest first, within a limit of time.

use super::asked::{from_top, lacking, versions, Asked};
use super::commands::{back_at_the_remote, cut_of, short};
use super::lines::{
    against, bad_lines, begins, begins_read, first_seal, how, lacking_lines, line_of, replaced,
    was_replaced, Against, Here,
};
use super::{Cut, Found, How, LeftOut};
use crate::events;
use crate::events::Place;
use crate::project::factory::Factory;
use crate::refusal::{from_key, R};
use crate::store::Project;
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::Read;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// When the look at the history has to be over, for a hook with a limit of its own.
static UNTIL: Mutex<Option<Instant>> = Mutex::new(None);

/// While it lives, the look at the history ends after this time with a "no".
pub struct Limit;

pub fn limit(time: Duration) -> Limit {
    *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + time);
    Limit
}

impl Drop for Limit {
    fn drop(&mut self) {
        *UNTIL.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

pub(super) fn in_time() -> std::io::Result<()> {
    let until = *UNTIL.lock().unwrap_or_else(|e| e.into_inner());
    match until {
        Some(until) if Instant::now() >= until => Err(std::io::ErrorKind::TimedOut.into()),
        _ => Ok(()),
    }
}

/// The first version that is no beginning, by its place in the list, and how many the clone could give up to there.
fn first_that_does_not(
    f: &Factory,
    here: &Here,
    all: &[(String, String)],
) -> R<(Option<usize>, usize)> {
    let ids: String = all.iter().map(|(_, id)| format!("{id}\n")).collect();
    let (mut bad, mut given, mut late) = (None, 0, false);
    // The command ends in an error where the clone lacks a version, and nothing is fetched for it.
    let done = crate::gitx::stream(&f.top, &["cat-file", "--batch"], ids, |out| {
        for i in 0..all.len() {
            late = in_time().is_err();
            let mut head = String::new();
            if late || out.read_line(&mut head)? == 0 || head.trim_end().ends_with(" missing") {
                break;
            }
            let mut parts = head.split_whitespace().skip(1);
            let kind = parts.next().unwrap_or("");
            let size = parts.next().and_then(|n| n.parse().ok());
            let Some(size) = size else { break };
            let mut one = out.take(size);
            // Anybody can give a path the id of something that is no content. It says nothing.
            let good = match kind {
                "blob" => begins_read(here, &mut one)?,
                _ => std::io::copy(&mut one, &mut std::io::sink()).is_ok(),
            };
            given += 1;
            if !good {
                bad = Some(i);
                break;
            }
            // The line that ends the content.
            out.read_line(&mut head)?;
        }
        Ok(())
    });
    if late {
        return Err(from_key("rebuild.refuse.late", &[]));
    }
    done.map(|()| (bad, given))
}

/// `whole` looks at every version, also after one that brings the log back. Without `by_seal` each line that can be read
/// counts as a good one. `text` is the log to look at when it is not the one that lies here.
pub(super) fn look(
    p: &Project,
    place: Place,
    lines: &[Value],
    text: Option<&str>,
    (whole, by_seal): (bool, bool),
) -> R<Found> {
    let Some(f) = Factory::open(p)? else {
        return Ok(Found::default());
    };
    let path = place.log_path(p);
    let (asked, Some(name)) = (Asked::of(&f)?, from_top(&f, &path)) else {
        return Ok(Found::default());
    };
    let of = asked.all();
    let (seals, commits) = replaced(lines);
    let mut but = Vec::new();
    for c in commits {
        if f.commit_of(&c)?.is_some() {
            but.push(c);
        }
    }
    let here = match text {
        Some(text) => Here::of(text.as_bytes(), &[0]),
        None => Here::read(p, place)?,
    };
    let all = versions(&f, &of, &name, &but)?;
    let look = Look {
        found: Found {
            versions: all.len(),
            ..Found::default()
        },
        p,
        place,
        by_seal,
        whole,
        asked,
        name,
        here,
        seals,
        f,
        old: Vec::new(),
        cut: None,
        named: BTreeSet::new(),
        given_up: Vec::new(),
        lost: BTreeSet::new(),
        ours: None,
    };
    look.at(all, &of)
}

/// The lines of a text, each with whether it counts.
type Sealed = Vec<(Value, bool)>;

/// A look at one log: what is compared, and what is known so far.
struct Look<'a> {
    f: Factory<'a>,
    p: &'a Project,
    place: Place,
    by_seal: bool,
    whole: bool,
    asked: Asked,
    /// The path of the log, from the top of the repository.
    name: String,
    here: Here,
    /// The seals that the human replaced.
    seals: Vec<String>,
    found: Found,
    /// Versions that say nothing against the log, as far as the history holds them. Older ones are the beginning of one.
    old: Vec<String>,
    cut: Option<Cut>,
    /// The bad lines that were named already.
    named: BTreeSet<String>,
    /// The good lines that are not here, and what they are known by.
    given_up: Vec<LeftOut>,
    lost: BTreeSet<String>,
    /// The seals of the log here, read once and only when a version asks for them.
    ours: Option<Sealed>,
}

impl Look<'_> {
    /// Go through the versions, the newest first, up to one that says enough.
    fn at(mut self, mut all: Vec<(String, String)>, of: &[String]) -> R<Found> {
        let mut at = 0;
        loop {
            let rest = &all[at..];
            let (bad, given) = first_that_does_not(&self.f, &self.here, rest)?;
            self.found.compared += given;
            let Some(i) = bad else {
                if given < rest.len() {
                    // The clone lacks one. The others are looked at all the same.
                    let lacks = lacking(&self.f, of, &self.name)?;
                    let next = at + given;
                    let mut i = 0;
                    // The one that git could not give goes in any case, whatever else git says of it.
                    all.retain(|(_, id)| {
                        i += 1;
                        i <= next || (i > next + 1 && !lacks.contains(id))
                    });
                    if next < all.len() {
                        at = next;
                        continue;
                    }
                }
                let last = all.last().filter(|_| self.found.versions > all.len());
                self.found.from = last.map(|(commit, _)| short(&self.f, commit));
                break;
            };
            let (commit, id) = &rest[i];
            // With its blank lines, so that the numbers of its lines are the ones a reader sees.
            let version = self.f.blob_whole(id)?.unwrap_or_default();
            at += i + 1;
            let old = |o: &String| begins(o.as_bytes(), version.as_bytes());
            if !self.old.iter().any(old) && self.says_enough(commit, version)? {
                break;
            }
        }
        if let Some(cut) = self.cut.as_mut().filter(|c| c.how == How::Beside) {
            cut.more = self.given_up.iter().map(|g| g.lines.len()).sum();
            cut.given_up = self.given_up.clone();
        }
        self.found.lost = self.given_up;
        self.found.cut = self.cut;
        Ok(self.found)
    }

    /// The lines of a text, or none without the key.
    fn sealed(&self, text: &str) -> Option<Sealed> {
        let sealed = events::seals_of(self.p, self.place, text)?.into_iter();
        let each = sealed.map(|(e, good)| {
            let counts = good || (!self.by_seal && !e.is_null());
            (e, counts)
        });
        Some(each.collect())
    }

    /// Hold a version that is no beginning of the log against it. Whether no older one has to be looked at.
    fn says_enough(&mut self, commit: &str, version: String) -> R<bool> {
        // Without the key nothing tells a good line from a bad one, so each counts.
        let reads = |text: &str| {
            let plain = |l| (serde_json::from_str(l).unwrap_or_default(), true);
            let sealed = self.sealed(text);
            sealed.unwrap_or_else(|| text.lines().map(plain).collect())
        };
        if was_replaced(&version, &self.seals, reads) {
            self.old.push(version);
            return Ok(false);
        }
        let sealed = self.sealed(&version);
        self.found.any_good |= sealed.iter().flatten().any(|(_, good)| *good);
        let says = sealed.as_ref().map(|v| self.against(&version, v));
        let lines = sealed.as_deref().unwrap_or_default();
        let bad = bad_lines(&version, lines, &mut self.named);
        if !bad.is_empty() {
            self.found.left_out.push(LeftOut {
                commit: short(&self.f, commit),
                lines: bad,
            });
        }
        if says.as_ref().is_some_and(|s| s.lacks == 0 && s.in_order) {
            self.old.push(version);
            return Ok(false);
        }
        // Without the key the first one that differs says it.
        let Some((says, sealed)) = says.zip(sealed) else {
            let how = how(&self.here, version.as_bytes());
            let how = self.asked.how(&self.f, commit, how)?;
            let more = self.here.lacks(&version);
            self.cut = Some(cut_of(&self.f, how, more, commit, &self.name));
            return Ok(true);
        };
        self.give_up(commit, &version, &sealed);
        let ours = self.ours.as_deref().unwrap_or_default();
        let holds_ours = against(&sealed, ours);
        let holds_ours = holds_ours.lacks == 0 && holds_ours.in_order;
        if says.whole && holds_ours && says.lacks > 0 {
            self.cut = Some(self.with_every_line(commit, &version, says.lacks)?);
            self.old.push(version);
            return Ok(!self.whole);
        }
        self.differs(commit, &version, &says)?;
        // What an older one holds that is its beginning is in it too.
        if says.whole {
            self.old.push(version);
        }
        Ok(false)
    }

    /// What the lines of a version say against those of the log here.
    fn against(&mut self, version: &str, sealed: &[(Value, bool)]) -> Against {
        if self.ours.is_none() {
            let text = String::from_utf8_lossy(&self.here.text).into_owned();
            self.ours = Some(self.sealed(&text).unwrap_or_default());
        }
        let mut says = against(self.ours.as_deref().unwrap_or_default(), sealed);
        let first = version.lines().find_map(|l| line_of(l.as_bytes()));
        says.whole &= sealed.first().is_some_and(|(e, _)| e["prev"] == "")
            || first.is_some_and(|l| self.here.beginning_at(l).is_some());
        says
    }

    /// Keep the good lines of a version that are not here and that no newer one had.
    fn give_up(&mut self, commit: &str, version: &str, sealed: &[(Value, bool)]) {
        let is_new = |e: &Value| self.lost.insert(first_seal(e).to_string());
        let ours = self.ours.as_deref().unwrap_or_default();
        let lines = lacking_lines(version, sealed, ours, is_new);
        if !lines.is_empty() {
            let commit = short(&self.f, commit);
            self.given_up.push(LeftOut { commit, lines });
        }
    }

    /// A version that has every line that is here, and more: bringing it back loses nothing.
    fn with_every_line(&self, commit: &str, version: &str, more: usize) -> R<Cut> {
        let longer = how(&self.here, version.as_bytes()) == How::Cut;
        let how = match (self.asked.how(&self.f, commit, How::Cut)?, longer) {
            (How::Cut, false) => How::Moved,
            (how, _) => how,
        };
        let mut one = cut_of(&self.f, how, more, commit, &self.name);
        if one.how == How::Moved {
            one.command = back_at_the_remote(&self.f, &self.asked, &one.commit, &self.name)?;
        }
        Ok(one)
    }

    /// A version that lacks lines of the log here, or has them in another order.
    fn differs(&mut self, commit: &str, version: &str, says: &Against) -> R<()> {
        let how = match how(&self.here, version.as_bytes()) {
            _ if says.lacks == 0 => How::Apart,
            _ if !says.whole && says.holds_all => How::Cut,
            // It is no longer version, because the good lines here are not all in it.
            How::Cut => How::Apart,
            other => other,
        };
        let how = self.asked.how(&self.f, commit, how)?;
        // A sync comes first, then a version that has to be brought back with its bad lines.
        let rank = |how: &How| match how {
            How::Apart | How::Other => 0,
            How::Cut | How::Moved => 1,
            How::Beside => 2,
        };
        let cut = self.cut.as_ref();
        if cut.is_none_or(|c| rank(&how) < rank(&c.how)) {
            self.cut = Some(cut_of(&self.f, how, says.lacks, commit, &self.name));
        }
        Ok(())
    }
}
