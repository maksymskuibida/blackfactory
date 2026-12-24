//! Numbers in words.

use crate::strings::t;

/// Numbers in order, with those that follow each other as one range.
pub fn ranges(numbers: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for n in numbers {
        match out.last_mut() {
            Some((_, to)) if *to + 1 == *n => *to = *n,
            _ => out.push((*n, *n)),
        }
    }
    let shown = out.into_iter().map(|(from, to)| match from == to {
        true => from.to_string(),
        false => t(
            "rebuild.left_out.range",
            &[("from", &from.to_string()), ("to", &to.to_string())],
        ),
    });
    shown.collect::<Vec<_>>().join(", ")
}
