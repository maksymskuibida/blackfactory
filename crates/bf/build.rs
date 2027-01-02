//! Two jobs. It lists every test file in `tests/` so that they build into one test program
//! (`tests/all.rs`), and it merges `strings/en/*.toml` into one sorted table that the binary holds.
//! The build fails, naming the key, for a doubled key, an empty text, a broken alias,
//! a malformed named place and a named place that a caller does not fill. `{{` and `}}` write a
//! literal brace. It also lists the files the harness installer puts in a project's `.claude` folder, with
//! a hash of each, for `bf harness check`; the build fails, naming the file, when one is missing. It records the
//! commit the build is made from and whether the working tree had changes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    println!("cargo:rerun-if-changed=tests");
    println!("cargo:rerun-if-changed=strings");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=build.rs");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    test_modules(&manifest, &out_dir);
    strings_table(&manifest, &out_dir);
    adapter_data(&manifest, &out_dir);
    harness_data(&manifest, &out_dir);
    build_identity(&manifest);
}

/// The commit this build is made from, for `bf --version` and `bf cloud setup`: `BF_BUILD_COMMIT`, empty where the
/// source folder is not this repository's checkout or git does not run. `BF_BUILD_CHANGED` is `1` when the working
/// tree was not clean.
fn build_identity(manifest: &Path) {
    let git = |args: &[&str]| -> Option<String> {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(manifest)
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    };
    let mut commit = String::new();
    let mut public = String::new();
    let mut changed = "";
    if git(&["rev-parse", "--show-prefix"]).as_deref() == Some("crates/bf/") {
        commit = git(&["rev-parse", "HEAD"]).unwrap_or_default();
        // A tree that git cannot report on is not called clean. The optional lock is left alone: the build
        // writes nothing in the repository.
        let status = [
            "--no-optional-locks",
            "status",
            "--porcelain",
            "--untracked-files=normal",
        ];
        if git(&status).as_deref() != Some("") {
            changed = "1";
        }
        // These two change what is compiled, so a change to them asks git again. The sources are watched above.
        for name in ["Cargo.toml", "Cargo.lock"] {
            println!(
                "cargo:rerun-if-changed={}",
                manifest.join("../..").join(name).display()
            );
        }
        // Build again when the commit moves. A path that does not exist is left out: cargo would run this
        // script at every build.
        let mut watched = vec!["HEAD".to_string(), "packed-refs".to_string()];
        watched.extend(git(&["symbolic-ref", "-q", "HEAD"]));
        // The newest commit of this history that a remote-tracking branch of the public repository holds. It
        // reads what the clone already has and fetches nothing. A push or a fetch moves it, so watch those too.
        if let Some(remote) = public_remote(&git) {
            public = newest_public(&git, &remote);
            watched.push(format!("refs/remotes/{remote}"));
        }
        for name in watched {
            if let Some(path) = git(&["rev-parse", "--git-path", &name]) {
                let mut at = Path::new(&path);
                // A packed branch has no file of its own: the next commit makes it, so watch its folder.
                if name.starts_with("refs/") {
                    while !manifest.join(at).exists() {
                        match at.parent() {
                            Some(up) if up != Path::new("") => at = up,
                            _ => break,
                        }
                    }
                }
                if manifest.join(at).exists() {
                    println!("cargo:rerun-if-changed={}", at.display());
                }
            }
        }
    }
    println!("cargo:rustc-env=BF_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=BF_BUILD_PUBLIC={public}");
    println!("cargo:rustc-env=BF_BUILD_CHANGED={changed}");
}

/// The name of the remote of this clone that is the repository the package names.
fn public_remote(git: &dyn Fn(&[&str]) -> Option<String>) -> Option<String> {
    // `https://host/owner/name.git` and `git@host:owner/name` are one place: `host/owner/name`.
    let place = |url: &str| {
        let url = url.trim_end_matches('/').trim_end_matches(".git");
        let url = url.split_once("://").map_or(url, |(_, rest)| rest);
        let url = url.split_once('@').map_or(url, |(_, rest)| rest);
        url.replacen(':', "/", 1).to_lowercase()
    };
    let wanted = place(&std::env::var("CARGO_PKG_REPOSITORY").ok()?);
    git(&["remote"])?
        .lines()
        .map(str::to_string)
        .find(|name| git(&["remote", "get-url", name]).is_some_and(|url| place(&url) == wanted))
}

