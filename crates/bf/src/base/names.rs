//! What a name may look like when it becomes the name of a file.

/// A session id as a file name: letters, digits, `-` and `_` only, or `None`.
pub fn safe_name(s: &str) -> Option<&str> {
    (!s.is_empty()
        && s.len() <= 128
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
    .then_some(s)
}

/// Whether `name` may name a job: lower-case letters, digits, dots, hyphens and underscores, starting
/// with a letter or a digit.
pub fn is_name(name: &str) -> bool {
    let first = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    name.chars().next().is_some_and(first) && name.chars().all(|c| first(c) || ".-_".contains(c))
}
