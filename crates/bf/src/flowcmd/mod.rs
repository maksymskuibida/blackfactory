//! The commands of the one flow that carry promises and gates: they gather the facts, ask the deciding
//! function of `flow` and act on its answer. No rule of the flow lives here: a "no" is the function's
//! reason put into words, and a plain input error names the place.
//!
//! This part holds the helpers the commands share: the snapshot of a gate and the page data of a gate.

pub mod pagedata;
pub mod snapshot;
