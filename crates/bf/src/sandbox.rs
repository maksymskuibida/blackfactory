//! Running the engine's child processes under a sandbox, where the system has one.
//!
//! On macOS every process the engine starts (a check command, a git call) runs under
//! `/usr/bin/sandbox-exec` with a profile that allows everything except: reading or writing the
//! project's state folder (the key), writing under `factory/` and under the main checkout's `.bf/`
//! outside the working copy in use, and the network (a check may still use Unix sockets in its working
//! copy and in `/tmp/bf-*` folders). Where `sandbox-exec` is missing or refuses to
//! run, the child runs without it and the receipt says so.

use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

pub const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

/// Does `sandbox-exec` exist and run a trivial command under a profile? Checked once per process, and
/// only when a git call or a check needs the answer (a process that runs neither starts no probe).
pub fn available() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        note_probe();
        cfg!(target_os = "macos")
            && Path::new(SANDBOX_EXEC).exists()
            && command("(version 1)(allow default)(deny network*)", "/usr/bin/true")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
    })
}

/// A test build appends one line to the file `BF_TEST_PROBE_LOG` names each time it starts the probe,
/// so a test can count probes (C-3). A release build has no such seam.
#[cfg(feature = "test_seam")]
fn note_probe() {
    use std::io::Write;
    if let Some(f) = std::env::var_os("BF_TEST_PROBE_LOG") {
        if let Ok(mut h) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(f)
        {
            let _ = writeln!(h, "probe {}", std::process::id());
        }
    }
}

#[cfg(not(feature = "test_seam"))]
fn note_probe() {}

