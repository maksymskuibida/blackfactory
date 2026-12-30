//! The first push to a remote that holds no state of this factory. One commit with only the factory's own files is made on top
//! of what the remote holds, outside the files and the branches here, and pushed to the first branch that takes it. So no
//! commit of anybody goes along, and until a push went through nothing here is written, named or sealed.

use super::choose::{may_take, newest_held, said_of_others, Choice, OWN_BRANCH};
use super::report::Ask;
use super::{Run, MOVE_MS, RETRIES};
use crate::gitx;
use crate::refusal::{from_key, refuse_owned, Fail, R};
use crate::remote::compare::uncommitted;
use crate::remote::{leave, notice, once, waiting, Factory, Upstream};
use crate::rulefiles::carry;
use crate::strings::t;

/// Where the state began.
pub(super) struct Begun {
    pub branch: String,
    /// git's reason when the branch before it took no push.
    pub refused: Option<String>,
    /// The remote has the branch now.
    pub is_there: bool,
}

/// How a push to one branch ended.
enum Try {
    Went,
    Refused(String),
}

/// The name of the remote's branch.
pub(super) fn there(up: &Upstream) -> &str {
    up.merge.strip_prefix("refs/heads/").unwrap_or(&up.merge)
}

/// What is known of a branch at an address that a push goes to.
pub(super) enum Known {
    /// The remote was asked, and nothing of this factory is on it.
    Lacks,
    /// No fetch asks that address.
    Unseen,
    /// The human said no to the address before.
    HadNo,
}

/// The first push to one branch of an address, before the human said yes to it.
pub(super) struct First<'a> {
    pub url: &'a str,
    pub up: &'a Upstream,
    pub why: &'a str,
    /// The state lies on another branch of the address.
    pub moves: bool,
    pub known: Known,
    /// The branches that hold another factory.
    pub others: &'a [String],
}

/// The same with this branch named.
fn named(ask: &Ask, branch: &str) -> Ask {
    Ask {
        state_branch: Some(branch.to_string()),
        ..ask.clone()
    }
}

/// How the records go to a branch of their own, in words, for a no. Empty where that cannot work or had a no too.
pub(super) fn own_way(f: &Factory, remote: &str, ask: &Ask, url: &str) -> R<String> {
    let at = format!("refs/remotes/{remote}/{OWN_BRANCH}");
    let is_free = f.commit_of(&at)?.is_none() && !notice::said_no_on(f.p, url, OWN_BRANCH);
    if !is_free || !may_take(f, remote, OWN_BRANCH)? {
        return Ok(String::new());
    }
    let more = named(ask, OWN_BRANCH).more();
    let of = [("own", OWN_BRANCH), ("more", &more)];
    Ok(t("sync.first.own", &of))
}

impl First<'_> {
    /// The "no" with the one question: the branch, the address, what goes there, and each answer with its command.
    pub(super) fn question(&self, f: &Factory, ask: &Ask) -> R<Fail> {
        let (p, branch) = (f.p, there(self.up));
        notice::note_asked(
            p,
            self.url,
            branch,
            (ask.state_branch.is_some(), self.moves),
        )?;
        let address = notice::shown_address(self.url);
        let place = t(notice::place_key(p, self.url), &[]);
        let of = [
            ("remote", self.up.remote.as_str()),
            ("address", &address),
            ("branch", branch),
            ("place", &place),
            ("why", self.why),
            ("more", &ask.more()),
        ];
        let own = match self.moves || branch == OWN_BRANCH {
            true => String::new(),
            false => own_way(f, &self.up.remote, ask, self.url)?,
        };
        let no = match self.moves {
            true => t(
                "sync.first.no_move",
                &[("more", &named(ask, branch).more())],
            ),
            false => t("sync.first.no", &[("more", &ask.more()), ("own", &own)]),
        };
        let steps = vec![t("sync.first.ask", &of), t("sync.first.yes", &of), no];
        Ok(refuse_owned(
            t("sync.first.refused", &[]),
            [
                match self.known {
                    Known::Lacks => t("sync.first.lacks", &of[..3]),
                    Known::Unseen => t("sync.first.unseen", &of[..3]),
                    Known::HadNo => t("sync.first.had_no", &of[..3]),
                },
                t("sync.first.because", &of),
                said_of_others(&self.up.remote, self.others),
            ]
            .concat(),
            steps,
            t("sync.first.worked_when", &[]),
        ))
    }
}

