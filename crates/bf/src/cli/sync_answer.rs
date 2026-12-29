//! `bf sync --send yes|no`: the human's answer to the first push of the factory's state to a branch of a remote. A yes counts
//! for the address and the branch that it is about and for no other: it was picked for a question that shows both, or typed
//! with the address in it, after this machine put the question.

use super::{out, Args};
use crate::around::setters::{Act, Asker};
use crate::context::caller::origin::Transcripts;
use crate::refusal::{from_key, Fail, R};
use crate::remote::notice::{self, Asked};
use crate::remote::sync::{self, Ask};
use crate::statecache::Cx;
use crate::store::Project;
use crate::strings::t;
use crate::words::decide::{first_hit, without};
use serde_json::json;

/// What stands for the address and for a branch while the words around them are read: their signs would part a sentence.
const PLACE: char = '\u{1}';
const BRANCH: char = '\u{2}';

/// A text with each place of a name marked. A name that only begins or ends a longer one is another one.
fn marked(text: &str, name: &str, sign: char) -> String {
    let part = |c: char| c.is_alphanumeric() || "-_/~%@:".contains(c);
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(name) {
        let (before, after) = (&rest[..at], &rest[at + name.len()..]);
        let mut next = after.chars();
        let goes_on = match next.next() {
            Some('.') => next.next().is_some_and(part),
            Some(c) => part(c),
            None => false,
        };
        out.push_str(before);
        let begins_before = before.chars().next_back().is_some_and(part);
        match goes_on || begins_before {
            true => out.push_str(name),
            false => out.push(sign),
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

fn one_space(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether every word of a text is a yes or one of the few that stand beside it in the answer that is asked for. Any other
/// word can turn the yes, so it is no yes then.
fn is_plain_yes(p: &Project, text: &str) -> bool {
    let words = p.policy.human.words();
    if text.contains('?') || first_hit(text, &words.approve).is_none() {
        return false;
    }
    let beside = t("sync.send.beside", &[]);
    let beside: Vec<&str> = beside.split(' ').collect();
    let rest = without(text, &words.approve).to_lowercase();
    let mut rest = rest.split(|c: char| !c.is_alphanumeric() && c != '\'');
    rest.all(|word| word.is_empty() || beside.contains(&word))
}

/// Whether the words are a yes to this branch of this address: picked for the question that the engine gives, or typed with
/// the address and nothing else. A typed message has no `question`, and it names the branch unless `is_alone`: no other
/// question is open. A name counts only behind a word that leads to it, so no word that turns the yes is taken for one.
fn says_yes(
    p: &Project,
    (message, question): (&str, &str),
    (address, branch): (&str, &str),
    is_alone: bool,
) -> bool {
    let mut text = marked(&one_space(message), address, PLACE);
    for lead in t("sync.send.leads", &[]).split('|') {
        text = marked(&text, &format!("{lead} {branch}"), BRANCH);
    }
    let is_named = text.contains(BRANCH);
    // What stands before "of the address" is the branch, or nobody knows what it is.
    let of = format!("{} {PLACE}", t("sync.send.of", &[]));
    let text = text.replace(&format!("{BRANCH} {of}"), &format!("{BRANCH} {PLACE}"));
    let to = format!("{} {PLACE}", t("sync.send.to", &[]));
    let text = text.replace(&to, &PLACE.to_string());
    let is_about_it = match question.is_empty() {
        true => text.matches(PLACE).count() == 1 && (is_named || is_alone),
        false => {
            let of = [("address", address), ("branch", branch)];
            one_space(question).contains(&t("sync.send.question", &of))
        }
    };
    is_about_it && !text.contains(&of) && is_plain_yes(p, &text.replace([PLACE, BRANCH], " "))
}

/// Note a no. No remote is asked for it.
fn send_no(args: &Args, p: &Project, ask: &Ask, urls: &[String]) -> R<()> {
    let mut lines = Vec::new();
    let mut noted = Vec::new();
    for url in urls {
        let address = notice::shown_address(url);
        let asked = notice::questions(p, url);
        // The state lies there already, and the no is about its move to the branch that the command names.
        let wanted = ask.state_branch.as_ref();
        let moves = wanted.filter(|name| asked.get(*name).is_some_and(|one| one.moves));
        if let Some(branch) = moves {
            notice::note_no(p, url, &[branch], false)?;
            let of = [("address", address.as_str()), ("branch", branch)];
            lines.push(t("sync.send.no_move", &of));
            noted.push(address);
            continue;
        }
        // Else it is about the whole address. Where the state lies, or a yes stands alone, only a no that names the remote is.
        let mut open = asked.values().filter(|one| !one.is_answered);
        let is_settled = notice::pushed_before(p, url)
            || open.clone().any(|one| one.moves)
            || (notice::is_agreed(p, url) && open.next().is_none());
        if is_settled && ask.on_remote.is_none() {
            continue;
        }
        // The branches that the question was about.
        let is_it = |(name, one): &(&String, &notice::Asked)| match wanted {
            Some(wanted) => *name == wanted,
            None => !one.by_name,
        };
        let about = asked.iter().filter(is_it).map(|(name, _)| name);
        notice::note_no(p, url, &about.collect::<Vec<_>>(), true)?;
        let own = sync::own_way(p, ask, url)?;
        let line = t("sync.send.no", &[("address", &address), ("own", &own)]);
        if !lines.contains(&line) {
            lines.push(line);
            noted.push(address);
        }
    }
    if lines.is_empty() {
        return Err(from_key("sync.send.had_yes", &[]));
    }
    let v = json!({"address": noted.join(", "), "send": false});
    out(args, &v, || lines.join("\n"));
    Ok(())
}

/// The yes for each address, with its branch.
fn agreed(
    args: &Args,
    cx: &mut Cx,
    ask: &Ask,
    urls: &[String],
    quote: &str,
) -> R<Vec<(String, String)>> {
    let p = cx.project().clone();
    let shown: Vec<String> = urls.iter().map(|url| notice::shown_address(url)).collect();
    let mut agreed = Vec::new();
    let mut hold = |words: (&str, &str), is_before: &dyn Fn(&Asked) -> bool| {
        for (url, address) in urls.iter().zip(&shown) {
            let asked = notice::questions(&p, url);
            for (branch, one) in &asked {
                // The sync takes the branch that the command names, else the one that it asked about by itself.
                let is_taken = match &ask.state_branch {
                    Some(wanted) => wanted == branch,
                    None => !one.by_name,
                };
                let is_alone = asked
                    .iter()
                    .all(|(other, one)| other == branch || one.is_answered);
                if is_taken && is_before(one) && says_yes(&p, words, (address, branch), is_alone) {
                    agreed.push((url.clone(), branch.clone()));
                }
            }
        }
    };
    if crate::reader::is_reader(&p) {
        sync::refuse_elsewhere(&p)?;
        // Such a machine keeps no message, so the words are held against the transcript of the session.
        let session = Asker::of(&p, args).session().to_string();
        let transcripts = Transcripts::of(&p);
        hold((quote, ""), &|one| {
            transcripts.holds_typed(&session, quote, &one.at)
        });
        return Ok(agreed);
    }
    let ways: Vec<&str> = shown.iter().map(String::as_str).collect();
    let word = Asker::of(&p, args).may_set(cx, Some(quote), &Act::Set(&ways));
    let word = word.map_err(|no| match no {
        Fail::Refused(no) => {
            let of = [
                ("address", &*shown.join(", ")),
                ("more", &ask.more()),
                ("why", &no.because),
            ];
            from_key("sync.send.words", &of)
        }
        broken => broken,
    })?;
    if let Some(word) = word.word {
        hold((&word.message, &word.question), &|one| {
            one.is_before(&word.log, word.turn)
        });
    }
    Ok(agreed)
}

/// Note the answer. Whether the sync goes on.
pub(super) fn send(args: &Args, cx: &mut Cx, ask: &Ask, answer: &str) -> R<bool> {
    let p = cx.project().clone();
    let urls = sync::addresses(&p, ask)?;
    match answer {
        "yes" => {}
        "no" => {
            send_no(args, &p, ask, &urls)?;
            return Ok(false);
        }
        _ => return Err(from_key("sync.send.bad", &[("given", answer)])),
    }
    let quote = args.flag("quote").unwrap_or("").trim();
    let agreed = match quote.is_empty() {
        true => Vec::new(),
        false => agreed(args, cx, ask, &urls, quote)?,
    };
    if agreed.is_empty() {
        let mut shown: Vec<String> = urls.iter().map(|url| notice::shown_address(url)).collect();
        shown.dedup();
        let of = [("address", &*shown.join(", ")), ("more", &ask.more())];
        return Err(from_key("sync.send.early", &of));
    }
    for (url, branch) in &agreed {
        notice::note_yes(&p, url, branch)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_counts_only_as_a_whole() {
        let is = |text: &str| marked(text, "/srv/shop.git", PLACE).contains(PLACE);
        for text in [
            "yes, /srv/shop.git.",
            "(/srv/shop.git)",
            "/srv/shop.git",
            "to /srv/shop.git, yes",
        ] {
            assert!(is(text), "{text}");
        }
        for text in [
            "/srv/shop.git/two",
            "/srv/shop.git.old",
            "/mnt/srv/shop.git",
            "/srv/shop.git-2",
        ] {
            assert!(!is(text), "{text}");
        }
    }

    /// The question that the engine looks for is the one that the main session is given.
    #[test]
    fn the_line_of_the_chat_begins_with_the_question() {
        let chat = include_str!("../../../../harness/claude/strings/chat.toml");
        let question = crate::strings::raw("sync.send.question").unwrap();
        assert!(chat.contains(&format!("\"chat.sync.first\" = \"{question} ")));
    }
}
