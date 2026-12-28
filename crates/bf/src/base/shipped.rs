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

/// Whether an earlier release shipped this content at a path below `.claude`. The hash of an agent file is that of its text
/// without the settings of the human.
pub(crate) fn an_earlier_release_had(path: &str, hash: &str) -> bool {
    data::RELEASED
        .iter()
        .any(|(p, all)| *p == path && all.contains(&hash))
}

/// Whether a file with this content is the product's own: word for word what this engine or an earlier release ships at
/// the path. Any other content is somebody's, and comes before the human.
pub(crate) fn is_the_products(path: &str, hash: &str) -> bool {
    shipped_hash(path) == Some(hash) || an_earlier_release_had(path, hash)
}