impl Run<'_, '_> {
    /// Push the first commit of the state to one of the branches that it may begin on.
    pub(super) fn begin(&mut self, choice: &Choice) -> R<Begun> {
        let urls = notice::push_urls(&self.f, &self.up.remote)?;
        if self.key {
            once::guard(
                &self.f,
                &self.own,
                &self.up,
                &uncommitted(&self.f, &self.own)?,
            )?;
        }
        let mut refused: Vec<(String, String)> = Vec::new();
        let mut first = None;
        for there in &choice.begins {
            let name = match *there == choice.there {
                true => choice.branch.clone(),
                false => there.clone(),
            };
            self.up = leave::on(self.up.remote.clone(), there);
            // One that had a no is passed over.
            let is_shut = |url: &String| notice::said_no_on(self.f.p, url, there);
            if !refused.is_empty() && urls.iter().any(is_shut) {
                continue;
            }
            if !self.ask.waiting && !refused.is_empty() {
                self.may_go_on(choice, &urls, &refused)?;
            }
            let (tip, commit) = self.first_commit(&name)?;
            let went = self.count(&tip, &commit)?;
            if !self.ask.waiting {
                match self.push_first(&name, commit.clone())? {
                    Try::Went => {
                        self.pushed(went, &urls)?;
                        let refused = refused.pop().map(|(_, why)| why);
                        return Ok(Begun {
                            branch: name,
                            refused,
                            is_there: true,
                        });
                    }
                    Try::Refused(why) => refused.push((there.clone(), why)),
                }
            }
            first.get_or_insert((name, self.up.clone(), commit, went));
        }
        let Some((branch, up, commit, went)) = first else {
            return Err(from_key(
                "sync.refuse.no_first",
                &[("remote", &self.up.remote)],
            ));
        };
        self.up = up;
        let is_there = self.f.commit_of(&self.up.tracking)?.is_some() && self.fetch()?.is_some();
        let why = refused.first().map(|(_, why)| why.clone());
        match self.push_waiting(&commit, why.clone()) {
            Ok(()) => {
                self.pushed(went, &urls)?;
                Ok(Begun {
                    branch,
                    refused: None,
                    is_there,
                })
            }
            Err(Fail::Refused(no)) => Err(self.no_place(choice, &refused, &no.because)?),
            Err(broken) => Err(broken),
        }
    }

    /// The branch before took no push, and a yes to that one is none to the next.
    fn may_go_on(&self, choice: &Choice, urls: &[String], refused: &[(String, String)]) -> R<()> {
        let next = there(&self.up).to_string();
        let is_open = |url: &&String| !notice::may_push(self.f.p, url, &next);
        let (Some(url), Some((first, why))) = (urls.iter().find(is_open), refused.last()) else {
            return Ok(());
        };
        let ask = named(&self.ask, &next);
        let first = First {
            url,
            up: &self.up,
            why: &t("sync.why.refused", &[("first", first), ("why", why)]),
            moves: false,
            known: Known::Lacks,
            others: &choice.others,
        };
        Err(first.question(&self.f, &ask)?)
    }

    /// The branches of the session: the one that is checked out and those that the head stands on. Each with the commits that
    /// the remote lacks, which stay here.
    fn of_the_session(&self, choice: &Choice) -> R<Vec<(String, String)>> {
        let mut own: Vec<String> = self.f.current_branch()?.into_iter().collect();
        for name in &choice.under_head {
            if !own.contains(name) {
                own.push(name.clone());
            }
        }
        own.retain(|name| !choice.begins.contains(name));
        let mut can = Vec::new();
        for name in own {
            if may_take(&self.f, &self.up.remote, &name)? {
                can.push(name);
            }
        }
        let with_what_stays = |name: String| {
            let at = format!("refs/remotes/{}/{name}", self.up.remote);
            let at = self.f.commit_of(&at)?;
            let mut words = vec!["log", "--format=%h %s", "HEAD", "--not"];
            words.extend(at.as_deref());
            words.push("--remotes");
            let stay = self.f.must(&words)?;
            let stay = match stay.is_empty() {
                true => String::new(),
                false => t("sync.first.stays", &[("commits", &leave::in_short(&stay)?)]),
            };
            Ok((name, stay))
        };
        can.into_iter().map(with_what_stays).collect()
    }

    /// The first commit for a branch, on top of what the remote has there or, where it has none, of the newest commit here
    /// that it holds. Gives that one too.
    fn first_commit(&mut self, name: &str) -> R<(String, String)> {
        let tip = match self.fetch()? {
            Some(tip) => tip,
            None => self.base_for_a_new_one(name)?,
        };
        gitx::time_for(MOVE_MS)?;
        self.name = Some(name.to_string());
        let commit = match self.key {
            true => self.with_every_log(|run| run.aim_beside(&tip)),
            false => self.aim_beside(&tip),
        }?;
        carry::check_push(&self.f, Some(&tip), &commit)?;
        Ok((tip, commit))
    }

