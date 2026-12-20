//! The rank-typed guards of the deciding locks (C-49, D-244). A deciding lock (`rotation`, `turn` and
//! `unit_report` of rank Step, `engine`, `workspace` and the exclusive `intent_log`) takes the command's
//! context, takes its lock, renews the context as far as the one order allows, and returns a `Locked`
//! guard typed by its rank. While the guard lives every ask goes through it; when it drops the lock goes.
//!
//! The repository locks and the inner leaves take the context too and return `Held`, which offers no ask,
//! so while a bare one is held the context cannot be asked at all. Taken through a deciding guard they
//! return `HeldIn` (a repository lock, through which deciding locks may be taken in the order) or `LeafIn`
//! (an inner leaf), which offer the asks of that guard (renewed when it was taken). A `LeafIn` offers,
//! besides, the takes of the locks its outer guard holds, again and no other (see `HoldsWorkspace`,
//! `HoldsLog`), so no leaf nests a lock the thread does not hold.
//!
//! The old forms in `lock` (`engine(p, what)` and the others) stay beside these until the callers are
//! converted (K-24).

use super::{
    ordered, ordered_ex, rotation_path, state_leaf as base_state_leaf, tokens as base_tokens,
    turn_path, unit_report_path, EngineLock, Rank,
};
use crate::events::{Item, Place};
use crate::plan::Plan;
use crate::refusal::R;
use crate::statecache::{ColdCx, Cx, FileFacts};
use crate::store::Project;
use serde_json::Value;
use std::marker::PhantomData;

/// The rank markers of the guards.
pub struct Step;
pub struct Engine;
pub struct Workspace;
/// The intent's log lock taken with no workspace guard outside it: the intent's cells only.
pub struct Log;
/// The intent's log lock taken through a workspace guard: every ask is current.
pub struct LogIn;

/// What a held repository lock may take after it (the deciding locks); an inner leaf is `LeafHold`.
pub struct RepoHold;
pub struct LeafHold;

/// The ranks whose guard holds the workspace lock: a leaf taken through it may take it again.
pub trait HoldsWorkspace {}
impl HoldsWorkspace for Workspace {}
impl HoldsWorkspace for LogIn {}

/// The ranks whose guard holds the intent's log lock, and the guard a leaf then takes it again as.
pub trait HoldsLog {}
impl HoldsLog for Log {}
impl HoldsLog for LogIn {}

/// The ranks whose guard may take the workspace lock inside it.
pub trait NestsWorkspace {}
impl NestsWorkspace for Step {}
impl NestsWorkspace for Engine {}
impl NestsWorkspace for Workspace {}
impl NestsWorkspace for RepoHold {}

/// The ranks whose guard may take the intent's log lock inside it, and the guard it then gets.
pub trait NestsLog {
    type Under;
}
impl NestsLog for Step {
    type Under = Log;
}
impl NestsLog for Engine {
    type Under = Log;
}
impl NestsLog for Workspace {
    type Under = LogIn;
}
impl NestsLog for Log {
    type Under = Log;
}
impl NestsLog for LogIn {
    type Under = LogIn;
}
impl NestsLog for RepoHold {
    type Under = Log;
}

/// Marks the guards that offer the asks of the context: every `Locked` and `HeldIn`, no `Held`.
pub trait OffersAsk {}

/// A deciding lock held, with the renewed context mutably borrowed.
pub struct Locked<'a, K> {
    cx: &'a mut Cx,
    _lock: EngineLock,
    _rank: PhantomData<K>,
}

/// A repository lock or an inner leaf held bare: it borrows the context and offers no ask.
///
/// It compiles to ask nothing: the same function on a guard that offers the ask compiles,
///
/// ```
/// use bf::lock::guards::*;
/// fn f(mut g: Locked<'_, Engine>) { let _ = g.state(); let _ = g.registry(); }
/// ```
///
/// and on a `Held` it does not.
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.state(); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.plan(); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.registry(); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.workspace_state(); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.records(None); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.workspace("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_>) { let _ = h.intent_log("x"); }
/// ```
///
/// A repository lock held bare offers no ask either; it takes the deciding locks after it, and asks
/// through them.
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_, RepoHold>) { let _ = h.state(); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut h: Held<'_, RepoHold>) { let _ = h.registry(); }
/// ```
pub struct Held<'a, K = LeafHold> {
    cx: &'a mut Cx,
    _lock: EngineLock,
    _kind: PhantomData<K>,
}

