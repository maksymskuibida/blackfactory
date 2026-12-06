//! The session (component: session): the context of a command.
//!
//! `Ctx` is what every command is handed: the space and the intent it acts on, the session id and
//! where the id came from and the conductor mark. The order is that of D-51: the flags `--space` and
//! `--intent` name what one call acts on; with none, the session's own file names them; and only a
//! command with no session id falls to the workspace's current intent (`current.json`), which is none
//! until an intent is created or chosen on the human's words, and is never the flat first intent of an
//! old project by itself. A session with an id and no file, or with a file that names nothing, is tied
//! to nothing and acts in no intent. The flags change no session (D-51).

pub mod current;
pub use current::workspace_current;
pub mod files;
pub mod home;
pub mod id;
pub mod notice;
pub mod proc;
pub mod state;

use crate::refusal::R;
use crate::store::layout::{self, Layout};
use crate::strings;
use std::path::Path;

/// Where the session id of a command came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionSource {
    /// The command has no session id: the workspace's current intent serves it.
    None,
    /// The harness's own file of the running session.
    HarnessFile,
    /// The harness's variable or `BF_SESSION`.
    Variable,
}

/// How the space and the intent of the context were named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Named {
    /// By the workspace's current intent.
    Workspace,
    /// By the flags of this one call.
    Flags,
    /// By the session's own file (D-51).
    Session,
}

/// The context of one command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ctx {
    /// The space the command acts on.
    pub space: String,
    /// The intent it acts on, or none when the workspace has no intent in hand.
    pub intent: Option<String>,
    /// The session id, when one is known.
    pub session_id: Option<String>,
    /// Where the session id came from.
    pub source: SessionSource,
    /// Whether the command runs in the conductor's session.
    pub conductor: bool,
    /// Whether the flags or the workspace named the space and the intent.
    pub named: Named,
    /// Whether the session is tied to nothing: no space and no intent (D-51).
    pub no_space: bool,
}

impl Ctx {
    /// The context of a command from its two flags, over the workspace at `root` (when there is one).
    /// A name that breaks the rules of D-48 is refused here, whatever the command.
    pub fn resolve(root: Option<&Path>, space: Option<&str>, intent: Option<&str>) -> R<Ctx> {
        Ctx::resolve_with(root, space, intent, true)
    }

    /// The context of the commands that never act on an intent (the guard): no current intent read.
    pub fn resolve_plain(root: Option<&Path>, space: Option<&str>, intent: Option<&str>) -> R<Ctx> {
        Ctx::resolve_with(root, space, intent, false)
    }

    /// The same, with the workspace's current intent read only when `with_current` (a command with no
    /// session id): it serves no session that has an id (D-51).
    fn resolve_with(
        root: Option<&Path>,
        space: Option<&str>,
        intent: Option<&str>,
        with_current: bool,
    ) -> R<Ctx> {
        let base = root.map(|r| Layout::new(r.to_path_buf()));
        let current = if with_current && intent.is_none() {
            root.and_then(current::of_root)
        } else {
            None
        };
        let named = if space.is_some() || intent.is_some() {
            Named::Flags
        } else {
            Named::Workspace
        };
        if let Some(s) = space {
            layout::check_space(s)?;
        }
        let space_name = match (space, &current) {
            (Some(s), _) => s.to_string(),
            (None, Some((cs, _))) => cs.clone(),
            (None, None) => layout::DEFAULT_SPACE.to_string(),
        };
        let intent_name = match intent {
            Some(i) => {
                // The flat first intent is the one reserved name allowed, and only where it lies.
                let flat = base.as_ref().is_some_and(|l| l.flat_exists)
                    && space_name == layout::DEFAULT_SPACE
                    && i == layout::FIRST_INTENT;
                if !flat {
                    layout::check_intent(&space_name, i)?;
                }
                Some(i.to_string())
            }
            // The workspace's current intent belongs to its own space; the flat first intent of an old
            // project is never current by itself (D-51).
            None => current
                .as_ref()
                .filter(|(cs, _)| *cs == space_name)
                .map(|(_, ci)| ci.clone()),
        };
        Ok(Ctx {
            space: space_name,
            intent: intent_name,
            session_id: None,
            source: SessionSource::None,
            conductor: false,
            named,
            no_space: false,
        })
    }

