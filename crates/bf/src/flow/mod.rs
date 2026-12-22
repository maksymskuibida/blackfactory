//! The core of the one flow: the parser of the record format, the fingerprint of a promise, the hash of a
//! promise set, and (in later files) the one function that decides every fixed thing of the flow.
//!
//! Nothing here reads a file, a clock or the network. The parser takes text, the rest takes plain data. No
//! command is wired to this module yet; the commands gather the data, call it and act on its answer.

pub mod decide;
pub mod fingerprint;
pub mod page;

#[cfg(test)]
mod gen;
#[cfg(test)]
mod props;