/// A repository lock taken through the deciding guard of rank `K`: the order lets deciding locks be taken
/// after it, through it.
pub struct HeldIn<'a, K> {
    cx: &'a mut Cx,
    _lock: EngineLock,
    _rank: PhantomData<K>,
}

/// An inner leaf taken through the deciding guard of rank `K`: it offers that guard's asks and the takes
/// again of the locks that guard holds, and no lock the thread does not hold.
///
/// A leaf under the engine guard takes the engine lock again.
///
/// ```
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Engine>) { let _ = l.engine("x"); let _ = l.state(); }
/// ```
///
/// It takes neither the workspace lock nor the log lock, which it does not hold: taken after a leaf, they
/// would run against the order the session switch takes them in.
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Engine>) { let _ = l.workspace("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Engine>) { let _ = l.intent_log("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Step>) { let _ = l.workspace("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Step>) { let _ = l.intent_log("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Workspace>) { let _ = l.intent_log("x"); }
/// ```
///
/// ```compile_fail,E0599
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, Log>) { let _ = l.workspace("x"); }
/// ```
///
/// What it holds, it takes again.
///
/// ```
/// use bf::lock::guards::*;
/// fn f(mut l: LeafIn<'_, LogIn>) { let _ = l.workspace("x"); let _ = l.intent_log("x"); }
/// fn g(mut l: LeafIn<'_, Workspace>) { let _ = l.workspace("x"); }
/// fn h(mut l: LeafIn<'_, Log>) { let _ = l.intent_log("x"); }
/// ```
pub struct LeafIn<'a, K> {
    cx: &'a mut Cx,
    _lock: EngineLock,
    _rank: PhantomData<K>,
}

fn seal<K>(cx: &mut Cx, lock: EngineLock, workspace: bool) -> R<Locked<'_, K>> {
    // A renewal that fails lets the lock go with the dropped `lock`.
    cx.renew_scoped(workspace)?;
    Ok(Locked {
        cx,
        _lock: lock,
        _rank: PhantomData,
    })
}

/// Take the intent's engine lock and renew. The engine lock is taken only through this function (and
/// `Locked<Step>::engine`, which is the same take under a step guard).
pub fn engine<'a>(cx: &'a mut Cx, what: &str) -> R<Locked<'a, Engine>> {
    let p = cx.project();
    let l = ordered(
        p,
        Rank::Engine,
        p.engine_lock_file("engine.lock"),
        what,
        false,
    )?;
    seal(cx, l, true)
}

/// Take the intent's log lock for the guard of kind `K`. The workspace cell is filled before the lock is
/// taken, under a shared hold of the workspace lock the order allows there (or refused when a later rank is
/// held): once the log lock is held the order allows no read of the workspace log, so no ask under it
/// reads that log, and a read refused by the order is never run with no lock (F-884).
fn take_log<'a, K>(cx: &'a mut Cx, what: &str) -> R<Locked<'a, K>> {
    if !cx.workspace_loaded() {
        let p = cx.project();
        let _ws = ordered(
            p,
            Rank::Workspace,
            p.workspace_lock_path("locks/workspace.lock"),
            what,
            true,
        )?;
        cx.workspace()?;
    }
    let p = cx.project();
    let l = ordered(p, Rank::Log, p.engine_lock_file("log.lock"), what, false)?;
    seal(cx, l, false)
}

/// Take the workspace lock exclusively and renew: the workspace log is read under that hold and the
/// intent's log under a shared one.
pub fn workspace<'a>(cx: &'a mut Cx, what: &str) -> R<Locked<'a, Workspace>> {
    let p = cx.project();
    let l = ordered(
        p,
        Rank::Workspace,
        p.workspace_lock_path("locks/workspace.lock"),
        what,
        false,
    )?;
    seal(cx, l, true)
}

/// Take the intent's log lock exclusively and renew the intent's cells. No workspace log is read, since
/// its lock ranks below this one.
pub fn intent_log<'a>(cx: &'a mut Cx, what: &str) -> R<Locked<'a, Log>> {
    take_log(cx, what)
}

