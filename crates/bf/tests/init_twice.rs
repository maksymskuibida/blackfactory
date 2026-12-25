//! `bf init` can run twice, and git ignores the derived folder.

use crate::common;
use common::*;
use std::fs;

#[test]
fn init_is_idempotent_and_ignores_the_derived_folder() {
    let fx = Fx::new_real();
    let gi = fs::read_to_string(fx.root.join(".gitignore")).unwrap();
    assert_eq!(gi.lines().filter(|l| l.trim() == ".bf/").count(), 1);
    let o = fx.must(&["init"]);
    assert!(o.stdout.contains("already initialised"));
    let gi = fs::read_to_string(fx.root.join(".gitignore")).unwrap();
    assert_eq!(gi.lines().filter(|l| l.trim() == ".bf/").count(), 1);
    assert!(fx.root.join(".bf/guard.json").exists() && fx.state_dir().join("key").exists());
    assert!(
        !fx.root.join(".bf/key").exists(),
        "the key lives outside the project"
    );
    // The private key and derived files never show up in git status.
    let st = git(&fx.root, &["status", "--porcelain"]);
    assert!(!st.contains(".bf"), "{st}");
}
