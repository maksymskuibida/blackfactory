//! The session id of a command (component: session id): read from the harness's own
//! file of the running session by a walk up the process ancestry, else from the variables, and
//! refused in four ways. Nothing here reads `HOME`: the folder lies under the account's
//! home from the resolver, opened one part at a time, and no link is followed at its last part.

use super::proc;
use crate::adapter::DATA;
use crate::base::context::SessionSource;
use std::fs;
use std::io::Read;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

/// The walk goes up at most this many steps.
pub const MAX_STEPS: usize = 64;
/// A session file is read up to this size.
pub const MAX_FILE: u64 = 64 * 1024;
/// A folder is read up to this many files of the name form.
pub const MAX_FILES: usize = 1000;

/// Whether an id is letters, digits and dashes of at most 64 characters.
pub fn valid_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// What was found of the harness's session folder, opened part by part.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Folder {
    /// The account database gives no home: no folder is looked for.
    NoHome,
    /// No entry exists at the place while every part above is sound.
    Absent,
    /// A sound folder, with the parts above it that are links it followed (by name below the home).
    Sound { dir: PathBuf, links: Vec<String> },
    /// A part that is not sound: its name below the home and the key of the case.
    Unsound { part: String, case: &'static str },
}

/// The session folder of the adapter, opened from the account's home down one part at a time.
pub fn open_folder() -> Folder {
    let Some(home) = super::home::account_home() else {
        return Folder::NoHome;
    };
    let rel = DATA
        .session_dir
        .strip_prefix("~/")
        .unwrap_or(DATA.session_dir);
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    let mut cur = home;
    let mut shown = String::from("~");
    let mut links = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let last = i + 1 == parts.len();
        cur = cur.join(part);
        shown.push('/');
        shown.push_str(part);
        let unsound = |case: &'static str| Folder::Unsound {
            part: shown.clone(),
            case,
        };
        let md = match fs::symlink_metadata(&cur) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Folder::Absent,
            Err(_) => {
                return unsound(if last {
                    "unreadable"
                } else {
                    "part_unreadable"
                })
            }
        };
        if md.file_type().is_symlink() {
            if last {
                return unsound("link");
            }
            // A link above the last part is followed to a readable folder that holds the next part.
            let target = match fs::metadata(&cur) {
                Ok(t) => t,
                Err(_) => return unsound("part_link_dangling"),
            };
            if !target.is_dir() {
                return unsound("part_not_folder");
            }
            if fs::read_dir(&cur).is_err() {
                return unsound("part_unreadable");
            }
            if fs::symlink_metadata(cur.join(parts[i + 1])).is_err() {
                return unsound("part_link_lacks_next");
            }
            links.push(shown.clone());
            continue;
        }
        if !md.is_dir() {
            return unsound(if last {
                "not_folder"
            } else {
                "part_not_folder"
            });
        }
        if fs::read_dir(&cur).is_err() {
            return unsound(if last {
                "unreadable"
            } else {
                "part_unreadable"
            });
        }
    }
    Folder::Sound { dir: cur, links }
}

/// Why a session file is not sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsound {
    Link,
    NotRegular,
    TooLarge,
    NotParsed,
    BadId,
}

impl Unsound {
    /// The key of the check the file failed.
    pub fn key(self) -> &'static str {
        match self {
            Unsound::Link => "link",
            Unsound::NotRegular => "not_regular",
            Unsound::TooLarge => "too_large",
            Unsound::NotParsed => "not_parsed",
            Unsound::BadId => "bad_id",
        }
    }
}

/// A session file read: its three keys.
#[derive(Clone, Debug)]
pub struct FileKeys {
    pub pid: u64,
    pub proc_start: String,
    pub session_id: String,
}

