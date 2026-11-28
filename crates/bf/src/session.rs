//! The session (component: session): the context of a command.
//!
//! `Ctx` is what every command is handed: the space and the intent it acts on, the session id and
//! where the id came from, the mark of a first tie and the conductor mark. Until the session's own
//! file is read (a later unit), a context is resolved from the two global flags `--space` and
//! `--intent` (D-69), and else from the workspace's current intent, which is the flat first intent
//! of an old project. The flags name what one call acts on and change no session (D-51).

pub mod home;

use crate::refusal::R;
use crate::store::layout::{self, Layout};
use std::path::Path;

/// Where the session id of a command came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionSource {
    /// No id is read yet: the session's own file is read by a later unit.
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
    /// Whether this command is the first tie of its session.
    pub first_tie: bool,
    /// Whether the command runs in the conductor's session.
    pub conductor: bool,
    /// Whether the flags or the workspace named the space and the intent.
    pub named: Named,
}

impl Ctx {
    /// The context of a command from its two flags, over the workspace at `root` (when there is one).
    /// A name that breaks the rules of D-48 is refused here, whatever the command.
    pub fn resolve(root: Option<&Path>, space: Option<&str>, intent: Option<&str>) -> R<Ctx> {
        let base = root.map(|r| Layout::new(r.to_path_buf()));
        let current_space = layout::DEFAULT_SPACE.to_string();
        let current_intent = base.as_ref().and_then(|l| l.intent.clone());
        let named = if space.is_some() || intent.is_some() {
            Named::Flags
        } else {
            Named::Workspace
        };
        if let Some(s) = space {
            layout::check_space(s)?;
        }
        let space_name = space.map(str::to_string).unwrap_or(current_space);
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
            // A named space with no named intent has no intent in hand; the workspace's current
            // intent belongs to its own space.
            None if space.is_some_and(|s| s != layout::DEFAULT_SPACE) => None,
            None => current_intent,
        };
        Ok(Ctx {
            space: space_name,
            intent: intent_name,
            session_id: None,
            source: SessionSource::None,
            first_tie: false,
            conductor: false,
            named,
        })
    }

    /// Whether either flag named the space or the intent.
    pub fn from_flags(&self) -> bool {
        self.named == Named::Flags
    }
}