/// The step lock of a log's rotation.
pub fn rotation<'a>(cx: &'a mut Cx, place: Place, what: &str) -> R<Locked<'a, Step>> {
    let p = cx.project();
    let l = ordered(p, Rank::Step, rotation_path(p, place), what, false)?;
    seal(cx, l, true)
}

/// The step lock of a checkpoint's landing turn, taken with no wait: none at once, and no renewal, while
/// a turn of that checkpoint runs.
pub fn turn<'a>(cx: &'a mut Cx, k: &str) -> R<Option<Locked<'a, Step>>> {
    let p = cx.project();
    match ordered_ex(p, Rank::Step, turn_path(p, k), "", false, true)? {
        Some(l) => Ok(Some(seal(cx, l, true)?)),
        None => Ok(None),
    }
}

/// The step lock of the report on one unit.
pub fn unit_report<'a>(cx: &'a mut Cx, unit: &str) -> R<Locked<'a, Step>> {
    let p = cx.project();
    let what = crate::strings::t("report.lock.subject_unit", &[("unit", unit)]);
    let l = ordered(p, Rank::Step, unit_report_path(p, unit), &what, false)?;
    seal(cx, l, true)
}

/// A repository's lock, taken bare.
pub fn repo<'a>(cx: &'a mut Cx, name: &str, what: &str) -> R<Held<'a, RepoHold>> {
    let l = super::repo(cx.project(), name, what)?;
    Ok(Held::new(cx, l))
}

/// The lock of the role-token file, taken bare.
pub fn tokens(cx: &mut Cx) -> R<Held<'_>> {
    let l = base_tokens(cx.project())?;
    Ok(Held::new(cx, l))
}

/// A leaf lock of the state folder, taken bare.
pub fn state_leaf<'a>(cx: &'a mut Cx, file: &str, what: &str) -> R<Held<'a>> {
    let l = base_state_leaf(cx.project(), file, what)?;
    Ok(Held::new(cx, l))
}

/// The lock of the note of the main branch, taken bare.
pub fn main_note_file<'a>(cx: &'a mut Cx, what: &str) -> R<Held<'a>> {
    let l = super::main_note_file(cx.project(), what)?;
    Ok(Held::new(cx, l))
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

impl<'a, K> HeldIn<'a, K> {
    fn new(cx: &'a mut Cx, lock: EngineLock) -> HeldIn<'a, K> {
        HeldIn {
            cx,
            _lock: lock,
            _rank: PhantomData,
        }
    }
}

impl<'a, K> LeafIn<'a, K> {
    fn new(cx: &'a mut Cx, lock: EngineLock) -> LeafIn<'a, K> {
        LeafIn {
            cx,
            _lock: lock,
            _rank: PhantomData,
        }
    }
}

/// A deciding lock taken inside a held repository lock goes through its `Held`.
impl<'a> Held<'a, RepoHold> {
    pub fn workspace(&mut self, what: &str) -> R<Locked<'_, Workspace>> {
        workspace(self.cx, what)
    }
    pub fn intent_log(&mut self, what: &str) -> R<Locked<'_, Log>> {
        intent_log(self.cx, what)
    }
}

/// The takes of deciding locks inside a guard (and inside a repository lock taken through it), in the order.
macro_rules! nests {
    ($t:ident) => {
        impl<'a, K: NestsWorkspace> $t<'a, K> {
            pub fn workspace(&mut self, what: &str) -> R<Locked<'_, Workspace>> {
                workspace(self.cx, what)
            }
        }
        impl<'a, K: NestsLog> $t<'a, K> {
            pub fn intent_log(&mut self, what: &str) -> R<Locked<'_, K::Under>> {
                take_log(self.cx, what)
            }
        }
    };
}
nests!(Locked);
nests!(HeldIn);

impl<'a> Locked<'a, Step> {
    /// The intent's engine lock, taken through the step guard and renewed again (C-49: the landing turn,
    /// the repair and `bf checkpoint sync|fix|close` take it so).
    pub fn engine(&mut self, what: &str) -> R<Locked<'_, Engine>> {
        engine(self.cx, what)
    }
}

