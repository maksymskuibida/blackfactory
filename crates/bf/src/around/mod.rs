//! The parts around the deciding core of the one flow: the hook table and what it
//! does, the notices before a command, the cleanup list and its sizes, the harness check. Every part here
//! is a function over plain data; the commands and the dispatcher that call them are wired elsewhere.
//! Nothing here adds a rule: a "no" of the engine comes only from the deciding function.

pub mod checklist;
pub mod harness;
pub mod ledger;
pub mod progress;
pub mod sizes;
pub mod waiting;
pub mod worktrees;
