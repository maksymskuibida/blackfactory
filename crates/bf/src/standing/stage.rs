//! How far an intent is, and what it waits for, by its own facts.

use super::own;
use super::waiting::{waiting, Wait};
use crate::facts::gather::{gather_any, gather_log, Want};
use crate::refusal::R;
pub use crate::state::summary::State;
use crate::statecache::Cx;
use crate::store::Project;

/// The kind of wait of an approved design whose build waits for the human's word.
pub const BUILD: &str = "build";

/// What an intent's own log says about it.
#[derive(Clone, Debug)]
pub struct Derived {
    pub state: State,
    /// The kinds of what it waits for, from its own state.
    pub waits: Vec<String>,
    /// The page of the approved final gate held no promise.
    pub nothing_checked: bool,
}

/// Derive the state of the intent `space`/`name` from its log, its records and the lines without a seal.
pub fn derive(cx: &Cx, space: &str, name: &str) -> R<Derived> {
    derive_at_cx(&mut cx.of_intent(space, name)?)
}

/// The same for the intent in hand.
pub fn derive_at(q: &Project) -> R<Derived> {
    derive_at_cx(&mut Cx::uncached(q))
}

fn derive_at_cx(cx: &mut Cx) -> R<Derived> {
    if crate::store::shape::of(cx.project()) == crate::store::shape::Shape::Old {
        return Ok(Derived {
            state: State::Old,
            waits: Vec::new(),
            nothing_checked: false,
        });
    }
    // One record that does not read must not take the whole list away. The log alone still says how far the intent is,
    // and which promises changed is then not known.
    let (mut g, unread) = match gather_any(cx, Want::default()) {
        Ok(g) => (g, false),
        Err(_) => (gather_log(cx)?, true),
    };
    let now = own::standing(cx, &mut g)?;
    let on_human = waiting(&now, Vec::new());
    let mut waits = Vec::new();
    if on_human.iter().any(|w| matches!(w, Wait::Gate(_))) {
        waits.push("gate".to_string());
    }
    if now.build_held {
        waits.push(BUILD.to_string());
    }
    if on_human.iter().any(|w| match w {
        Wait::Change(_) => !unread,
        Wait::Entry(_) => true,
        _ => false,
    }) {
        waits.push("list".to_string());
    }
    if unread {
        waits.push("records".to_string());
    }
    Ok(Derived {
        state: if now.finished {
            State::Complete
        } else if now.design_approved {
            State::Building
        } else {
            State::Design
        },
        waits,
        nothing_checked: now.final_of_nothing().is_some(),
    })
}
