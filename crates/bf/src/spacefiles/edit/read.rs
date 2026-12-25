//! Reading the files of a space without following a link, and how two texts of one differ.

use super::*;

/// What a walk found at a path: a regular file with its size, or anything else with its kind code.
#[derive(Clone, Debug)]
pub(super) enum Found {
    File(u64),
    Odd {
        code: &'static str,
        target: Option<String>,
    },
}

pub(super) fn odd_code(path: &Path, m: &std::fs::Metadata) -> &'static str {
    let ft = m.file_type();
    if ft.is_symlink() {
        match std::fs::metadata(path) {
            Ok(t) if t.is_dir() => "link_folder",
            Ok(_) => "link_file",
            Err(_) => "link_none",
        }
    } else if ft.is_fifo() {
        "fifo"
    } else if ft.is_socket() {
        "socket"
    } else if ft.is_block_device() || ft.is_char_device() {
        "device"
    } else {
        "other"
    }
}

pub(super) fn rel_of(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .map(|r| r.to_string_lossy().replace('\\', "/"))
        .unwrap_or_default()
}

/// The codes of a folder that the walk did not go into: it lies too deep, or it cannot be listed.
pub(super) const NOT_WALKED: [&str; 2] = ["too_deep", "not_listed"];

/// Everything below a folder. A folder that the walk does not go into is an entry of its own, so nothing in it passes unseen.
pub(super) fn walk_entries(root: &Path, dir: &Path, depth: usize, out: &mut Vec<(String, Found)>) {
    let mut stop = |code: &'static str| {
        let found = Found::Odd { code, target: None };
        out.push((rel_of(root, dir), found));
    };
    if depth > 64 {
        return stop(NOT_WALKED[0]);
    }
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
        Err(_) => return stop(NOT_WALKED[1]),
    };
    // A name that is gone by now was taken away meanwhile. Any other one that cannot be looked at must not pass for that.
    let mut is_whole = true;
    let mut known = |e: std::io::Error| is_whole &= e.kind() == std::io::ErrorKind::NotFound;
    let mut all = Vec::new();
    for e in rd {
        let looked = e.and_then(|e| Ok((e.path(), std::fs::symlink_metadata(e.path())?)));
        match looked {
            Ok(found) => all.push(found),
            Err(e) => known(e),
        }
    }
    if !is_whole {
        stop(NOT_WALKED[1]);
    }
    for (path, m) in all {
        let rel = rel_of(root, &path);
        let ft = m.file_type();
        if ft.is_dir() {
            walk_entries(root, &path, depth + 1, out);
        } else if ft.is_file() {
            out.push((rel, Found::File(m.len())));
        } else {
            let target = if ft.is_symlink() {
                std::fs::read_link(&path)
                    .ok()
                    .map(|t| t.to_string_lossy().into_owned())
            } else {
                None
            };
            out.push((
                rel,
                Found::Odd {
                    code: odd_code(&path, &m),
                    target,
                },
            ));
        }
    }
}

/// Read one regular file once, never following a link, up to the cap.
pub(super) fn read_nofollow(path: &Path) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !f.metadata()?.is_file() {
        return Err(std::io::Error::other(strings::t(
            "sweep_core.spacefiles_edit.read_nofollow.1",
            &[],
        )));
    }
    let mut v = Vec::new();
    f.take(READ_CAP).read_to_end(&mut v)?;
    Ok(v)
}

// ---- characters ----

/// Whether a character cannot be seen in a difference. One list for the edit copy, the rules and the notes.
pub fn invisible(c: char) -> bool {
    // The format category (Cf), the line and paragraph separators, the zero-width fillers and the
    // variation selectors: every character a human cannot see in a difference.
    matches!(c,
        '\u{00AD}'
        | '\u{034F}'
        | '\u{0600}'..='\u{0605}'
        | '\u{061C}'
        | '\u{06DD}'
        | '\u{070F}'
        | '\u{0890}'..='\u{0891}'
        | '\u{08E2}'
        | '\u{115F}'..='\u{1160}'
        | '\u{17B4}'..='\u{17B5}'
        | '\u{180B}'..='\u{180F}'
        | '\u{200B}'..='\u{200F}'
        | '\u{2028}'..='\u{202E}'
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}'
        | '\u{FE00}'..='\u{FE0F}'
        | '\u{FEFF}'
        | '\u{FFA0}'
        | '\u{FFF9}'..='\u{FFFB}'
        | '\u{110BD}'
        | '\u{110CD}'
        | '\u{13430}'..='\u{1343F}'
        | '\u{1BCA0}'..='\u{1BCA3}'
        | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E007F}'
        | '\u{E0100}'..='\u{E01EF}')
}

pub(super) fn code_of(c: char) -> String {
    format!("{:04X}", c as u32)
}

/// The first character of a text that a human cannot see in a difference: a control character other than
/// a tab and a line end, or a zero-width or direction-changing character, with its line.
pub(super) fn bad_char(text: &str) -> Option<(usize, char)> {
    for (i, line) in text.split('\n').enumerate() {
        let l = line.strip_suffix('\r').unwrap_or(line);
        for c in l.chars() {
            if (c.is_control() && c != '\t') || invisible(c) {
                return Some((i + 1, c));
            }
        }
    }
    None
}

/// A text with every character a human could not see printed as its code, a tab and a line end as they are.
pub(super) fn escape_text(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c == '\t' || c == '\n' {
                c.to_string()
            } else if c.is_control() || invisible(c) {
                t("cli.put_back.show.char_code", &[("code", &code_of(c))])
            } else {
                c.to_string()
            }
        })
        .collect()
}

// ---- the difference ----

/// The lines that differ between two texts: removed lines with `-` and added lines with `+`, in order.
pub(super) fn line_diff(old: &str, new: &str) -> Vec<(char, String)> {
    let a: Vec<&str> = old.lines().collect();
    let b: Vec<&str> = new.lines().collect();
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf]
    {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];
    let mut out = Vec::new();
    if am.len().saturating_mul(bm.len()) > 4_000_000 {
        out.extend(am.iter().map(|l| ('-', l.to_string())));
        out.extend(bm.iter().map(|l| ('+', l.to_string())));
        return out;
    }
    let (n, m) = (am.len(), bm.len());
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if am[i] == bm[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && am[i] == bm[j] {
            i += 1;
            j += 1;
        } else if j >= m || (i < n && lcs[i + 1][j] >= lcs[i][j + 1]) {
            out.push(('-', am[i].to_string()));
            i += 1;
        } else {
            out.push(('+', bm[j].to_string()));
            j += 1;
        }
    }
    out
}

/// One file of a change.
#[derive(Clone, Debug)]
pub(super) struct Delta {
    pub(super) path: String,
    pub(super) word: &'static str,
    pub(super) old: Option<Vec<u8>>,
    pub(super) new: Option<Vec<u8>>,
    pub(super) old_size: u64,
    pub(super) new_size: u64,
}

pub(super) fn hash_of_change(deltas: &[Delta]) -> String {
    let mut s = String::new();
    for d in deltas {
        let h = d
            .new
            .as_ref()
            .map(|b| util::sha256_hex(b))
            .unwrap_or_default();
        s.push_str(&format!("{}\t{}\t{}\n", d.word, d.path, h));
    }
    util::sha256_hex(s.as_bytes())
}
