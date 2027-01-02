//! The commands of the one flow that carry promises and gates: they gather the facts, ask the deciding
//! function of [`crate::flow`] and write what it allows. They add no rule of their own.

pub mod built;
pub mod change;
use crate::words::clauses;
pub mod decision;
mod declined;
pub use crate::state::flow as events;
pub mod final_facts;
pub mod final_page;
pub mod gate;
pub use crate::facts::gather;
pub mod in_chat;
mod kept_page;
mod kept_rounds;
pub mod listing;
pub mod mode;
pub mod on_commit;
pub use crate::facts::numbered;
pub use crate::facts::reasons;
pub use crate::facts::renamed;
pub use crate::facts::said;
pub use crate::facts::token;
pub use crate::standing::openlist;
pub use crate::standing::pagedata;
mod since;
mod uncounted;
pub use crate::state::snapshot;
pub mod verdict;
pub mod word;
mod yes;
