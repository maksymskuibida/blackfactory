//! The names that `mktemp` makes.

use super::programs::long_option;

/// The names a line sets from `mktemp` (`T=$(mktemp -d)`, ``T=`mktemp` ``, with or without a template).
pub(super) fn mktemp_names(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    for pat in ["=$(mktemp", "=`mktemp", "=\"$(mktemp"] {
        let mut from = 0;
        while let Some(at) = cmd[from..].find(pat) {
            let end = from + at;
            let name: String = cmd[..end]
                .chars()
                .rev()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            if !name.is_empty() {
                out.push(name);
            }
            from = end + pat.len();
        }
    }
    out
}

/// The long options of `mktemp` (GNU, and the newer BSD).
const MKTEMP_LONG: &[&str] = &[
    "--directory",
    "--dry-run",
    "--quiet",
    "--suffix",
    "--tmpdir",
    "--help",
    "--version",
];

/// The temporary folder as a word the guard reads: the value of `TMPDIR` when the command line assigns
/// it, else the session's own temporary folder.
fn mktemp_tmp_word() -> String {
    let own = std::env::var("TMPDIR")
        .ok()
        .map(|t| t.trim_end_matches('/').to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "/tmp".to_string());
    format!("${{TMPDIR:-{own}}}")
}

/// One reading of the words of `mktemp`: the paths it makes (the folder joined with the template), none
/// where a word cannot be read. GNU reads `-t` as a flag; BSD reads it with a value, the prefix of a name.
fn mktemp_reading(args: &[String], bsd_t: bool) -> Vec<String> {
    let mut dirs: Vec<String> = Vec::new();
    let mut use_tmp = false;
    let mut suffix = String::new();
    let mut prefix: Option<String> = None;
    let mut templates: Vec<String> = Vec::new();
    let mut ended = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if ended || a == "-" || !a.starts_with('-') {
            templates.push(a.clone());
            continue;
        }
        if !templates.is_empty() {
            return Vec::new();
        }
        if a == "--" {
            ended = true;
            continue;
        }
        if a.starts_with("--") {
            let (name, val) = match a.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (a.as_str(), None),
            };
            let exact = MKTEMP_LONG.iter().copied().find(|f| *f == name);
            let hits: Vec<&str> = MKTEMP_LONG
                .iter()
                .copied()
                .filter(|f| long_option(name, f, 3))
                .collect();
            let one = match (exact, hits.as_slice()) {
                (Some(e), _) => e,
                (None, [h]) => h,
                (None, []) => return Vec::new(),
                _ => return Vec::new(),
            };
            match one {
                "--suffix" => {
                    let v = match val {
                        Some(v) => v.to_string(),
                        None => {
                            i += 1;
                            match args.get(i - 1) {
                                Some(v) => v.clone(),
                                None => return Vec::new(),
                            }
                        }
                    };
                    suffix = v;
                }
                "--tmpdir" => match val {
                    None | Some("") => use_tmp = true,
                    Some(d) => dirs.push(d.to_string()),
                },
                _ => {
                    if val.is_some() {
                        return Vec::new();
                    }
                }
            }
            continue;
        }
        let body = &a[1..];
        for (k, c) in body.char_indices() {
            let rest = &body[k + c.len_utf8()..];
            match c {
                'd' | 'u' | 'q' => {}
                'p' | 't' if c == 'p' || bsd_t => {
                    let v = if rest.is_empty() {
                        i += 1;
                        match args.get(i - 1) {
                            Some(v) => v.clone(),
                            None => return Vec::new(),
                        }
                    } else {
                        rest.to_string()
                    };
                    if c == 'p' {
                        if v.is_empty() {
                            use_tmp = true;
                        } else {
                            dirs.push(v);
                        }
                    } else {
                        use_tmp = true;
                        prefix = Some(v);
                    }
                    break;
                }
                't' => use_tmp = true,
                _ => return Vec::new(),
            }
        }
    }
    // BSD with `-t prefix`: the prefix file is made in the temporary folder (and in DIR), but the template
    // words are made in the current folder, as typed.
    let mut here: Vec<String> = Vec::new();
    let mut names: Vec<String> = templates.clone();
    if let Some(pf) = &prefix {
        here = std::mem::take(&mut names);
        names.push(format!("{pf}.XXXXXXXX"));
    }
    if names.is_empty() && here.is_empty() {
        names.push("tmp.XXXXXXXXXX".to_string());
    }
    let mut places: Vec<String> = dirs;
    if use_tmp {
        places.push(mktemp_tmp_word());
    } else if places.is_empty() {
        places.push(if templates.is_empty() {
            mktemp_tmp_word()
        } else {
            String::new()
        });
    }
    let mut out: Vec<String> = Vec::new();
    for n in &here {
        let t = format!("{n}{suffix}");
        if !out.contains(&t) {
            out.push(t);
        }
    }
    for place in &places {
        for n in &names {
            let n = format!("{n}{suffix}");
            let t = if n.starts_with('/') || place.is_empty() {
                n
            } else {
                format!("{}/{n}", place.trim_end_matches('/'))
            };
            if !out.contains(&t) {
                out.push(t);
            }
        }
    }
    out
}

/// The new files `mktemp` makes in either reading (GNU and BSD), each judged by where it lands, never the folder it
/// makes them in.
pub(super) fn mktemp_targets(args: &[String]) -> Vec<String> {
    let mut out = mktemp_reading(args, false);
    for t in mktemp_reading(args, true) {
        if !out.contains(&t) {
            out.push(t);
        }
    }
    out
}
