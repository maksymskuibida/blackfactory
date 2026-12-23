//! Probes of the K-3 checkpoint review, round 1. Each test asserts the right answer, so a probe that
//! exposes a fault fails until the fault is fixed.

use crate::common;
use common::*;
use std::fs;









// ---- the guard



/// p5: git itself refuses `--cacheinfo=<mode>,<object>,<path>`, so the guard's reading of the two
/// forms git takes is whole. The probe fails if a git that takes the form appears.
#[test]
fn probe_p5_git_takes_no_cacheinfo_with_an_equals_sign() {
    let tmp = tempfile::TempDir::new().unwrap();
    let scratch = tmp.path().join("g");
    fs::create_dir_all(&scratch).unwrap();
    git(&scratch, &["init", "-q"]);
    fs::write(scratch.join("t"), "/etc/hosts").unwrap();
    let blob = git(&scratch, &["hash-object", "-w", "t"]);
    let o = std::process::Command::new("git")
        .current_dir(&scratch)
        .args(["update-index", "--add", &format!("--cacheinfo=120000,{blob},a.rs")])
        .output()
        .unwrap();
    assert!(!o.status.success(), "git took the form with an equals sign");
}

// ---- the replay of a fix opening (R-94)


