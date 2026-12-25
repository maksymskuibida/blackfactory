//! The one test program. `build.rs` lists every other file in `tests/` as a module here,
//! so each old test file is a module of the same name and `cargo test timing::` still selects it.

// The helpers in `tests/common` are declared here once; a test file says `use crate::common;`.
// Some files under `tests/support` are still loaded by more than one test file.
#![allow(clippy::duplicate_mod)]

mod common;

include!(concat!(env!("OUT_DIR"), "/test_modules.rs"));
