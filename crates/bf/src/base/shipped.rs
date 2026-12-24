//! The files of the harness as this build of the engine ships them.

pub(crate) mod data {
    include!(concat!(env!("OUT_DIR"), "/harness_data.rs"));
}

/// The hash of the file this engine ships for a path below `.claude`.
pub(crate) fn shipped_hash(path: &str) -> Option<&'static str> {
    data::FILES
        .iter()
        .find(|(p, _)| *p == path)
        .map(|(_, h)| *h)
}
