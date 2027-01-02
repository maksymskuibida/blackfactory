//! The logs as files: their lines, the kinds of line, which file is which log, and reading and checking them.

pub mod append;
pub(crate) mod before_the_key;
pub mod damage;
pub mod ending;
pub mod kinds;
pub mod lines;
pub mod load;
pub mod once;
pub mod open_copy;
pub(crate) mod parts;
pub mod place;
#[cfg(feature = "test_seam")]
pub mod probe;
pub(crate) mod remembered;
pub(crate) mod seals;
pub(crate) mod sidecar;
pub mod tail;
pub mod taking;
