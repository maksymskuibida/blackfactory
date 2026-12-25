//! The core of the one flow: the parser of the record format, the fingerprint of a promise, the hash of a
//! promise set, and the one function that decides every fixed thing of the flow.
//!
//! Nothing here reads a file, a clock or the network. The parser takes text, the rest takes plain data. The
//! commands gather the data (`flowcmd::gather`), call this module and act on its answer.

pub mod above;
mod answer;
pub mod decide;
mod event;
pub mod fingerprint;
pub mod page;
mod read;
mod replay;
mod standing;

#[cfg(test)]
mod bounded;
#[cfg(test)]
mod gen;
#[cfg(test)]
mod joined;
#[cfg(kani)]
mod proofs;
#[cfg(test)]
mod props;
