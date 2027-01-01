//! The parts around the deciding core of the one flow: the hook table and what it
//! does, the notices before a command, the cleanup list and its sizes, the harness check. Every part here
//! is a function over plain data; the commands and the dispatcher that call them are wired elsewhere.
//! Nothing here adds a rule: a "no" of the engine comes from the deciding function, or from a rule that the lead set.

pub mod actions;
pub mod back_text;
pub mod checklist;
pub(crate) mod chosen;
pub use crate::standing::cleanup;
pub mod duties;
pub mod harness;
pub mod hooktable;
pub mod intent_rules;
pub(crate) mod job_branch;
pub(crate) mod job_work;
pub mod jobs_read;
pub use crate::standing::ledger_view as ledger;
pub(crate) mod ledger_data;
pub mod limits;
pub mod notices;
pub mod paths;
pub mod placed;
pub mod policy;
pub mod progress;
pub mod pulse;
pub mod reading;
pub mod rule_words;
pub mod setters;
pub use crate::standing::sizes;
pub mod space_rules;
pub(crate) mod states;
pub use crate::standing::waiting;
pub(crate) mod view;
pub mod wake;
pub mod watch;
pub use crate::project::worktrees;
pub use crate::state::way;