/// `HEAD` when the remote holds it, else the newest commit below it that the remote holds, else empty.
fn newest_public(git: &dyn Fn(&[&str]) -> Option<String>, remote: &str) -> String {
    let remotes = format!("--remotes={remote}");
    match git(&["rev-list", "--boundary", "HEAD", "--not", &remotes]) {
        Some(list) if list.is_empty() => git(&["rev-parse", "HEAD"]).unwrap_or_default(),
        Some(list) => list
            .lines()
            .find_map(|l| l.strip_prefix('-'))
            .unwrap_or_default()
            .to_string(),
        None => String::new(),
    }
}
/// `harness/claude/adapter.toml` compiled into `adapter::DATA`: the build fails, naming the
/// key, for a missing or empty one.
fn adapter_data(manifest: &Path, out_dir: &Path) {
    let path = manifest
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(manifest)
        .join("harness")
        .join("claude")
        .join("adapter.toml");
    println!("cargo:rerun-if-changed={}", path.display());
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| fail(format!("cannot read {}: {e}", path.display())));
    let table: toml::Table = text
        .parse()
        .unwrap_or_else(|e| fail(format!("adapter.toml is not valid TOML: {e}")));
    let text_of = |k: &str| -> String {
        match table.get(k).and_then(|v| v.as_str()) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => fail(format!("adapter.toml: key `{k}` is missing or not a text")),
        }
    };
    let list_of = |k: &str| -> Vec<String> {
        let items: Vec<String> = table
            .get(k)
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .collect()
            })
            .unwrap_or_default();
        if items.is_empty() {
            fail(format!(
                "adapter.toml: key `{k}` is missing or has no texts"
            ));
        }
        items
    };
    let mut out = String::from("pub static DATA: Data = Data {\n");
    for k in [
        "session_dir",
        "session_file",
        "key_pid",
        "key_proc_start",
        "key_session_id",
        "fallback_variable",
        "config_variable",
        "transcript_dir",
        "comment_begin",
        "comment_end",
        "comment_tag",
        "comments_tool",
        "comments_server",
        "comments_source",
        "queue_notice",
    ] {
        writeln!(out, "    {k}: {:?},", text_of(k)).unwrap();
    }
    for k in [
        "subagent_fields",
        "programs",
        "packages",
        "absent_commands",
        "nested_forms",
        "comment_before",
        "comment_after",
        "ask_modes",
        "remote_session_commands",
    ] {
        writeln!(out, "    {k}: &{:?},", list_of(k)).unwrap();
    }
    for k in ["plan_tools", "access_tools"] {
        writeln!(out, "    {k}: &{:?},", list_of(k)).unwrap();
    }
    for k in ["question_tools", "command_tools", "input_tools"] {
        out.push_str(&format!("    {k}: &[\n"));
        for (tool, field) in tool_fields_of(&table, k) {
            writeln!(
                out,
                "        ToolField {{ tool: {tool:?}, field: {field:?} }},"
            )
            .unwrap();
        }
        out.push_str("    ],\n");
    }
    out.push_str("    remote_session_tools: &[\n");
    for (tool, field, values) in remote_tools_of(&table) {
        writeln!(
            out,
            "        RemoteTool {{ tool: {tool:?}, field: {field:?}, values: &{values:?} }},"
        )
        .unwrap();
    }
    out.push_str("    ],\n");
    out.push_str("    hook_events: &[\n");
    for e in hook_events_of(&table) {
        writeln!(
            out,
            "        HookEvent {{ event: {:?}, harness: {:?}, matcher: {:?}, timeout: {}, answer: {:?} }},",
            e.0, e.1, e.2, e.3, e.4
        )
        .unwrap();
    }
    out.push_str("    ],\n");
    out.push_str("};\n");
    std::fs::write(out_dir.join("adapter_data.rs"), out).unwrap();
}