    /// The context of a command from its flags, the session's id and the session's file. A flag names
    /// the call's own space and intent; with no flag the session's file names them, else the workspace's
    /// current intent does, but only for a context with no session id (D-51, R-4). A session with an id and
    /// no file, or a file with no space and no intent, is tied to nothing.
    pub fn resolve_for(
        root: Option<&Path>,
        space: Option<&str>,
        intent: Option<&str>,
        resolved: &id::Resolved,
    ) -> R<Ctx> {
        let mut c = Ctx::resolve_with(root, space, intent, resolved.id.is_none())?;
        c.session_id = resolved.id.clone();
        c.source = resolved.source;
        let (Some(sid), Some(root)) = (resolved.id.as_deref(), root) else {
            return Ok(c);
        };
        let Some(dir) = crate::store::Project::state_dir_of_root(root) else {
            return Ok(c);
        };
        match files::read_in(&dir, sid)? {
            Some(f) => {
                c.conductor = f.conductor;
                if !c.from_flags() {
                    match f.space {
                        Some(sp) => {
                            c.space = sp;
                            c.intent = f.intent;
                            c.named = Named::Session;
                        }
                        None => {
                            // Tied to nothing: no space and no intent, and it stays so until the human's own words tie
                            // or move it (D-51).
                            c.intent = None;
                            c.no_space = true;
                        }
                    }
                }
            }
            None => {
                // A session with an id and no file is tied to nothing, whatever the workspace's
                // current intent and however many intents are open: the engine ties nothing on its
                // own (D-51). The current intent serves only a context with no session id.
                if !c.from_flags() {
                    c.intent = None;
                    c.no_space = true;
                }
            }
        }
        Ok(c)
    }

    /// Whether either flag named the space or the intent.
    pub fn from_flags(&self) -> bool {
        self.named == Named::Flags
    }

    /// Whether the call acts on an intent that its flags or its session named, and not the workspace's
    /// current one.
    pub fn names_place(&self) -> bool {
        self.named != Named::Workspace
    }
}

static RESOLVED: std::sync::OnceLock<id::Resolved> = std::sync::OnceLock::new();

/// The session's id of this command, resolved once (T-16): from the harness's file, else the variables.
pub fn current() -> &'static id::Resolved {
    RESOLVED.get_or_init(|| id::resolve(&id::Vars::from_env()))
}

/// The resolution, when this command made it (the binary does, at the start of a command).
pub fn current_if_resolved() -> Option<&'static id::Resolved> {
    RESOLVED.get()
}

/// Set the session's context in the files of the state folder once the project is open: a session with
/// an id and no file is given its file with no space and no intent, so its cost is read (C-9); nothing
/// is tied, and no mark is set (D-51).
pub fn settle(p: &crate::store::Project, c: &Ctx) -> R<()> {
    let Some(id) = c.session_id.as_deref() else {
        return Ok(());
    };
    if c.from_flags() {
        return Ok(());
    }
    if c.no_space && files::read(p, id)?.is_none() {
        files::settle_new(p, id)?;
    }
    Ok(())
}

/// The conductor mark is gained by the first event of the session's command that is no human turn, no
/// switch and no cost reading (D-51, TH-1).
pub fn note_event_kinds(p: &crate::store::Project, kinds: &[String]) {
    let Some(r) = current_if_resolved() else {
        return;
    };
    let Some(id) = r.id.as_deref() else { return };
    let works = kinds.iter().any(|k| {
        !k.starts_with("human.")
            && k != "session.switched"
            && k != "message.used"
            && k != "cost.recorded"
            // The listing, the acceptance, the drop and a put-back are the space's own events, not the
            // state of an intent: a session outside any intent writes them and keeps no mark (D-65).
            && !k.starts_with("space.edit.")
    });
    if works {
        let _ = files::mark_conductor(p, id);
    }
}

/// The refusal of the session's id, in its four parts (S-20).
pub fn refusal_for(r: &id::IdRefusal) -> crate::refusal::Fail {
    use crate::refusal::from_key;
    use id::IdRefusal::*;
    let harness = crate::adapter::DATA.fallback_variable;
    match r {
        Form => from_key("cli.refusal.session_id_form", &[]),
        Disagrees => from_key("cli.refusal.session_id_disagrees", &[]),
        VarsDiffer => from_key(
            "cli.refusal.session_vars_differ",
            &[("harness", harness), ("engine", "BF_SESSION")],
        ),
        FileUnsound(why) => from_key(
            "cli.refusal.session_file_unsound",
            &[(
                "why",
                &crate::strings::t(
                    &format!("cli.refusal.session_file_unsound.{}", why.key()),
                    &[],
                ),
            )],
        ),
        Outside {
            pids,
            full,
            unsound,
        } => {
            let list = pids
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            let folder = crate::adapter::DATA.session_dir;
            if let Some((part, case)) = unsound {
                let stem = "cli.refusal.session_outside_harness.folder_unsound";
                let way = crate::strings::t(
                    &format!("cli.refusal.way.session_folder_unsound.{case}"),
                    &[],
                );
                let why = crate::strings::t(&format!("{stem}.{case}"), &[]);
                return from_key(
                    stem,
                    &[
                        ("part", part),
                        ("why", &why),
                        ("way", &way),
                        ("folder", folder),
                    ],
                );
            }
            let stem = match (*full, pids.is_empty()) {
                (true, true) => "cli.refusal.session_outside_harness.full_none",
                (true, false) => "cli.refusal.session_outside_harness.full",
                _ => "cli.refusal.session_outside_harness",
            };
            from_key(stem, &[("pids", &list), ("folder", folder)])
        }
    }
}

