//! What `tar`, `unzip` and the like write.

use super::programs::{attached, is_flag};

/// The paths `tar` writes: the folder an archive is unpacked into (the working directory unless `-C`
/// says otherwise) and each member named, or the archive it creates.
pub(super) fn tar_targets(args: &[String]) -> Vec<String> {
    let (mode, dir, archive, members) = tar_parse(args);
    let mut out = Vec::new();
    match mode {
        Some('x') => {
            let base = dir.unwrap_or_else(|| ".".to_string());
            for m in members {
                out.push(format!("{}/{}", base.trim_end_matches('/'), m));
            }
            out.push(base);
        }
        Some(_) => {
            if let Some(a) = archive.filter(|a| a != "-") {
                out.push(a);
            }
        }
        None => out.extend(dir),
    }
    out
}

/// Does this command unpack an archive and name no member? Then what lands is whatever the archive
/// holds, and the guard cannot judge it against a unit's file scope.
pub(super) fn unpacks_unnamed(prog: &str, args: &[String]) -> bool {
    match prog {
        "tar" | "bsdtar" | "gtar" => {
            let (mode, _, _, members) = tar_parse(args);
            mode == Some('x') && members.is_empty()
        }
        "unzip" => {
            let listing = args.iter().any(|a| {
                is_flag(a)
                    && a[1..]
                        .chars()
                        .all(|c| matches!(c, 'l' | 'p' | 't' | 'v' | 'z'))
            });
            let mut positional = 0;
            let mut skip = false;
            for a in args {
                if skip {
                    skip = false;
                } else if a == "-d" {
                    skip = true;
                } else if a == "-x" {
                    break;
                } else if !is_flag(a) {
                    positional += 1;
                }
            }
            !listing && positional <= 1
        }
        "7z" | "7za" => {
            let plain = args.iter().filter(|a| !is_flag(a));
            matches!(args.first().map(String::as_str), Some("x" | "e")) && plain.count() <= 2
        }
        _ => false,
    }
}

/// The folder an unpack names for itself (`-C`, `-d`); `None` when it unpacks where it stands.
pub(super) fn unpack_dir(prog: &str, args: &[String]) -> Option<String> {
    match prog {
        "unzip" => args.windows(2).find(|w| w[0] == "-d").map(|w| w[1].clone()),
        "7z" | "7za" => args
            .iter()
            .find_map(|a| a.strip_prefix("-o"))
            .filter(|d| !d.is_empty())
            .map(str::to_string),
        _ => tar_parse(args).1,
    }
}

pub(super) fn tar_parse(
    args: &[String],
) -> (Option<char>, Option<String>, Option<String>, Vec<String>) {
    let mut dir: Option<String> = None;
    let mut archive: Option<String> = None;
    let mut mode: Option<char> = None;
    let mut members: Vec<String> = Vec::new();
    let mut i = 0;
    let mut first = true;
    let set_mode = |m: &mut Option<char>, letters: &str| {
        for c in letters.chars() {
            if m.is_none() && matches!(c, 'x' | 'c' | 'r' | 'u') {
                *m = Some(c);
            }
        }
    };
    while i < args.len() {
        let a = args[i].as_str();
        if a == "-C" || a == "--directory" {
            dir = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(d) = a.strip_prefix("--directory=") {
            dir = Some(d.to_string());
            i += 1;
        } else if a == "--file" {
            archive = args.get(i + 1).cloned();
            i += 2;
        } else if let Some(f) = a.strip_prefix("--file=") {
            archive = Some(f.to_string());
            i += 1;
        } else if a.starts_with("--") {
            match a {
                "--extract" | "--get" => set_mode(&mut mode, "x"),
                "--create" => set_mode(&mut mode, "c"),
                "--append" | "--update" => set_mode(&mut mode, "r"),
                _ => {}
            }
            i += 1;
        } else if let Some((letters, letter, value)) =
            a.strip_prefix('-').and_then(|_| attached(a, &['f', 'C']))
        {
            // The rest of the word is the value (`-cf-`, `-czf/tmp/a.tgz`, `-C/tmp`).
            set_mode(&mut mode, letters);
            match letter {
                'f' => archive = Some(value.to_string()),
                _ => dir = Some(value.to_string()),
            }
            i += 1;
        } else if (a.starts_with('-') && a.len() > 1) || (first && !a.is_empty()) {
            // A bundle of letters (`-xzf`, or `xzf` without the dash as the first word).
            let letters = a.trim_start_matches('-');
            set_mode(&mut mode, letters);
            if letters.contains('f') {
                archive = args.get(i + 1).cloned();
                i += 2;
            } else if letters.ends_with('C') {
                dir = args.get(i + 1).cloned();
                i += 2;
            } else {
                i += 1;
            }
        } else {
            members.push(a.to_string());
            i += 1;
        }
        first = false;
    }
    (mode, dir, archive, members)
}

/// The paths `unzip` writes: the folder given with `-d`, or the working directory, and each member named.
pub(super) fn unzip_targets(prog: &str, args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut dir: Option<String> = None;
    let mut positional: Vec<&String> = Vec::new();
    let mut listing = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if prog == "unzip" && a == "-d" {
            dir = it.next().cloned();
        } else if let Some(d) = a
            .strip_prefix("-o")
            .filter(|_| prog != "unzip" && a.len() > 2)
        {
            dir = Some(d.to_string());
        } else if prog == "unzip" && a == "-x" {
            break;
        } else if is_flag(a) {
            if a[1..]
                .chars()
                .all(|c| matches!(c, 'l' | 'p' | 't' | 'v' | 'z'))
            {
                listing = true;
            }
        } else {
            positional.push(a);
        }
    }
    if listing || (prog != "unzip" && positional.first().map(|s| s.as_str()) != Some("x")) {
        return out;
    }
    let base = dir.unwrap_or_else(|| ".".to_string());
    if prog == "unzip" {
        for m in positional.iter().skip(1) {
            out.push(format!("{}/{}", base.trim_end_matches('/'), m));
        }
    }
    out.push(base);
    out
}