    /// What a branch that the remote lacks begins on: the newest commit here that the remote holds. A remote with no branch
    /// holds none, so the history here goes, when it holds only files of the factory.
    fn base_for_a_new_one(&self, name: &str) -> R<String> {
        if let Some(held) = newest_held(&self.f, &self.up.remote)? {
            return Ok(held);
        }
        let of_the_name = self.f.commit_of(&format!("refs/heads/{name}"))?;
        let Some(base) = of_the_name.or(self.f.commit_of("HEAD")?) else {
            return Err(from_key("sync.refuse.unrelated", &[]));
        };
        if !self.is_empty {
            return Err(from_key("sync.refuse.unrelated", &[]));
        }
        let empty = self.empty()?;
        let is_product = |path: &str| self.own.is_product(path);
        let found = leave::on_it::with_a_product_file(&self.f, (None, &empty), &base, &is_product)?;
        match found.is_empty() {
            true => Ok(base),
            false => Err(self.product_no("sync.refuse.product_fresh", &found, &base, None)?),
        }
    }

    fn push_first(&mut self, name: &str, mut commit: String) -> R<Try> {
        let mut tries = 0;
        loop {
            let was = self.listing()?;
            let was = waiting::refs(&was.stdout).remove(&self.up.merge);
            let why = match self.push_to(&commit)? {
                Try::Went => return Ok(Try::Went),
                Try::Refused(why) => why,
            };
            let seen = self.listing()?;
            let there = waiting::refs(&seen.stdout).remove(&self.up.merge);
            if !seen.ok {
                let of = [("remote", self.up.remote.as_str()), ("why", &why)];
                return Err(from_key("sync.refuse.push", &of));
            }
            let holds = self.f.git(&[
                "merge-base",
                "--is-ancestor",
                &there.clone().unwrap_or_default(),
                &commit,
            ]);
            let moved = there != was || (there.is_some() && !holds?.ok);
            if !moved || tries >= RETRIES {
                return Ok(Try::Refused(why));
            }
            tries += 1;
            commit = self.first_commit(name)?.1;
        }
    }

    /// The "no" when the remote takes none of the branches. It offers the branch of the session, which is never taken unasked.
    fn no_place(&self, choice: &Choice, refused: &[(String, String)], waits: &str) -> R<Fail> {
        let own = self.of_the_session(choice)?;
        let mut said: Vec<String> = Vec::new();
        for (name, why) in refused {
            said.push(t("sync.no_place.one", &[("branch", name), ("why", why)]));
        }
        said.push(waits.to_string());
        let mut steps = vec![t(
            "sync.no_place.right",
            &[
                ("remote", &self.up.remote),
                ("branches", &choice.begins.join(", ")),
            ],
        )];
        for (name, stay) in &own {
            let more = named(&self.ask, name).more();
            let of = [("branch", name.as_str()), ("more", &more), ("stay", stay)];
            steps.push(t("sync.no_place.own", &of));
        }
        steps.push(t("sync.no_place.stay", &[]));
        Ok(refuse_owned(
            t("sync.no_place.refused", &[]),
            t(
                "sync.no_place.because",
                &[("remote", &self.up.remote), ("said", &said.join("\n"))],
            ),
            steps,
            t("sync.no_place.worked_when", &[]),
        ))
    }

    /// The state moved to `branch`: each branch that held it before gets one commit that names the new one, with the logs as
    /// they are now, so that every other machine and every new clone is led there. What is said of this sync stays.
    pub(super) fn tell_the_old(&mut self, olds: &[String], branch: &str) -> R<()> {
        let (report, up, name) = (self.report.clone(), self.up.clone(), self.name.clone());
        let (mut told, mut untold) = (Vec::new(), Vec::new());
        for old in olds {
            self.up = leave::on(up.remote.clone(), old);
            match self.tell_one(branch) {
                Ok(true) => told.push(old.clone()),
                Ok(false) => {}
                Err(Fail::Refused(no)) => untold.push((old.clone(), no.because)),
                Err(broken) => untold.push((old.clone(), broken.to_string())),
            }
        }
        (self.report, self.up, self.name) = (report, up, name);
        self.report.told = told;
        self.report.untold.extend(untold);
        Ok(())
    }

    /// Whether the branch was told now.
    fn tell_one(&mut self, branch: &str) -> R<bool> {
        let Some(tip) = self.fetch()? else {
            return Ok(false);
        };
        // The push goes to every address of the remote. The one that is fetched from holds the state on this branch.
        let (old, remote) = (there(&self.up), &self.up.remote);
        let fetched = notice::fetch_urls(&self.f, remote)?;
        for url in notice::push_urls(&self.f, remote)? {
            let p = self.f.p;
            let had_no = notice::said_no(p, &url) || !fetched.contains(&url);
            if notice::said_no_on(p, &url, old) || (had_no && !notice::may_push(p, &url, old)) {
                let address = notice::shown_address(&url);
                return Err(from_key(
                    "sync.refuse.untold",
                    &[("branch", old), ("address", &address)],
                ));
            }
        }
        // One that says it already was told by another machine.
        if self.f.state_branch_in(&tip)?.as_deref() == Some(branch) {
            return Ok(false);
        }
        self.name = Some(branch.to_string());
        let commit = match self.key {
            true => self.with_every_log(|run| run.aim_beside(&tip)),
            false => self.aim_beside(&tip),
        }?;
        match self.push_to(&commit)? {
            Try::Went => Ok(true),
            Try::Refused(why) => {
                let of = [("remote", self.up.remote.as_str()), ("why", &why)];
                Err(from_key("sync.refuse.push", &of))
            }
        }
    }