/// Read one file with no link followed, regular files only, at most 64 KiB, and take its three keys.
pub fn read_file(path: &Path) -> Result<FileKeys, Unsound> {
    let mut f = match fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(f) => f,
        Err(e) if e.raw_os_error() == Some(libc::ELOOP) => return Err(Unsound::Link),
        Err(_) => return Err(Unsound::NotParsed),
    };
    let md = f.metadata().map_err(|_| Unsound::NotParsed)?;
    if !md.is_file() {
        return Err(Unsound::NotRegular);
    }
    if md.size() > MAX_FILE {
        return Err(Unsound::TooLarge);
    }
    let mut text = String::new();
    (&mut f)
        .take(MAX_FILE + 1)
        .read_to_string(&mut text)
        .map_err(|_| Unsound::NotParsed)?;
    if text.len() as u64 > MAX_FILE {
        return Err(Unsound::TooLarge);
    }
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|_| Unsound::NotParsed)?;
    let pid = v.get(DATA.key_pid).and_then(|x| x.as_u64());
    let start = v.get(DATA.key_proc_start).and_then(|x| x.as_str());
    let id = v.get(DATA.key_session_id).and_then(|x| x.as_str());
    match (pid, start, id) {
        (Some(pid), Some(start), Some(id)) => Ok(FileKeys {
            pid,
            proc_start: start.to_string(),
            session_id: id.to_string(),
        }),
        _ => Err(Unsound::NotParsed),
    }
}

/// What a scan of the folder found (the live-file check and `bf doctor`).
#[derive(Clone, Debug, Default)]
pub struct Scan {
    /// The pids whose file names a live process with its start, lowest first.
    pub live: Vec<u32>,
    /// Entries of the name form in the folder.
    pub total: usize,
    /// Whether the folder holds more than the limit.
    pub full: bool,
    /// Files read that name no live process: `(<pid>.json, key of the check it failed or none)`.
    pub removable: Vec<(String, Option<&'static str>)>,
    /// Files read that are not sound under the pid of a running process: kept until it ends.
    pub keep: Vec<(String, &'static str)>,
}

/// The pid of a file name of the adapter's form (`<pid>.json`), or none.
pub fn pid_of_name(name: &str) -> Option<u32> {
    let (head, tail) = DATA.session_file.split_once("<pid>")?;
    let mid = name.strip_prefix(head)?.strip_suffix(tail)?;
    if mid.is_empty() || !mid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    mid.parse().ok()
}

/// Read the folder: the entries of the name form in the ascending order of their pids, the first
/// 1,000 of them read.
pub fn scan(dir: &Path) -> Scan {
    let mut named: Vec<(u32, String)> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    pid_of_name(&n).map(|p| (p, n))
                })
                .collect()
        })
        .unwrap_or_default();
    named.sort();
    let mut s = Scan {
        total: named.len(),
        full: named.len() > MAX_FILES,
        ..Scan::default()
    };
    for (pid, name) in named.into_iter().take(MAX_FILES) {
        match read_file(&dir.join(&name)) {
            Ok(k) if k.pid == pid as u64 && proc::matches_live(pid, &k.proc_start) => {
                s.live.push(pid)
            }
            // On Linux the start of a live process can stand there in clock ticks: its file is not to be removed.
            Ok(k) if k.pid == pid as u64 && proc::is_the_one(pid, &k.proc_start) => {}
            Ok(_) => s.removable.push((name, None)),
            Err(why) => {
                if proc::is_running(pid) {
                    s.keep.push((name, why.key()));
                } else {
                    s.removable.push((name, Some(why.key())));
                }
            }
        }
    }
    s
}

/// One refusal of the session's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdRefusal {
    /// The command runs outside the harness's process while live files are there.
    Outside {
        pids: Vec<u32>,
        full: bool,
        /// A folder or a part above it that is not sound: its name and the case's key.
        unsound: Option<(String, &'static str)>,
    },
    /// No file found and both variables set to different ids.
    VarsDiffer,
    /// A variable differs from the id of a file that was found.
    Disagrees,
    /// The file found is not sound.
    FileUnsound(Unsound),
    /// An id that fails the rule for a name: refused for every command.
    Form,
}

impl IdRefusal {
    /// `bf doctor` and `bf status` are spared all but the failure of the name rule.
    pub fn spared(&self) -> bool {
        !matches!(self, IdRefusal::Form)
    }
}

/// The answer of the resolution.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub id: Option<String>,
    pub source: SessionSource,
    pub refusal: Option<IdRefusal>,
    /// The folder as found, for `bf doctor`.
    pub folder: Folder,
    /// The live pids a scan found while the walk found none, for `bf doctor`.
    pub live_pids: Vec<u32>,
    /// Whether a variable was read because a sound folder held no live file.
    pub empty_folder: bool,
}

