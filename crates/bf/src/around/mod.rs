//! The parts around the deciding core of the one flow: the hook table and what it
//! does, the notices before a command, the cleanup list and its sizes, the harness check. Every part here
//! is a function over plain data; the commands and the dispatcher that call them are wired elsewhere.
//! Nothing here adds a rule: a "no" of the engine comes from the deciding function, or from a rule that the lead set.

pub mod actions;
pub mod checklist;
pub mod cleanup;
pub mod duties;
pub mod harness;
pub mod hooktable;
pub mod intent_rules;
pub mod ledger;
pub mod limits;
pub mod notices;
pub mod paths;
pub mod placed;
pub mod policy;
pub mod progress;
pub mod pulse;
pub mod rule_words;
pub mod setters;
pub mod sizes;
pub mod space_rules;
pub mod waiting;
pub mod wake;
pub mod watch;
pub mod way;
pub mod who;
pub mod worktrees;
