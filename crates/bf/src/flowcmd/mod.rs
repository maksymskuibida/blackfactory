//! The commands of the one flow that carry promises and gates: they gather the facts, ask the deciding
//! function of [`crate::flow`] and write what it allows. They add no rule of their own.

pub mod change;
use crate::words::clauses;
pub mod decision;
mod declined;
pub mod events;
pub mod gate;
pub mod gather;
pub mod listing;
pub mod mode;
pub mod moved;
pub mod numbered;
pub mod openlist;
pub mod pagedata;
pub mod reasons;
pub mod renamed;
pub mod said;
pub mod snapshot;
pub mod token;
pub mod verdict;
pub mod word;
