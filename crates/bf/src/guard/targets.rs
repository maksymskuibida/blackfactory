//! One target path against the closed places.

use super::braces::brace_expand;
use super::engine_calls::tokens;
use super::on_disk::{closed_folders, matches_nothing_closed};
use super::patterns::{literalize, pattern_segments, seg_matches, seg_tokens, Tok};
use super::places::{
    forbidden_abs, in_state_or_base, in_transcripts, is_protected_abs, lookalike_of_closed,
    outside_places, protected_roots, under, worktree_copies,
};
use super::refusals::{No, Reach};
use super::variables::subst_vars;
use crate::base::paths::{below_the_named_home, expand_home, resolve};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// The refusal of a word that names the state folder or a lock, however its braces and globs spell it.
pub(super) fn word_path_denial(table: &Value, w: &str, dir_str: &str) -> Option<No> {
    tokens(w)
        .iter()
        .any(|t| (t.contains('/') || t == "~") && in_state_or_base(table, &resolve(t, dir_str)))
        .then_some(No::StateFolder)
}

pub(super) fn is_home_form(t: &str) -> bool {
    t == "~"
        || t.starts_with("~/")
        || t == "$HOME"
        || t.starts_with("$HOME/")
        || below_the_named_home(t).is_some()
}

/// A path as a command gives it, resolved from the folder it runs in. `None` when it cannot be known:
/// the path or the folder is built at run time.
pub(super) fn target_abs(t: &str, dir: &Option<String>) -> Option<String> {
    let dynamic = (t.contains('$') && !is_home_form(t)) || t.contains('`');
    if dynamic {
        return None;
    }
    let relative = !(t.starts_with('/') || is_home_form(t));
    match dir {
        Some(d) => Some(resolve(t, d)),
        None if !relative => Some(resolve(t, "/")),
        None => None,
    }
}

/// The protected place of the project that lies below `abs`, when `abs` is a folder above it. A target
/// that is such a folder takes the protected place with it.
pub(super) fn covers_protected(table: &Value, abs: &str) -> Option<String> {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let base = abs.trim_end_matches('/');
    let covered = |places: Vec<String>| {
        places
            .into_iter()
            .find(|p| p.len() > base.len() && under(p, base).is_some_and(|r| !r.is_empty()))
    };
    if let Some(hit) = covered(outside_places(table)) {
        return Some(hit);
    }
    if root.is_empty() {
        return None;
    }
    // A name below the project that only looks like an ASCII one can be a protected folder on a volume
    // that folds case: it covers one as well.
    if under(base, root).is_some_and(lookalike_of_closed) {
        return Some(format!("{root}/.claude"));
    }
    covered(places_of_the_project(table, root, base))
}