/// The hook events of `adapter.toml`: name, harness name, matcher, timeout and answer form.
fn hook_events_of(table: &toml::Table) -> Vec<(String, String, String, i64, String)> {
    let items: Vec<(String, String, String, i64, String)> = table
        .get("hook_events")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_table())
                .map(|t| {
                    let s = |k: &str| t.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let (event, harness) = (s("event"), s("harness"));
                    if event.is_empty() || harness.is_empty() {
                        fail("adapter.toml: a hook event needs `event` and `harness`".into());
                    }
                    let timeout = t.get("timeout").and_then(|v| v.as_integer()).unwrap_or(0);
                    if timeout <= 0 {
                        fail(format!(
                            "adapter.toml: the hook event `{event}` needs a positive `timeout`"
                        ));
                    }
                    (event, harness, s("matcher"), timeout, s("answer"))
                })
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() {
        fail("adapter.toml: key `hook_events` is missing or has no events".into());
    }
    items
}

/// The tool calls of `adapter.toml` that start a session on another machine: `tool`, an optional `field`
/// and, for it, optional `values`.
fn remote_tools_of(table: &toml::Table) -> Vec<(String, String, Vec<String>)> {
    let items: Vec<(String, String, Vec<String>)> = table
        .get("remote_session_tools")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_table())
                .filter_map(|t| {
                    let tool = t.get("tool")?.as_str()?.to_string();
                    let field = t.get("field").and_then(|f| f.as_str()).unwrap_or("");
                    let values = t
                        .get("values")
                        .and_then(|v| v.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_str()))
                        .into_iter()
                        .flatten()
                        .map(str::to_string)
                        .collect();
                    (!tool.is_empty()).then(|| (tool, field.to_string(), values))
                })
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() {
        fail("adapter.toml: key `remote_session_tools` is missing or has no tools".into());
    }
    items
}

/// A list of tools of `adapter.toml`: each a table with `tool` and an optional `field`.
fn tool_fields_of(table: &toml::Table, k: &str) -> Vec<(String, String)> {
    let items: Vec<(String, String)> = table
        .get(k)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_table())
                .filter_map(|t| {
                    let tool = t.get("tool")?.as_str()?.to_string();
                    let field = t.get("field").and_then(|f| f.as_str()).unwrap_or("");
                    (!tool.is_empty()).then(|| (tool, field.to_string()))
                })
                .collect()
        })
        .unwrap_or_default();
    if items.is_empty() {
        fail(format!(
            "adapter.toml: key `{k}` is missing or has no tools"
        ));
    }
    items
}