    /// One push of this commit to the branch in hand.
    fn push_to(&self, commit: &str) -> R<Try> {
        let spec = format!("{commit}:{}", self.up.merge);
        let words = ["push", "--porcelain", "--no-follow-tags", "--no-signed"];
        let words = [&words[..], &[&self.up.remote, &spec]].concat();
        let pushed = self.f.git_remote(&words)?;
        if pushed.ok {
            self.f.must(&["update-ref", &self.up.tracking, commit])?;
            return Ok(Try::Went);
        }
        let refused = pushed.stdout.lines().filter(|l| l.starts_with('!'));
        let refused = refused.collect::<Vec<_>>().join("\n");
        Ok(Try::Refused(
            format!("{refused}\n{}", pushed.stderr).trim().to_string(),
        ))
    }

    /// The name of the state branch goes to the remote before it is written here. A sync that had nothing else to send pushes
    /// it as a commit of its own on what the remote has. Where the remote takes none, the waiting branch gets it.
    pub(super) fn push_the_name(&mut self, branch: &str) -> R<()> {
        let Some(tip) = self.f.commit_of(&self.up.tracking)? else {
            return Ok(());
        };
        self.name = Some(branch.to_string());
        let commit = self.with_the_name(&tip)?;
        if commit == tip {
            return Ok(());
        }
        self.report.first_push |= !notice::told_before(
            &self.f,
            &self.up,
            &notice::push_urls(&self.f, &self.up.remote)?,
        )?;
        let urls = notice::push_urls(&self.f, &self.up.remote)?;
        let went = self.count(&tip, &commit)?;
        if !self.ask.waiting {
            match self.push_to(&commit)? {
                Try::Went => {
                    self.follow_the_name(&tip, &commit)?;
                    return self.pushed(went, &urls);
                }
                Try::Refused(why) => self.push_waiting(&commit, Some(why))?,
            }
        } else {
            self.push_waiting(&commit, None)?;
        }
        self.pushed(went, &urls)
    }

    /// What is checked out goes along with the commit that names the branch, when it stood where the remote did. Only the
    /// configuration differs, and that is written next.
    fn follow_the_name(&self, was: &str, now: &str) -> R<()> {
        if self.f.commit_of("HEAD")?.as_deref() != Some(was) {
            return Ok(());
        }
        let note = t("sync.commit.message", &[]);
        self.f.must(&[
            "update-ref",
            "-m",
            &["commit", &note].join(": "),
            "HEAD",
            now,
            was,
        ])?;
        let path = self.config_path();
        let blob = self.f.must(&["rev-parse", &format!("{now}:{path}")])?;
        let entry = format!("100644,{blob},{path}");
        self.f
            .must(&["update-index", "--add", "--cacheinfo", &entry])?;
        Ok(())
    }

    /// After the state began on `branch`: what is checked out goes on where it is. A head on no branch with commits that the
    /// branch lacks gets one, so that nothing loses them and no sync sends them. In a workspace, whose files are all the
    /// factory's, a branch that takes no push is left for the one that does. No file changes.
    pub(super) fn go_on_from(&mut self, branch: &str) -> R<()> {
        let Some(head) = self.f.commit_of("HEAD")? else {
            return Ok(());
        };
        let is_on_it = self.f.holds(&self.up.tracking, &head)?;
        match self.f.current_branch()? {
            None if !is_on_it => {
                let name = leave::free_name(&self.f, "HEAD", None)?;
                let note = t("sync.no_branch.note", &[("state", &name)]);
                let at = format!("refs/heads/{name}");
                self.f.must(&["update-ref", "-m", &note, &at, &head, ""])?;
                self.f.must(&["symbolic-ref", "-m", &note, "HEAD", &at])?;
                self.report.kept_on = Some(name);
            }
            Some(now) if self.f.p.workspace && now != branch && is_on_it => {
                let local = format!("refs/heads/{branch}");
                if self.f.commit_of(&local)?.is_none() {
                    self.use_branch(branch)?;
                    self.report.used = None;
                    self.report.moved_from = Some(now);
                }
            }
            _ => {}
        }
        Ok(())
    }
}