/// The takes again of the locks the outer guard holds, on a leaf taken through it. Each is the same hold
/// to the order, and renews as any deciding lock.
impl<'a> LeafIn<'a, Engine> {
    pub fn engine(&mut self, what: &str) -> R<Locked<'_, Engine>> {
        engine(self.cx, what)
    }
}
impl<'a, K: HoldsWorkspace> LeafIn<'a, K> {
    pub fn workspace(&mut self, what: &str) -> R<Locked<'_, Workspace>> {
        workspace(self.cx, what)
    }
}
impl<'a, K: HoldsLog> LeafIn<'a, K> {
    pub fn intent_log(&mut self, what: &str) -> R<Locked<'_, K>> {
        take_log(self.cx, what)
    }
}

impl<'a, K> Locked<'a, K> {
    /// A repository's lock, taken through this guard.
    pub fn repo(&mut self, name: &str, what: &str) -> R<HeldIn<'_, K>> {
        let l = super::repo(self.cx.project(), name, what)?;
        Ok(HeldIn::new(self.cx, l))
    }
    pub fn tokens(&mut self) -> R<LeafIn<'_, K>> {
        let l = base_tokens(self.cx.project())?;
        Ok(LeafIn::new(self.cx, l))
    }
    pub fn state_leaf(&mut self, file: &str, what: &str) -> R<LeafIn<'_, K>> {
        let l = base_state_leaf(self.cx.project(), file, what)?;
        Ok(LeafIn::new(self.cx, l))
    }
    pub fn main_note_file(&mut self, what: &str) -> R<LeafIn<'_, K>> {
        let l = super::main_note_file(self.cx.project(), what)?;
        Ok(LeafIn::new(self.cx, l))
    }
}

/// The asks the intent's own cells answer, on every guard.
macro_rules! log_asks {
    ($t:ident, $k:ty) => {
        impl<'a> OffersAsk for $t<'a, $k> {}
        impl<'a> $t<'a, $k> {
            pub fn project(&self) -> &Project {
                self.cx.project()
            }
            pub fn state(&mut self) -> R<&crate::events::State> {
                self.cx.state()
            }
            pub fn plan(&mut self) -> R<&Plan> {
                self.cx.plan()
            }
            pub fn records(&mut self, kind: Option<&crate::schema::Kind>) -> R<Vec<Value>> {
                self.cx.records(kind)
            }
            pub fn receipts(&mut self) -> R<&[crate::evidence::Receipt]> {
                self.cx.receipts()
            }
            pub fn facts(&mut self) -> R<&FileFacts> {
                self.cx.facts()
            }
            pub fn summary(&self, space: &str, name: &str) -> R<crate::summary::Summary> {
                self.cx.summary(space, name)
            }
            pub fn append(&mut self, items: Vec<Item>) -> R<Vec<Value>> {
                self.cx.append(items)
            }
            pub fn write_record(&mut self, rec: &Value) -> R<()> {
                self.cx.write_record(rec)
            }
            pub fn write_receipt(&mut self, v: Value) -> R<Value> {
                self.cx.write_receipt(v)
            }
        }
    };
}

/// The asks of the workspace state, on the guards whose renewal reads the workspace log.
macro_rules! full_asks {
    ($t:ident, $k:ty) => {
        log_asks!($t, $k);
        impl<'a> $t<'a, $k> {
            pub fn workspace_state(&mut self) -> R<&crate::events::WorkspaceState> {
                self.cx.workspace()
            }
            pub fn registry(&mut self) -> R<&crate::intents::Registry> {
                self.cx.registry()
            }
            pub fn turns(&mut self) -> R<(String, crate::events::State)> {
                self.cx.turns()
            }
            pub fn append_workspace(&mut self, items: Vec<(String, Value)>) -> R<Vec<Value>> {
                self.cx.append_workspace(items)
            }
            /// The cold form for a signed step: the guard's lock is the one the decision is taken under.
            pub fn cold(&mut self) -> R<ColdCx<'_>> {
                self.cx.cold()
            }
        }
    };
}

full_asks!(Locked, Step);
full_asks!(Locked, Engine);
full_asks!(Locked, Workspace);
full_asks!(Locked, LogIn);
log_asks!(Locked, Log);
full_asks!(HeldIn, Step);
full_asks!(HeldIn, Engine);
full_asks!(HeldIn, Workspace);
full_asks!(HeldIn, LogIn);
log_asks!(HeldIn, Log);
full_asks!(LeafIn, Step);
full_asks!(LeafIn, Engine);
full_asks!(LeafIn, Workspace);
full_asks!(LeafIn, LogIn);
log_asks!(LeafIn, Log);
