//! Verification of the light flow: what the verifier is asked to check, the content it checks it on,
//! and the receipts it brings back. The deciding function lives elsewhere; this module only gathers
//! facts for it and acts on its answer.

pub mod abandon;
pub mod brief;
pub mod checkout;
pub mod checks;
pub use crate::facts::content;
pub mod kept;
pub mod proof;
pub mod record;
pub mod results;
pub mod start;
pub mod summary;
pub mod tokens;
