//! What a name may look like when it becomes the name of a file.

/// A session id as a file name: letters, digits, `-` and `_` only, or `None`.
pub fn safe_name(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(s)
}