/// The lines `bf doctor` gives about the session's id: where it came from, what the session folder
/// shows, and the reason other commands are refused (D-51). They carry no value of a variable, no
/// session id, no link target and no `procStart`.
pub fn doctor_lines() -> Vec<(String, String)> {
    use crate::strings::t;
    use id::{Folder, IdRefusal};
    let r = current();
    let name = strings::t("sweep_core.session.doctor_lines.1", &[]).to_string();
    let mut v: Vec<(String, String)> = Vec::new();
    let source = match (r.source, &r.refusal) {
        (SessionSource::HarnessFile, None) => "harness_file",
        (SessionSource::Variable, None) => "variable",
        _ => "none",
    };
    v.push((
        name.clone(),
        t(&format!("cli.doctor.session_source.{source}"), &[]),
    ));
    match &r.folder {
        Folder::NoHome => v.push((name.clone(), t("cli.doctor.session_no_home", &[]))),
        Folder::Absent => v.push((name.clone(), t("cli.doctor.session_no_folder", &[]))),
        Folder::Unsound { part, case } => {
            let why = t(
                &format!("cli.refusal.session_outside_harness.folder_unsound.{case}"),
                &[],
            );
            v.push((
                name.clone(),
                t(
                    "cli.doctor.session_folder_unsound",
                    &[("part", part), ("case", &why)],
                ),
            ));
        }
        Folder::Sound { dir, links } => {
            if r.empty_folder {
                v.push((name.clone(), t("cli.doctor.session_folder_empty", &[])));
            }
            for l in links {
                v.push((
                    name.clone(),
                    t("cli.doctor.session_folder_link", &[("part", l)]),
                ));
            }
            if matches!(r.refusal, Some(IdRefusal::Outside { full: true, .. }))
                || !r.live_pids.is_empty()
            {
                let s = id::scan(dir);
                if !r.live_pids.is_empty() && r.source == SessionSource::None {
                    let pids = r
                        .live_pids
                        .iter()
                        .map(|p| p.to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    v.push((
                        name.clone(),
                        t("cli.doctor.session_live_while_none", &[("pids", &pids)]),
                    ));
                }
                if s.full {
                    v.push((
                        name.clone(),
                        t(
                            "cli.doctor.session_folder_full",
                            &[
                                ("total", &s.total.to_string()),
                                ("count", &s.removable.len().to_string()),
                            ],
                        ),
                    ));
                    for (n, why) in &s.removable {
                        let line = match why {
                            Some(w) => t(
                                "cli.doctor.session_remove_file_why",
                                &[("name", n), ("why", w)],
                            ),
                            None => t("cli.doctor.session_remove_file", &[("name", n)]),
                        };
                        v.push((name.clone(), line));
                    }
                    for (n, why) in &s.keep {
                        v.push((
                            name.clone(),
                            t("cli.doctor.session_keep_file", &[("name", n), ("why", why)]),
                        ));
                    }
                }
            }
        }
    }
    if let Some(IdRefusal::VarsDiffer) = r.refusal {
        v.push((name.clone(), t("cli.doctor.session_vars_differ_line", &[])));
    }
    if let Some(ref rf) = r.refusal {
        if let crate::refusal::Fail::Refused(f) = refusal_for(rf) {
            v.push((
                name,
                t("cli.doctor.session_refused", &[("because", &f.because)]),
            ));
        }
    }
    v
}

/// The engine's refusal of the two switching commands from inside a working copy of a unit or a
/// checkpoint, whatever words they carry (C-3, D-51). Both the command and the tie call make it.
pub fn refuse_switch_in_working_copy(p: &crate::store::Project) -> R<()> {
    match crate::cli::real_zone(p) {
        Some((_, id)) => Err(crate::refusal::from_key(
            "cli.refusal.switch_from_working_copy",
            &[("copy", &id)],
        )),
        None => Ok(()),
    }
}