/// The set `harness/claude/install.sh` puts in a project's `.claude` folder, as `harness_data.rs`: each
/// installed path with the SHA-256 of what the installer writes there the settings fragment, and the files of an older
/// harness that must be gone (`retired.txt`).
fn harness_data(manifest: &Path, out_dir: &Path) {
    use sha2::{Digest, Sha256};
    let repo = manifest
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(manifest);
    let root = repo.join("harness").join("claude");
    println!("cargo:rerun-if-changed={}", root.display());
    let read = |p: &Path| -> Vec<u8> {
        std::fs::read(p).unwrap_or_else(|e| {
            harness_fail(format!(
                "cannot read {}: {e} (the installer ships this file)",
                p.display()
            ))
        })
    };
    let read_text = |p: &Path| -> String {
        String::from_utf8(read(p))
            .unwrap_or_else(|_| harness_fail(format!("{} is not text", p.display())))
    };

    // (installed path below `.claude`, content)
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut put = |rel: String, bytes: Vec<u8>| files.push((rel, bytes));

    // Role files.
    let agents = root.join("agents");
    let mut names: Vec<String> = dir_names(&agents, "md");
    names.sort();
    if names.is_empty() {
        harness_fail(format!("{} holds no role file", agents.display()));
    }
    for n in &names {
        let src = read_text(&agents.join(n));
        let key = format!("agents/{n}");
        put(key, src.into_bytes());
    }
    // Rule files.
    let rules = root.join("rules");
    for n in dir_names(&rules, "md") {
        put(format!("rules/{n}"), read(&rules.join(&n)));
    }
    // Skills: every file, the conductor's SKILL.md rendered.
    let skills = root.join("skills");
    let found = tree(&skills, "");
    if !found.iter().any(|f| f == "factory/SKILL.md") {
        harness_fail(format!(
            "{} is missing (the conductor's skill)",
            skills.join("factory").join("SKILL.md").display()
        ));
    }
    for f in &found {
        let src = read(&skills.join(f));
        let bytes = src;
        put(format!("skills/{f}"), bytes);
    }
    put(
        "skills/factory/chat.toml".into(),
        read(&root.join("strings").join("chat.toml")),
    );
    let page = root.join("page");
    for f in tree(&page, "") {
        if f.ends_with(".pyc") || f.contains("__pycache__") {
            continue;
        }
        put(format!("skills/factory/page/{f}"), read(&page.join(&f)));
    }
    // Commands, hook scripts and UI/UX guides. The panel is a plugin, which no installer copies.
    for folder in ["commands/factory", "commands"] {
        let d = root.join(folder);
        for n in dir_names(&d, "md") {
            put(format!("{folder}/{n}"), read(&d.join(&n)));
        }
    }
    let hooks = root.join("hooks");
    for n in dir_names(&hooks, "sh") {
        put(format!("hooks/{n}"), read(&hooks.join(&n)));
    }
    put(
        "hooks/no-engine.toml".into(),
        read(&root.join("strings").join("no-engine.toml")),
    );
    let ux = root.join("ux");
    for f in tree(&ux, "") {
        put(format!("ux/{f}"), read(&ux.join(&f)));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    for w in files.windows(2) {
        if w[0].0 == w[1].0 {
            harness_fail(format!("the installer would write {} twice", w[0].0));
        }
    }

    // The fragment the installer merges into `settings.json`.
    let fragment = read_text(&root.join("settings.fragment.json"));
    if serde_json::from_str::<serde_json::Value>(&fragment).is_err() {
        harness_fail("settings.fragment.json is not valid JSON".into());
    }

    // Files of an older harness.
    let retired_text = read_text(&root.join("retired.txt"));
    let retired: Vec<(&str, Vec<&str>)> = retired_text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?, words.collect()))
        })
        .collect();
    for (r, hashes) in &retired {
        if hashes.is_empty() {
            harness_fail(format!(
                "retired.txt: `{r}` has no hash of a shipped content"
            ));
        }
        if r.starts_with('/') || r.split('/').any(|w| w == "..") {
            harness_fail(format!("retired.txt: `{r}` is not a path below `.claude`"));
        }
        if files.iter().any(|(p, _)| p == r) {
            harness_fail(format!("retired.txt: `{r}` is a file the harness ships"));
        }
    }

    // What earlier releases shipped. The line `versions` is for the reader and the tests.
    let released_text = read_text(&root.join("released.txt"));
    let released: Vec<(&str, Vec<&str>)> = released_text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("versions "))
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?, words.collect()))
        })
        .collect();
    for (r, hashes) in &released {
        let is_hash = |h: &&str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit());
        if hashes.is_empty() || !hashes.iter().all(is_hash) {
            harness_fail(format!(
                "released.txt: `{r}` has no hash, or one that is none"
            ));
        }
    }

    let mut out = String::from("pub static FILES: &[(&str, &str)] = &[\n");
    for (rel, bytes) in &files {
        let hash: String = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        writeln!(out, "    ({rel:?}, {hash:?}),").unwrap();
    }
    out.push_str("];\n");
    out.push_str("pub static RETIRED: &[(&str, &[&str])] = &[\n");
    for (rel, hashes) in &retired {
        writeln!(out, "    ({rel:?}, &{hashes:?}),").unwrap();
    }
    out.push_str("];\n");
    out.push_str("pub static RELEASED: &[(&str, &[&str])] = &[\n");
    for (rel, hashes) in &released {
        writeln!(out, "    ({rel:?}, &{hashes:?}),").unwrap();
    }
    out.push_str("];\n");
    // The agent files whole: the human sets their model and effort, so they are compared without those lines.
    out.push_str("pub static AGENTS: &[(&str, &str)] = &[\n");
    for (rel, bytes) in files.iter().filter(|(r, _)| r.starts_with("agents/")) {
        writeln!(out, "    ({rel:?}, {:?}),", String::from_utf8_lossy(bytes)).unwrap();
    }
    out.push_str("];\n");
    // What a source folder has to hold besides the files, to be the harness of this engine.
    out.push_str("pub static LISTS: &[(&str, &str)] = &[\n");
    for name in [
        "released-settings.json",
        "released.txt",
        "retired.txt",
        "settings.fragment.json",
    ] {
        let digest = Sha256::digest(read(&root.join(name)));
        let hash: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        writeln!(out, "    ({name:?}, {hash:?}),").unwrap();
    }
    out.push_str("];\n");
    writeln!(out, "pub static FRAGMENT: &str = {fragment:?};").unwrap();
    let released_settings = read_text(&root.join("released-settings.json"));
    if serde_json::from_str::<Vec<serde_json::Value>>(&released_settings).is_err() {
        harness_fail("released-settings.json is no list in JSON".into());
    }
    writeln!(
        out,
        "pub static RELEASED_SETTINGS: &str = {released_settings:?};"
    )
    .unwrap();
    std::fs::write(out_dir.join("harness_data.rs"), out).unwrap();
}

