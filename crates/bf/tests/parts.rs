//! A long table is checked by several tests, a part of its rows in each, so that no test runs long on a slow machine.

use std::time::Instant;

/// One part of a table: every row whose number, divided by `of`, leaves `at`. The parts together hold each row once.
#[derive(Clone, Copy)]
pub struct Part {
    at: usize,
    of: usize,
}

impl Part {
    pub fn named(all: &[&str], name: &str) -> Part {
        let at = all.iter().position(|n| *n == name).unwrap();
        Part { at, of: all.len() }
    }
    /// The rows of this part. The time of each is printed when the next one is asked for.
    pub fn cells<T>(self, rows: impl IntoIterator<Item = T>) -> impl Iterator<Item = T> {
        let mut rows = rows.into_iter().enumerate().filter(move |(i, _)| i % self.of == self.at);
        let mut last: Option<(usize, Instant)> = None;
        std::iter::from_fn(move || {
            if let Some((row, start)) = last.take() {
                println!("cell {row}: {} ms", start.elapsed().as_millis());
            }
            let (i, row) = rows.next()?;
            last = Some((i + 1, Instant::now()));
            Some(row)
        })
    }
}

/// `name [a b] => check;` makes the tests `name::a` and `name::b`, and each calls `check` with its [`Part`]. The number of
/// parts is the number of names, so no row is left without a test.
macro_rules! in_parts {
    ($($(#[$about:meta])* $name:ident [$($part:ident)+] => $check:expr;)+) => { $(
        $(#[$about])*
        mod $name {
            use super::*;
            const PARTS: &[&str] = &[$(stringify!($part)),+];
            $(
                #[test]
                fn $part() {
                    let check: fn(crate::parts::Part) = $check;
                    check(crate::parts::Part::named(PARTS, stringify!($part)));
                }
            )+
        }
    )+ };
}
pub(crate) use in_parts;

#[test]
fn the_parts_of_a_table_hold_each_row_once() {
    for of in 1..10 {
        for rows in 0..25 {
            let mut all: Vec<usize> = (0..of).flat_map(|at| Part { at, of }.cells(0..rows).collect::<Vec<_>>()).collect();
            all.sort();
            assert_eq!(all, (0..rows).collect::<Vec<_>>(), "{rows} rows in {of} parts");
        }
    }
}
