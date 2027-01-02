//! What the lines of the logs mean. An intent's log folds into [`fold::State`], the workspace log into
//! [`workspace::WorkspaceState`], and the lines of the one flow are read by [`flow`].

pub mod absent;
pub mod checks;
pub(crate) mod decode;
pub(crate) mod delivered;
pub mod duties;
pub mod flow;
pub mod fold;
pub mod hooks;
mod memo;
pub mod numbers;
pub mod own_words;
pub mod reached;
pub mod receipts;
pub mod registry;
pub mod rounds;
pub mod rows;
pub mod rulefiles;
pub mod said;
pub mod said_when;
pub mod snapshot;
pub mod summary;
pub mod way;
pub mod who;
pub mod workspace;
