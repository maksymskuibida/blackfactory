//! What a command acts on, as plain data. `session` works it out.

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
    /// Whether either flag named the space or the intent.
    pub fn from_flags(&self) -> bool {
        self.named == Named::Flags
    }
}