/// The project itself and its closed places, with those of a linked checkout for a target inside it.
fn places_of_the_project(table: &Value, root: &str, base: &str) -> Vec<String> {
    let mut places = vec![root.to_string()];
    for e in table["protected"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
    {
        places.push(format!("{root}/{}", e.trim_end_matches('/')));
    }
    // The same places of a linked checkout, for a target inside it only: removing a whole linked checkout
    // takes nothing the engine reads.
    for c in worktree_copies(table) {
        if under(base, &c).is_some_and(|r| !r.is_empty()) {
            places.extend(
                crate::store::layout::engine_places(Path::new(&c))
                    .iter()
                    .map(|e| format!("{c}/{}", e.trim_end_matches('/'))),
            );
        }
    }
    places
}

/// Whether a checkout of `abs` that leaves out these paths leaves out every closed place below it. Git tells the case of a
/// name apart, so it is told apart here. The engine keeps `.bf` out of git, so no checkout writes there.
pub(super) fn leaves_closed_out(table: &Value, abs: &str, left_out: &[String]) -> bool {
    let root = table["root"].as_str().unwrap_or("").trim_end_matches('/');
    let base = abs.trim_end_matches('/');
    let holds = |above: &str, p: &str| {
        p.strip_prefix(above)
            .is_some_and(|r| r.is_empty() || r.starts_with('/'))
    };
    if root.is_empty() || left_out.is_empty() {
        return false;
    }
    let mut tops = worktree_copies(table);
    tops.push(root.to_string());
    let Some(top) = tops.into_iter().find(|t| holds(t, base)) else {
        return false;
    };
    let mut places = places_of_the_project(table, root, base);
    places.extend(closed_folders(&top));
    let private = crate::store::layout::workspace_bf(Path::new(&top));
    places
        .iter()
        .filter(|p| p.len() > base.len() && holds(base, p) && Path::new(p) != private)
        .all(|p| left_out.iter().any(|l| holds(l, p)))
}

/// Judge a path a command writes or deletes: where it lands decides, never the words. Gives the
/// resolved path when it is allowed and known.
///
/// A target that holds a variable assigned in the same line is read with the value; one that holds a
/// brace is read as each of its alternatives; one that holds a glob or a command substitution is read
/// as a pattern and refused when it could land in a protected place. Each path that is allowed comes
/// back with `None` when it is exact, or with the whole pattern when it is one (the path then is the
/// folder before its first wildcard).
///
/// `on_disk` tells that the command only touches files that are there when the shell reads its words, so a pattern is
/// judged by what it matches now.
pub(super) fn judge_target(
    table: &Value,
    t: &str,
    dir: &Option<String>,
    part: &str,
    (reach, on_disk): (Reach, bool),
    vars: &[HashMap<String, String>],
) -> Result<Vec<(String, Option<String>)>, No> {
    let mut out = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for v in vars {
        let t = subst_vars(t, v);
        if seen.contains(&t) {
            continue;
        }
        for alt in brace_expand(&t) {
            out.extend(judge_alt(table, &alt, dir, part, (reach, on_disk))?);
        }
        seen.push(t);
    }
    Ok(out)
}

fn judge_alt(
    table: &Value,
    t: &str,
    dir: &Option<String>,
    part: &str,
    (reach, on_disk): (Reach, bool),
) -> Result<Vec<(String, Option<String>)>, No> {
    let t = &expand_home(t);
    // A folder reached by `cd fac*` is a pattern too: what is written relative to it is a pattern.
    let dir_glob = !t.starts_with('/')
        && dir
            .as_deref()
            .is_some_and(|d| d.chars().any(|c| matches!(c, '*' | '?' | '[')));
    let has_glob = dir_glob || t.chars().any(|c| matches!(c, '*' | '?' | '['));
    let has_subst = t.contains("$(..)") || t.contains("`..`");
    if has_glob || has_subst {
        let relative = !t.starts_with('/');
        let abs_pattern = match (relative, dir) {
            (false, _) => t.to_string(),
            (true, Some(d)) => format!("{d}/{t}"),
            (true, None) => return Ok(vec![]),
        };
        let segs = pattern_segments(&abs_pattern);
        // A word that is nothing but a substitution or a variable is a path built at run time; it
        // passes unless it names a protected folder, as before.
        if !t.contains('/') && !has_glob && seg_tokens(t).iter().all(|k| matches!(k, Tok::Dyn)) {
            return Ok(vec![]);
        }
        // A command substitution that is the whole first segment stands for a path of its own.
        let first_free = relative
            && t.split('/')
                .next()
                .map(|s| seg_tokens(s).iter().all(|k| matches!(k, Tok::Dyn)) && !s.is_empty())
                .unwrap_or(false);
        let own_segs: &[String] = if first_free {
            &segs[pattern_segments(dir.as_deref().unwrap_or("")).len()..]
        } else {
            &segs
        };
        // What begins with a variable that the line does not set is not known, so it runs. A substitution is not known
        // either, but the words after it can name a closed place of the project in full (`$(pwd)/factory/log`).
        let first_is_subst = first_free
            && t.split('/')
                .next()
                .is_some_and(|s| s.contains("$(..)") || s.contains("`..`"));
        let hit = if !first_free {
            could_land(table, &segs)
        } else if first_is_subst {
            let at = segs.len() - own_segs.len();
            names_closed_place(table, &segs[..at], own_segs.get(1..).unwrap_or(&[]))
        } else {
            None
        };
        let hit = hit.filter(|_| {
            !(on_disk
                && !has_subst
                && !first_free
                && !lands_outside(table, &segs)
                && matches_nothing_closed(table, &abs_pattern))
        });
        if let Some(hit) = hit {
            return Err(No::Pattern {
                target: t.to_string(),
                part: part.to_string(),
                hit,
            });
        }
        let mut prefix = String::new();
        for s in &segs {
            if seg_tokens(s).iter().any(|k| !matches!(k, Tok::Lit(_))) {
                break;
            }
            prefix.push('/');
            prefix.push_str(s);
        }
        let prefix = if first_free { String::new() } else { prefix };
        return Ok(if prefix.is_empty() {
            vec![]
        } else {
            vec![(resolve(&prefix, "/"), Some(abs_pattern.clone()))]
        });
    }
    match target_abs(t, dir) {
        Some(abs) => {
            if in_state_or_base(table, &abs) {
                return Err(No::StateFolder);
            }
            if in_transcripts(table, &abs) {
                return Err(No::HarnessFolder);
            }
            if is_protected_abs(table, &abs) {
                return Err(No::ClosedPath {
                    abs,
                    part: part.to_string(),
                    reach,
                });
            }
            Ok(vec![(abs, None)])
        }
        // Where the path cannot be known, the one flow lets the command run.
        None => Ok(vec![]),
    }
}

/// Could the pattern (the segments of an absolute path) name a path in a protected place? Gives the protected
/// place.
fn could_land(table: &Value, segs: &[String]) -> Option<String> {
    could_land_in(table, segs, protected_roots(table))
}

/// The same for the closed places outside the project: the state folder and the harness's folders.
fn lands_outside(table: &Value, segs: &[String]) -> bool {
    let top = table["root"].as_str().unwrap_or("");
    let mut places = protected_roots(table);
    places.retain(|p| under(p, top).is_none());
    could_land_in(table, segs, places).is_some()
}

fn could_land_in(table: &Value, segs: &[String], places: Vec<String>) -> Option<String> {
    for root in places {
        let r = pattern_segments(&root);
        let n = r.len();
        if n == 0 {
            continue;
        }
        if segs.len() >= n && (0..n).all(|k| seg_matches(&segs[k], &r[k])) {
            let mut concrete = r.clone();
            concrete.extend(segs[n..].iter().map(|s| literalize(s)));
            if forbidden_abs(table, &format!("/{}", concrete.join("/"))) {
                return Some(root);
            }
        }
        if wildcard_takes_along(table, segs, &r) {
            return Some(root);
        }
    }
    None
}

/// The closed place of the project that the segments after an unknown first one name in plain words: from the
/// project's folder on, or from a folder in `dir` that the first one stands for (`$(echo factory)/log`).
fn names_closed_place(table: &Value, dir: &[String], segs: &[String]) -> Option<String> {
    let top = pattern_segments(table["root"].as_str().unwrap_or(""));
    let covers =
        |rest: Option<&[String]>| rest.is_some_and(|r| !r.is_empty() && segs.starts_with(r));
    protected_roots(table).into_iter().find(|root| {
        let r = pattern_segments(root);
        !top.is_empty()
            && r.starts_with(&top)
            && (covers(r.get(top.len()..))
                || (r.starts_with(dir) && covers(r.get(dir.len() + 1..))))
    })
}

/// Whether a pattern ends in a wildcard that can name a folder above the closed place `r` of the project
/// (`rm -rf fact*` takes `factory/log` along). The one flow closes folders below `factory/`, not `factory/`
/// itself, so a match on the folder above has to count.
fn wildcard_takes_along(table: &Value, segs: &[String], r: &[String]) -> bool {
    let top = pattern_segments(table["root"].as_str().unwrap_or(""));
    let Some(last) = segs.last() else {
        return false;
    };
    !top.is_empty()
        && r.starts_with(&top)
        && segs.len() > top.len()
        && segs.len() < r.len()
        && seg_tokens(last).iter().any(|k| !matches!(k, Tok::Lit(_)))
        && (0..segs.len()).all(|k| seg_matches(&segs[k], &r[k]))
}
