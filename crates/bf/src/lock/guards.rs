//! The locks a command takes with its context (C-49, D-244). A guard borrows the context while it lives.
//!
//! The deciding lock of the intent's log takes the lock, renews the context under it and returns a `Locked`
//! guard, through which every ask goes. The leaf locks and the lock of a sync return a `Held`, which offers
//! no ask, so while one is held the context cannot be asked at all.

use super::{ordered, state_leaf as base_state_leaf, EngineLock, Rank};
use crate::events::Item;
use crate::refusal::R;
use crate::statecache::Cx;
use serde_json::Value;
use std::marker::PhantomData;

/// What a held leaf may take after it: nothing.
pub struct LeafHold;
/// What a held lock of a sync may take after it: every log of the workspace at once (`LogsHeld`).
pub struct SyncHold;

/// The lock of the intent's log held, with the renewed context mutably borrowed.
pub struct Locked<'a> {
    cx: &'a mut Cx,
    _lock: EngineLock,
}

impl Locked<'_> {
    pub fn state(&mut self) -> R<&crate::state::fold::State> {
        self.cx.state()
    }
    pub fn project(&self) -> &crate::store::Project {
        self.cx.project()
    }
    pub fn log_lines(&mut self) -> R<Vec<Value>> {
        self.cx.log_lines()
    }
    pub fn receipts(&mut self) -> R<Vec<crate::evidence::Receipt>> {
        self.cx.receipts()
    }
    pub fn append(&mut self, items: Vec<Item>) -> R<Vec<Value>> {
        self.cx.append(items)
    }
}

/// The lock of the intent's log, and the context renewed under it. The state needs the workspace's, whose
/// lock ranks before this one, so a context that has not read it reads it first; the renewal reads the
/// intent's log alone.
pub fn intent_log<'a>(cx: &'a mut Cx, what: &str) -> R<Locked<'a>> {
    cx.load_workspace(what)?;
    let lock = super::intent_log(cx.project(), what)?;
    // A renewal that fails lets the lock go with the dropped `lock`.
    cx.renew_scoped(false)?;
    Ok(Locked { cx, _lock: lock })
}

/// The workspace lock held, with the renewed context mutably borrowed. Every ask is in order under it, so the context
/// itself is handed on.
pub struct Workspace<'a> {
    cx: &'a mut Cx,
    _lock: EngineLock,
}

impl Workspace<'_> {
    pub fn cx(&mut self) -> &mut Cx {
        self.cx
    }
    /// The lock itself, for a write that asks to see it held.
    pub fn lock(&self) -> &EngineLock {
        &self._lock
    }
    pub fn project(&self) -> &crate::store::Project {
        self.cx.project()
    }
}

/// The workspace lock, and the context renewed under it.
pub fn workspace<'a>(cx: &'a mut Cx, what: &str) -> R<Workspace<'a>> {
    let lock = super::workspace(cx.project(), what)?;
    cx.freshen();
    Ok(Workspace { cx, _lock: lock })
}

/// The locks a decision holds from the judging of the human's words to its last event: the workspace lock and, for words
/// that lie in the log of an intent, the lock of that log. They live longer than one borrow of the context.
pub struct Decision {
    _workspace: EngineLock,
    _log: Option<EngineLock>,
}

/// The locks of a decision, in the one order, and the context renewed under them. `own` is the project at the intent
/// whose log holds the words.
pub fn decision(
    cx: &mut Cx,
    own: Option<&crate::store::Project>,
    workspace: &str,
    log: &str,
) -> R<Decision> {
    let ws = super::workspace(cx.project(), workspace)?;
    let own = own.map(|q| super::intent_log(q, log)).transpose()?;
    cx.freshen();
    Ok(Decision {
        _workspace: ws,
        _log: own,
    })
}

/// The lock of a code repository. It orders the writes of git there and guards no log, so the context stays free for
/// every ask while it is held.
pub fn repo(cx: &mut Cx, name: &str, what: &str) -> R<EngineLock> {
    super::repo(cx.project(), name, what)
}

/// A lock held that borrows the context and offers no ask.
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.log_lines(); }
/// ```
///
/// The same ask on the guard of the log compiles.
///
/// ```
/// use bf::lock::guards::*;
/// fn f(mut g: Locked<'_>) { let _ = g.log_lines(); }
/// ```
pub struct Held<'a, K = LeafHold> {
    cx: &'a mut Cx,
    _lock: EngineLock,
    _kind: PhantomData<K>,
}

impl<'a, K> Held<'a, K> {
    fn new(cx: &'a mut Cx, lock: EngineLock) -> Held<'a, K> {
        Held {
            cx,
            _lock: lock,
            _kind: PhantomData,
        }
    }
}

/// A leaf lock of the state folder.
pub fn state_leaf<'a>(cx: &'a mut Cx, file: &str, what: &str) -> R<Held<'a>> {
    let l = base_state_leaf(cx.project(), file, what)?;
    Ok(Held::new(cx, l))
}

/// The step lock of a sync of the factory's state, taken bare: one sync at a time.
pub fn sync<'a>(cx: &'a mut Cx, what: &str) -> R<Held<'a, SyncHold>> {
    let p = cx.project();
    let l = ordered(p, Rank::Step, p.state_dir().join("sync.lock"), what, false)?;
    Ok(Held::new(cx, l))
}

/// The workspace lock and the log lock of every intent, held at once, so that no log of the workspace
/// grows or is read while git moves the files on disk. It offers no ask: what the context holds may be
/// behind the files when it drops.
pub struct LogsHeld<'a> {
    _cx: &'a mut Cx,
    _locks: Vec<EngineLock>,
}

impl<'a> Held<'a, SyncHold> {
    /// Take the locks of every log, in the one order: the workspace lock, then the log locks by the
    /// place of the intent.
    pub fn every_log(&mut self, what: &str) -> R<LogsHeld<'_>> {
        let p = self.cx.project();
        let mut locks = vec![ordered(
            p,
            Rank::Workspace,
            p.workspace_lock_path("locks/workspace.lock"),
            what,
            false,
        )?];
        let mut files = vec![p.engine_lock_file("log.lock")];
        for (space, intent) in crate::store::layout::intents_of(&p.root) {
            let q = p.clone().with_intent(&space, &intent)?;
            files.push(q.engine_lock_file("log.lock"));
        }
        files.sort();
        files.dedup();
        for file in files {
            locks.push(ordered(p, Rank::Log, file, what, false)?);
        }
        Ok(LogsHeld {
            _cx: self.cx,
            _locks: locks,
        })
    }
}