/// The two variables the fallback reads.
#[derive(Clone, Debug, Default)]
pub struct Vars {
    pub harness: Option<String>,
    pub engine: Option<String>,
}

impl Vars {
    pub fn from_env() -> Vars {
        let get = |n: &str| std::env::var(n).ok().filter(|v| !v.is_empty());
        Vars {
            harness: get(DATA.fallback_variable),
            engine: get("BF_SESSION"),
        }
    }
}

/// The session that runs this process, for a read of the panel and for nothing else. Claude Code runs the panel's reads with
/// no variable of the session, and on Linux it writes the start of a process in clock ticks, which [`resolve`] does not
/// take. It never refuses: where nothing sure is found the session stays unknown. The file can be behind the session for a
/// moment, such as at its start after `--continue`, so nothing else may rest on this.
pub fn for_the_panel(vars: &Vars) -> Option<String> {
    let Folder::Sound { dir, .. } = open_folder() else {
        return None;
    };
    if vars.harness.is_some() || vars.engine.is_some() {
        return None;
    }
    let mut pid = std::process::id();
    for _ in 0..MAX_STEPS {
        let found = read_file(&dir.join(crate::adapter::session_file_name(pid))).ok();
        if let Some(k) = found {
            if k.pid == pid as u64 && proc::is_the_one(pid, &k.proc_start) {
                return Some(k.session_id).filter(|id| valid_id(id));
            }
        }
        pid = proc::parent_of(pid).filter(|p| *p > 1 && *p != pid)?;
    }
    None
}

/// Resolve the id of this process from the disk and the variables.
pub fn resolve(vars: &Vars) -> Resolved {
    let folder = open_folder();
    let mut r = Resolved {
        id: None,
        source: SessionSource::None,
        refusal: None,
        folder: folder.clone(),
        live_pids: vec![],
        empty_folder: false,
    };
    // The walk, only through a sound folder.
    if let Folder::Sound { dir, .. } = &folder {
        let mut pid = std::process::id();
        for _ in 0..MAX_STEPS {
            let path = dir.join(crate::adapter::session_file_name(pid));
            if fs::symlink_metadata(&path).is_ok() {
                match read_file(&path) {
                    Ok(k) => {
                        if k.pid == pid as u64 && proc::matches_live(pid, &k.proc_start) {
                            if !valid_id(&k.session_id) {
                                r.refusal = Some(IdRefusal::Form);
                                return r;
                            }
                            let differs = [&vars.harness, &vars.engine]
                                .iter()
                                .any(|v| v.as_deref().is_some_and(|x| x != k.session_id));
                            if differs {
                                r.refusal = Some(IdRefusal::Disagrees);
                                return r;
                            }
                            r.id = Some(k.session_id);
                            r.source = SessionSource::HarnessFile;
                            return r;
                        }
                    }
                    Err(why) => {
                        r.refusal = Some(IdRefusal::FileUnsound(why));
                        return r;
                    }
                }
            }
            match proc::parent_of(pid) {
                Some(p) if p != 0 && p != pid && pid != 1 => pid = p,
                _ => break,
            }
        }
    }
    // No file was found.
    let any_var = vars.harness.is_some() || vars.engine.is_some();
    if any_var {
        match &folder {
            Folder::Unsound { part, case } => {
                r.refusal = Some(IdRefusal::Outside {
                    pids: vec![],
                    full: false,
                    unsound: Some((part.clone(), case)),
                });
                return r;
            }
            Folder::Sound { dir, .. } => {
                let s = scan(dir);
                r.live_pids = s.live.clone();
                if s.full || !s.live.is_empty() {
                    r.refusal = Some(IdRefusal::Outside {
                        pids: s.live,
                        full: s.full,
                        unsound: None,
                    });
                    return r;
                }
                r.empty_folder = true;
            }
            _ => {}
        }
    }
    if let (Some(a), Some(b)) = (&vars.harness, &vars.engine) {
        if a != b {
            r.refusal = Some(IdRefusal::VarsDiffer);
            return r;
        }
    }
    if let Some(v) = vars.harness.clone().or_else(|| vars.engine.clone()) {
        if !valid_id(&v) {
            r.refusal = Some(IdRefusal::Form);
            return r;
        }
        r.id = Some(v);
        r.source = SessionSource::Variable;
    }
    r
}