fn q(p: &str) -> String {
    format!("\"{}\"", p.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The folders where a check with no network may use a Unix socket: its working copy, by the given path
/// and by its real path, because the sandbox matches real ones.
fn socket_dirs(wc: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let d = wc.trim_end_matches('/').to_string();
    if d.is_empty() {
        return out;
    }
    if let Ok(c) = Path::new(&d).canonicalize() {
        out.push(c.to_string_lossy().to_string());
    }
    if !out.contains(&d) {
        out.push(d);
    }
    out
}

/// The system temp folder is shared with other programs, so only a folder directly under it whose name
/// starts with `bf-` is open to a check's sockets (by `/tmp` and by its real path `/private/tmp`).
const BF_TMP_SOCKETS: &str = concat!(
    "(allow network-bind network-inbound (local unix-socket (regex #\"^/(private/)?tmp/bf-[^/]+/\")))\n",
    "(allow network-outbound (remote unix-socket (regex #\"^/(private/)?tmp/bf-[^/]+/\")))\n"
);

/// Allow bind, accept and connect on Unix sockets under `dirs` and nothing else of the network.
pub fn unix_socket_rules(dirs: &[String]) -> String {
    let mut p = String::new();
    for d in dirs {
        p.push_str(&format!(
            "(allow network-bind network-inbound (local unix-socket (subpath {t})))\n(allow network-outbound (remote unix-socket (subpath {t})))\n",
            t = q(d)
        ));
    }
    p
}

/// Deny Unix sockets under `dir`, for a folder that must stay out of reach.
pub fn unix_socket_denial(dir: &str) -> String {
    format!(
        "(deny network-bind network-inbound (local unix-socket (subpath {t})))\n(deny network-outbound (remote unix-socket (subpath {t})))\n",
        t = q(dir)
    )
}

/// The profile for a check command run in `wc` (the working copy in use).
pub fn check_profile(
    state_dir: &str,
    root: &str,
    wc: &str,
    network: bool,
    transcripts: &str,
    repos: &[String],
) -> String {
    let mut p = String::from("(version 1)\n(allow default)\n");
    if !network {
        p.push_str("(deny network*)\n");
        // Only Unix sockets in the check's own folders; every later denial below still wins.
        p.push_str(&unix_socket_rules(&socket_dirs(wc)));
        p.push_str(BF_TMP_SOCKETS);
    }
    p.push_str(&format!(
        "(deny file-read* file-write* (subpath {}))\n",
        q(state_dir)
    ));
    if !network {
        // Unix sockets under the state folder stay out of reach even when it lies inside an allowed folder.
        p.push_str(&unix_socket_denial(state_dir));
    }
    p.push_str(&format!(
        "(deny file-write* (subpath {}))\n",
        q(&format!("{root}/factory"))
    ));
    p.push_str(&format!(
        "(deny file-write* (subpath {}))\n",
        q(&format!("{root}/.bf"))
    ));
    // Git runs a hook or reads its config outside the sandbox later, so a check may not plant either; the
    // harness's settings and the transcripts are not a check's to write.
    p.push_str(&format!(
        "(deny file-write* (subpath {}))\n",
        q(&format!("{root}/.claude"))
    ));
    for base in std::iter::once(root).chain(repos.iter().map(|r| r.as_str())) {
        p.push_str(&format!(
            "(deny file-write* (subpath {}))\n",
            q(&format!("{base}/.git/hooks"))
        ));
        p.push_str(&format!(
            "(deny file-write* (literal {}))\n",
            q(&format!("{base}/.git/config"))
        ));
    }
    if !transcripts.is_empty() {
        p.push_str(&format!(
            "(deny file-write* (subpath {}))\n",
            q(transcripts)
        ));
    }
    if wc != root {
        p.push_str(&format!("(allow file-write* (subpath {}))\n", q(wc)));
        p.push_str(&format!(
            "(deny file-write* (subpath {}))\n",
            q(&format!("{wc}/factory"))
        ));
    }
    p
}

/// What a command in the checkpoint reviewer's copy may not do beyond a check (TH-16): move a branch or
/// a tag of the repository the copy came from. The copy is a worktree, so its git data lives in the
/// repository's own `.git`; the refs and the main checkout's HEAD are out of reach, the copy's own index
/// and objects are not.
pub fn review_profile(base: &str, repos: &[String]) -> String {
    let mut p = String::from(base);
    for r in repos {
        p.push_str(&format!(
            "(deny file-write* (subpath {}))\n",
            q(&format!("{r}/.git/refs"))
        ));
        for f in ["packed-refs", "HEAD", "ORIG_HEAD"] {
            p.push_str(&format!(
                "(deny file-write* (literal {}))\n",
                q(&format!("{r}/.git/{f}"))
            ));
        }
    }
    p
}

/// Whether `dir` is a checkpoint reviewer's copy: a folder `<K>-review` directly under the work folder.
pub fn is_review_copy(work_dir: &Path, dir: &Path) -> bool {
    dir.strip_prefix(work_dir)
        .ok()
        .and_then(|rel| rel.components().next())
        .and_then(|c| c.as_os_str().to_str())
        .map(|n| n.starts_with("K-") && n.ends_with("-review"))
        .unwrap_or(false)
}

/// The profile for git calls: the state folder and the network are out of reach, and `factory/` is
/// not written.
pub fn git_profile(state_dir: &str, root: &str) -> String {
    let mut p = git_write_profile(state_dir);
    p.push_str(&format!(
        "(deny file-write* (subpath {}))\n",
        q(&format!("{root}/factory"))
    ));
    p
}

/// The profile for the git calls of the sync that write the working tree: what `git_profile` denies, but
/// `factory/` may be written, since what the remote holds is brought in there.
pub fn git_write_profile(state_dir: &str) -> String {
    let mut p = String::from("(version 1)\n(allow default)\n(deny network*)\n");
    p.push_str(&format!(
        "(deny file-read* file-write* (subpath {}))\n",
        q(state_dir)
    ));
    p
}

/// The profile with its network denial taken out: for the one git call that fetches the main branch.
pub fn allow_network(profile: &str) -> String {
    profile.replace("(deny network*)\n", "")
}

/// A command that runs `program` under `profile`.
pub fn command(profile: &str, program: &str) -> Command {
    let mut c = Command::new(SANDBOX_EXEC);
    c.arg("-p").arg(profile).arg(program);
    crate::key::hide(&mut c);
    c
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// Binds a Unix socket at `$1`, connects to it and exchanges a byte. Exit 0 when all of it works.
    const UNIX: &str = include_str!("../tests/fixtures/sandbox/unix.pl");
    /// Listens on a TCP port of 127.0.0.1 and connects to it. Exit 0 when both work.
    const TCP: &str = include_str!("../tests/fixtures/sandbox/tcp.pl");

    fn dir(name: &str) -> String {
        let d = std::env::temp_dir().join(format!("bf-sock-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap().to_string_lossy().to_string()
    }

    fn run(profile: &str, script: &str, arg: &str) -> Option<i32> {
        if !available() {
            return None;
        }
        command(profile, "/usr/bin/perl")
            .args(["-e", script, arg])
            .status()
            .ok()
            .and_then(|s| s.code())
    }

    fn profile(state: &str, wc: &str) -> String {
        check_profile(state, wc, wc, false, "", &[])
    }

    #[test]
    fn a_check_with_no_network_can_use_a_unix_socket_in_its_working_copy_and_temp_folder() {
        let (wc, state) = (dir("wc"), dir("state"));
        let p = profile(&state, &wc);
        assert_eq!(run(&p, UNIX, &format!("{wc}/a.sock")).unwrap_or(0), 0);
    }

    #[test]
    fn only_tmp_folders_named_bf_hold_a_socket_a_check_may_use() {
        let (wc, state) = (dir("wc4"), dir("state4"));
        let p = profile(&state, &wc);
        let id = std::process::id();
        let ok = format!("/tmp/bf-x-{id}");
        let other = format!("/tmp/other-{id}");
        for d in [&ok, &other] {
            std::fs::create_dir_all(d).unwrap();
        }
        assert_eq!(run(&p, UNIX, &format!("{ok}/s")).unwrap_or(0), 0);
        assert_eq!(run(&p, UNIX, &format!("{other}/s")).unwrap_or(3), 3);
        // The user's own temp folder is not open either.
        let own = std::env::temp_dir().canonicalize().unwrap();
        assert_eq!(
            run(&p, UNIX, &format!("{}/bf-sock-{id}", own.display())).unwrap_or(3),
            3
        );
        for d in [&ok, &other] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_check_with_no_network_still_cannot_use_tcp() {
        let (wc, state) = (dir("wc2"), dir("state2"));
        // A sandbox cannot be started inside a sandbox, so the test has nothing to check there.
        if !available() {
            return;
        }
        // Control: outside the sandbox the connect works.
        let open = "(version 1)(allow default)";
        assert_eq!(run(open, TCP, ""), Some(0));
        let code = run(&profile(&state, &wc), TCP, "");
        assert!(
            matches!(code, Some(7) | Some(8)),
            "TCP was not denied: {code:?}"
        );
    }

    #[test]
    fn a_unix_socket_under_the_state_folder_is_still_denied() {
        let wc = dir("wc3");
        // The state folder lies inside an allowed folder, the case a plain allow rule would open.
        let state = format!("{wc}/state");
        std::fs::create_dir_all(&state).unwrap();
        let p = profile(&state, &wc);
        assert_eq!(run(&p, UNIX, &format!("{state}/a.sock")).unwrap_or(3), 3);
    }
}
