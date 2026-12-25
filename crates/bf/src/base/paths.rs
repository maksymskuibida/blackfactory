//! Paths as text: made absolute, with `~` and links followed as the system does.

use std::fs;

/// Lexically normalise a path: resolve `.` and `..` without touching the disk.
pub(crate) fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for seg in path.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    format!("/{}", parts.join("/"))
}

/// What follows the account's own name in `~NAME` and `~NAME/x`. The account database is asked only for such a word.
pub(crate) fn below_the_named_home(p: &str) -> Option<&str> {
    let named = p.strip_prefix('~')?;
    if !named.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let (name, rest) = named.split_once('/').unwrap_or((named, ""));
    (super::home::account_name()? == name).then_some(rest)
}

pub(crate) fn expand_home(p: &str) -> String {
    let rest = if p == "~" || p == "$HOME" {
        Some("")
    } else {
        p.strip_prefix("~/")
            .or_else(|| p.strip_prefix("$HOME/"))
            .or_else(|| below_the_named_home(p))
    };
    let Some(r) = rest else {
        return p.to_string();
    };
    // The account database is asked only for a path that names the home.
    let home = super::home::account_home()
        .map(|h| h.to_string_lossy().to_string())
        .unwrap_or_default();
    if r.is_empty() {
        home
    } else {
        format!("{home}/{r}")
    }
}

/// An absolute path with `~` read as the home, and with its `.` and `..` parts still in it: the links are
/// followed before a `..` is taken, as the system does.
pub(crate) fn absolutize(p: &str, cwd: &str) -> String {
    let p = expand_home(p);
    if p.starts_with('/') {
        p
    } else {
        format!("{cwd}/{p}")
    }
}

/// How many links in a row are followed before the path is judged where it stands.
const LINK_BOUND: usize = 40;

/// Walk a path from the root, part by part, reading each link as it is met (an unresolved one too). A
/// `..` takes the parent of what has been resolved so far, not of the words before it, so
/// `link/../x` is the parent of the link's target. A relative target is taken from the folder that
/// holds the link. Stops after `LINK_BOUND` links and then takes the rest as it stands.
fn follow_links(path: &str) -> String {
    let mut stack: Vec<String> = Vec::new();
    let mut pending: std::collections::VecDeque<String> =
        path.split('/').map(|s| s.to_string()).collect();
    let mut links = 0;
    while let Some(seg) = pending.pop_front() {
        match seg.as_str() {
            "" | "." => {}
            ".." => {
                stack.pop();
            }
            _ => {
                stack.push(seg);
                let cur = format!("/{}", stack.join("/"));
                let is_link = crate::missing::symlink_metadata(&cur)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false);
                if !is_link {
                    continue;
                }
                let Ok(t) = fs::read_link(&cur) else { continue };
                links += 1;
                if links > LINK_BOUND {
                    break;
                }
                stack.pop();
                let t = t.to_string_lossy().to_string();
                if t.starts_with('/') {
                    stack.clear();
                }
                for part in t.split('/').rev() {
                    pending.push_front(part.to_string());
                }
            }
        }
    }
    // What is left after the bound is taken lexically.
    let rest: Vec<String> = pending.into_iter().collect();
    let mut all = format!("/{}", stack.join("/"));
    if !rest.is_empty() {
        all.push('/');
        all.push_str(&rest.join("/"));
    }
    normalize(&all)
}

/// Absolute, normalised, and with symlinks followed, an unresolved one included.
pub(crate) fn resolve(p: &str, cwd: &str) -> String {
    let lex = follow_links(&absolutize(p, cwd));
    let mut base = lex.clone();
    let mut rest: Vec<String> = Vec::new();
    loop {
        if let Ok(c) = crate::missing::canonicalize(&base) {
            let mut out = c.to_string_lossy().to_string();
            for r in rest.iter().rev() {
                out.push('/');
                out.push_str(r);
            }
            return normalize(&out);
        }
        match base.rfind('/') {
            Some(0) | None => return lex,
            Some(i) => {
                rest.push(base[i + 1..].to_string());
                base.truncate(i);
            }
        }
    }
}
