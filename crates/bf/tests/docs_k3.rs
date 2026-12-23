//! The documents and instruction files say what the third checkpoint's code does. Each test reads
//! the shipped text and checks the lines the unit promises.

use std::fs;
use std::path::{Path, PathBuf};

fn repo(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(rel)
}

#[test]
fn each_harness_instruction_file_stays_within_two_hundred_lines() {
    for dir in ["harness/claude/skills", "harness/claude/agents"] {
        let mut stack = vec![repo(dir)];
        while let Some(d) = stack.pop() {
            for e in fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().map(|x| x == "md").unwrap_or(false) {
                    let n = fs::read_to_string(&p).unwrap().lines().count();
                    assert!(n <= 200, "{} has {n} lines", p.display());
                }
            }
        }
    }
}
