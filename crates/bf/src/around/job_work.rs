//! The jobs whose work a commit does not hold: their branch stands at a commit that is not contained in it. It names them
//! and stops nothing.

use crate::around::job_branch::{branches, sides_of};
use crate::flow::decide::Content;
use crate::gitx;
use crate::jobs;
use crate::store::Project;
use crate::strings::t;

/// What the branches of the jobs say, one sentence for each.
#[derive(Default)]
pub struct Work {
    /// Those that no commit of the contents holds.
    pub lacks: Vec<String>,
    /// Those whose branch is known in no repository here, such as one that was deleted after its merge.
    pub unknown: Vec<String>,
}

/// Every job of the intent, open or closed, against the commits of some contents with the same files.
pub fn of(p: &Project, on: &[&Content]) -> Work {
    let mut out = Work::default();
    let all = jobs::list(p).0;
    let lines = |j: &jobs::Job| match branches(j.head.branch.as_ref()) {
        // It stops nothing, so the word of the worker is good enough where the job names none.
        none if none.is_empty() => branches(j.handback.as_ref().and_then(|h| h.branch.as_ref())),
        some => some,
    };
    for j in &all {
        let job = &j.name;
        for branch in &lines(j) {
            let mut is_known = false;
            for repo in &p.repos {
                let Some((_, local, fetched)) = sides_of(&repo.path, branch) else {
                    continue;
                };
                is_known = true;
                let commits = on.iter().flat_map(|c| &c.repos);
                let commits: Vec<_> = commits.filter(|r| r.repo == repo.name).collect();
                let is_held = |tip: &String| {
                    let mut commits = commits.iter();
                    commits.any(|r| gitx::is_ancestor(&repo.path, tip, &r.commit))
                };
                if commits.is_empty() || local.iter().chain(&fetched).all(is_held) {
                    continue;
                }
                let of = [
                    ("job", job.as_str()),
                    ("branch", branch),
                    ("repo", &repo.name),
                ];
                out.lacks.push(t("around.job_work.lacks", &of));
            }
            if !is_known {
                let of = [("job", job.as_str()), ("branch", branch)];
                out.unknown.push(t("around.job_work.unknown", &of));
            }
        }
    }
    out
}

/// For a gate and its page: what cannot be judged is named too.
pub fn for_a_gate(p: &Project, on: &[&Content]) -> Vec<String> {
    let work = of(p, on);
    [work.lacks, work.unknown].concat()
}