/// The names of the files with `ext` that lie directly in `dir`, sorted.
fn dir_names(dir: &Path, ext: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == ext))
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Every file below `dir`, as paths relative to it with `/`, sorted; `.DS_Store` is left out.
fn tree(dir: &Path, prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        harness_fail(format!("cannot read the folder {}", dir.display()));
    };
    for e in rd.filter_map(|e| e.ok()) {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        if e.path().is_dir() {
            out.extend(tree(&e.path(), &rel));
        } else if name != ".DS_Store" {
            out.push(rel);
        }
    }
    out.sort();
    out
}

fn harness_fail(msg: String) -> ! {
    eprintln!("harness error: {msg}");
    std::process::exit(1);
}

fn test_modules(manifest: &Path, out_dir: &Path) {
    let tests = manifest.join("tests");
    let mut names: Vec<String> = std::fs::read_dir(&tests)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "rs"))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .filter(|n| n != "all")
        .collect();
    names.sort();

    // `BF_TEST_ONLY` is an opt-in filter for a worker's own loop: only the files whose names start with one
    // of its comma-separated prefixes are built into the test program. Unset or empty keeps every file.
    println!("cargo:rerun-if-env-changed=BF_TEST_ONLY");
    let only = std::env::var("BF_TEST_ONLY").unwrap_or_default();
    let prefixes: Vec<&str> = only
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if !prefixes.is_empty() {
        names.retain(|n| prefixes.iter().any(|p| n.starts_with(p)));
    }

    let mut out = String::new();
    for n in &names {
        let path = tests.join(format!("{n}.rs"));
        writeln!(out, "#[path = {:?}]\nmod {n};", path.to_string_lossy()).unwrap();
    }
    std::fs::write(out_dir.join("test_modules.rs"), out).unwrap();
}

fn fail(msg: String) -> ! {
    eprintln!("strings error: {msg}");
    std::process::exit(1);
}

/// The places a value names. `{{` and `}}` write a literal brace; every other `{name}` must be a
/// well-formed place: lowercase letters, digits and `_`.
fn places(key: &str, value: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
            }
            '}' => fail(format!(
                "key `{key}`: a `}}` closes no place (write `}}}}` for a literal brace)"
            )),
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for n in chars.by_ref() {
                    if n == '}' {
                        closed = true;
                        break;
                    }
                    name.push(n);
                }
                if !closed {
                    fail(format!(
                        "key `{key}`: a `{{` opens a place that is never closed (write `{{{{` for a literal brace)"
                    ));
                }
                let ok = !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
                if !ok {
                    fail(format!(
                        "key `{key}`: the place `{{{name}}}` is not a lowercase name that a caller can fill"
                    ));
                }
                if !out.contains(&name) {
                    out.push(name);
                }
            }
            _ => {}
        }
    }
    out
}

