//! The texts of the compile cache that other commands print: the line of variables of a unit's
//! builder (R-76 acceptance 14) and the lines of `bf doctor` (acceptance 13). Every text is a strings key.

use super::{builder_paths_in, doctor_facts_in};
use crate::store::Project;
use std::path::{Path, PathBuf};

/// The longest socket path a Unix socket takes, as the checks' server holds it.
const SOCKET_MAX: usize = 100;

/// A word of a shell line: plain when it holds only safe characters, else in single quotes.
fn word(v: &str) -> String {
    if !v.is_empty()
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || "/._-+=:,@%".contains(c))
    {
        v.to_string()
    } else {
        format!("'{}'", v.replace('\'', "'\\''"))
    }
}

/// The one line of variables with which `unit`'s builder runs cargo, or nothing when the cache cannot
/// be used (a program that is not usable, no home, a part that is a link, not one intent, a socket path
/// that is too long).
pub fn builder_line_in(p: &Project, home: Option<&Path>, unit: &str) -> Option<String> {
    let b = builder_paths_in(p, home, unit).ok()?;
    if b.socket.as_os_str().len() > SOCKET_MAX {
        return None;
    }
    let s = |x: &Path| word(&x.to_string_lossy());
    Some(format!(
        "RUSTC_WRAPPER={} RUSTC_WORKSPACE_WRAPPER= SCCACHE_DIR={} SCCACHE_SERVER_UDS={} SCCACHE_CONF=/dev/null SCCACHE_CACHED_CONF=/dev/null SCCACHE_CACHE_SIZE=10G SCCACHE_IDLE_TIMEOUT=600 SCCACHE_IGNORE_SERVER_IO_ERROR=1",
        word(&p.policy.exec.compile_cache),
        s(&b.units),
        s(&b.socket)
    ))
}

/// The block of a unit's builder brief, or nothing.
pub fn builder_block_in(p: &Project, home: Option<&Path>, unit: &str) -> String {
    let Some(line) = builder_line_in(p, home, unit) else {
        return String::new();
    };
    format!(
        "## {}\n\n{}\n\n```\n{}\n```\n\n",
        crate::strings::t("run.brief.compile_cache.title", &[]),
        crate::strings::t("run.brief.compile_cache.intro", &[]),
        line
    )
}

/// The block for `unit`'s builder, with the account's home.
pub fn builder_block(p: &Project, unit: &str) -> String {
    builder_block_in(p, crate::session::home::account_home().as_deref(), unit)
}

fn t(key: &str, values: &[(&str, &str)]) -> String {
    crate::strings::t(&format!("cli.compile_cache.doctor.{key}"), values)
}

fn list(v: &[String]) -> String {
    if v.is_empty() {
        t("none", &[])
    } else {
        v.join(", ")
    }
}

/// The cargo config files that set a wrapper or a compiler: `(file, key, value)`.
pub fn cargo_wrappers(p: &Project, home: Option<&Path>) -> Vec<(PathBuf, String, String)> {
    let mut files: Vec<PathBuf> = Vec::new();
    if let Some(h) = home {
        for n in ["config.toml", "config"] {
            files.push(h.join(".cargo").join(n));
        }
    }
    for dir in p.root.ancestors() {
        for n in ["config.toml", "config"] {
            let f = dir.join(".cargo").join(n);
            if !files.contains(&f) {
                files.push(f);
            }
        }
    }
    let mut out = Vec::new();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let Ok(v) = toml::from_str::<toml::Value>(&text) else {
            continue;
        };
        for key in ["rustc-wrapper", "rustc-workspace-wrapper", "rustc"] {
            if let Some(val) = v
                .get("build")
                .and_then(|b| b.get(key))
                .and_then(|x| x.as_str())
            {
                if !val.is_empty() {
                    out.push((f.clone(), format!("build.{key}"), val.to_string()));
                }
            }
        }
    }
    out
}

/// The lines of `bf doctor` for the compile cache, as (name, text).
pub fn doctor_lines_in(p: &Project, home: Option<&Path>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let f = doctor_facts_in(p, home);
    let name = "compile cache".to_string();
    if f.program.is_empty() {
        out.push((name.clone(), t("off", &[])));
    } else {
        match &f.state {
            Ok(paths) => {
                out.push((
                    name.clone(),
                    t(
                        "on",
                        &[
                            ("program", &f.program),
                            ("folder", &paths.folder.to_string_lossy()),
                            ("size", &f.size.to_string()),
                        ],
                    ),
                ));
                out.push((name.clone(), t("servers", &[("list", &list(&f.servers))])));
                out.push((name.clone(), t("sockets", &[("list", &list(&f.sockets))])));
                out.push((name.clone(), t("who", &[])));
                out.push((name.clone(), t("clear", &[])));
            }
            Err(why) => out.push((
                name.clone(),
                t("unusable", &[("program", &f.program), ("why", why)]),
            )),
        }
    }
    for e in &p.policy.exec.env {
        if crate::evidence::wrapper_name(e) {
            out.push((name.clone(), t("env_entry", &[("name", e)])));
        }
    }
    for (file, key, value) in cargo_wrappers(p, home) {
        out.push((
            name.clone(),
            t(
                "cargo_wrapper",
                &[
                    ("key", &key),
                    ("value", &value),
                    ("file", &file.to_string_lossy()),
                ],
            ),
        ));
    }
    out
}