/// One call of `t("key", &[("name", ..)])` or `from_key("stem", &[..])` with a literal key and a
/// literal list of values, found in the source: the key and the names it passes.
struct Call {
    key: String,
    stem: bool,
    names: Vec<String>,
    at: String,
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.filter_map(|e| e.ok()) {
        let p = e.path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn calls_in(path: &Path, src: &str, out: &mut Vec<Call>) {
    for (pat, stem) in [("t(\"", false), ("from_key(\"", true)] {
        let mut from = 0;
        while let Some(i) = src[from..].find(pat) {
            let start = from + i;
            from = start + pat.len();
            let prev = src[..start].chars().next_back();
            if prev.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                continue;
            }
            let rest = &src[from..];
            let Some(end) = rest.find('"') else { continue };
            let key = &rest[..end];
            if key.is_empty() || key.contains('\\') {
                continue;
            }
            let after = rest[end + 1..].trim_start();
            let Some(after) = after.strip_prefix(',') else {
                continue;
            };
            let Some(list) = after.trim_start().strip_prefix("&[") else {
                continue;
            };
            // The list ends at its matching `]`.
            let mut depth = 1;
            let mut in_str = false;
            let mut prev_c = ' ';
            let mut stop = list.len();
            for (k, c) in list.char_indices() {
                if in_str {
                    if c == '"' && prev_c != '\\' {
                        in_str = false;
                    }
                } else if c == '"' {
                    in_str = true;
                } else if c == '[' {
                    depth += 1;
                } else if c == ']' {
                    depth -= 1;
                    if depth == 0 {
                        stop = k;
                        break;
                    }
                }
                prev_c = c;
            }
            let list = &list[..stop];
            let mut names = Vec::new();
            let mut l = list;
            while let Some(p) = l.find("(\"") {
                let r = &l[p + 2..];
                let Some(q) = r.find('"') else { break };
                if r[q + 1..].trim_start().starts_with(',') {
                    names.push(r[..q].to_string());
                }
                l = &r[q + 1..];
            }
            let line = src[..start].matches('\n').count() + 1;
            out.push(Call {
                key: key.to_string(),
                stem,
                names,
                at: format!("{}:{line}", path.display()),
            });
        }
    }
}

/// A key whose text names a place that a caller in `src/` does not pass fails the build.
fn check_callers(manifest: &Path, table: &BTreeMap<String, String>) {
    let mut files = Vec::new();
    rs_files(&manifest.join("src"), &mut files);
    files.sort();
    let mut calls = Vec::new();
    for f in &files {
        if let Ok(src) = std::fs::read_to_string(f) {
            calls_in(f, &src, &mut calls);
        }
    }
    for c in &calls {
        let keys: Vec<(&String, &String)> = if c.stem {
            let prefix = format!("{}.", c.key);
            table
                .iter()
                .filter(|(k, _)| k.starts_with(&prefix))
                .collect()
        } else {
            table.get_key_value(&c.key).into_iter().collect()
        };
        for (k, v) in keys {
            for name in places(k, v) {
                if !c.names.contains(&name) {
                    fail(format!(
                        "key `{k}`: the text names the place `{{{name}}}`, which the caller at {} does not fill",
                        c.at
                    ));
                }
            }
        }
    }
}

/// The wait registry's list of kinds and variants (`NAMES` and `SENTENCES` of `src/waits.rs`): the
/// build fails, naming the key, for one with no sentence `cli.waits.step.<name>`.
fn check_wait_sentences(manifest: &Path, table: &BTreeMap<String, String>) {
    let path = manifest.join("src").join("waits.rs");
    let Ok(src) = std::fs::read_to_string(&path) else {
        return;
    };
    for list in ["NAMES", "SENTENCES"] {
        let head = format!("pub const {list}: &[&str] = &[");
        let Some(i) = src.find(&head) else {
            fail(format!("{}: the list `{list}` is missing", path.display()));
        };
        let rest = &src[i + head.len()..];
        let body = &rest[..rest.find("];").unwrap_or(rest.len())];
        for name in body.split('"').skip(1).step_by(2) {
            let key = format!("cli.waits.step.{name}");
            if !table.contains_key(&key) {
                fail(format!(
                    "key `{key}`: the kind or variant `{name}` of the wait registry has no sentence"
                ));
            }
        }
    }
}

/// The keys that only a build with the test seam carries.
fn is_seam_key(k: &str) -> bool {
    // The kind the test seam adds to the wait registry and its texts.
    k.ends_with(".test_probe")
        || k == "cli.version.test_seam_build"
        || k == "cli.doctor.test_seam_build"
        || k.starts_with("cli.refuse.test_seam_real_project.")
}

fn strings_table(manifest: &Path, out_dir: &Path) {
    let seam = std::env::var_os("CARGO_FEATURE_TEST_SEAM").is_some();
    let dir = manifest.join("strings").join("en");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| fail(format!("cannot read {}: {e}", dir.display())))
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "toml"))
        .collect();
    files.sort();

    let mut raw: BTreeMap<String, (String, String)> = BTreeMap::new();
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        let text =
            std::fs::read_to_string(f).unwrap_or_else(|e| fail(format!("cannot read {name}: {e}")));
        let table: toml::Table = text
            .parse()
            .unwrap_or_else(|e| fail(format!("{name} is not valid TOML: {e}")));
        for (k, v) in table {
            // A build without the test seam carries neither of its lines nor any text of its
            // refusal: the keys are left out before anything reads them.
            if !seam && is_seam_key(&k) {
                continue;
            }
            let Some(s) = v.as_str() else {
                fail(format!("key `{k}` in {name}: the value is not a text"));
            };
            if s.is_empty() {
                fail(format!("key `{k}` in {name}: the text is empty"));
            }
            let valid_key = !k.is_empty()
                && k.split('.').all(|w| {
                    !w.is_empty()
                        && w.chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
                });
            if !valid_key {
                fail(format!(
                    "key `{k}` in {name}: a key is lowercase words joined by dots"
                ));
            }
            if let Some((other, _)) = raw.insert(k.clone(), (name.clone(), s.to_string())) {
                fail(format!("key `{k}` stands twice: in {other} and in {name}"));
            }
        }
    }

    // Resolve aliases: a value that is `@` and another key reads that key's text.
    let mut table: BTreeMap<String, String> = BTreeMap::new();
    for (k, (file, v)) in &raw {
        let mut cur = v.clone();
        let mut seen = vec![k.clone()];
        while let Some(target) = cur.strip_prefix('@') {
            let target = target.to_string();
            if seen.contains(&target) {
                fail(format!(
                    "key `{k}` in {file}: the alias loops through `{target}`"
                ));
            }
            match raw.get(&target) {
                Some((_, tv)) => cur = tv.clone(),
                None => fail(format!(
                    "key `{k}` in {file}: the alias points at `{target}`, which is no key"
                )),
            }
            seen.push(target);
        }
        places(k, &cur);
        table.insert(k.clone(), cur);
    }

    check_callers(manifest, &table);
    check_wait_sentences(manifest, &table);

    // The build of the test seam fails when either of its texts is empty.
    if seam {
        for k in ["cli.version.test_seam_build", "cli.doctor.test_seam_build"] {
            if table.get(k).is_none_or(|v| v.trim().is_empty()) {
                fail(format!("key `{k}`: the test seam build needs a text"));
            }
        }
    }

    let mut out = String::from("pub(crate) static TABLE: &[(&str, &str)] = &[\n");
    for (k, v) in &table {
        writeln!(out, "    ({k:?}, {v:?}),").unwrap();
    }
    out.push_str("];\n");
    std::fs::write(out_dir.join("strings_table.rs"), out).unwrap();
}
