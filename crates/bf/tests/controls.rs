//! More attacks on the trust layer, and the ordinary commands that must keep working: the policy that
//! must not change unnoticed, transcripts, how `bf` may be called, the sandbox around checks, the
//! folders programs are found in, the main branch, tokens shown once, and false refusals.

use crate::common;
#[path = "support/wall_time.rs"]
mod wall_time;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

fn guard_decision(fx: &Fx, cwd: &Path, tool: &str, input: Value) -> String {
    guard_with(fx, cwd, tool, input, &[])
}

fn guard_with(fx: &Fx, cwd: &Path, tool: &str, input: Value, extra: &[&str]) -> String {
    let payload = json!({"tool_name": tool, "tool_input": input, "cwd": cwd.to_string_lossy()});
    let mut args = vec!["guard"];
    args.extend_from_slice(extra);
    let o = fx.bf_stdin(cwd, &args, &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    match o.stdout.trim() {
        "" | "{}" => "abstain".into(),
        s => serde_json::from_str::<Value>(s).unwrap()["hookSpecificOutput"]["permissionDecision"]
            .as_str()
            .unwrap()
            .to_string(),
    }
}

// ------------------------------------------------------------ the policy

// ------------------------------------------------------------ transcripts and how `bf` is called


// ------------------------------------------------------------ the sandbox around checks

fn sandbox_active(fx: &Fx) -> bool {
    let d = fx.bf(&["doctor", "--json"]).json();
    d["checks"].as_array().unwrap().iter().any(|c| {
        c["check"] == "sandbox" && c["note"].as_str().unwrap().contains("under sandbox-exec")
    })
}

#[test]
fn a_check_cannot_read_the_key_or_write_the_records_but_an_ordinary_script_passes() {
    let fx = Fx::new_real_with(Switch::All);
    let p = fx.project();
    let key = fx.state_dir().join("key");
    let secret = fs::read_to_string(&key).unwrap();
    fs::write(fx.root.join("ordinary.sh"), "#!/bin/sh\nd=$(mktemp -d)\necho hi > \"$d/a\"\ncat \"$d/a\" > out-inside-project.txt\ncat ordinary.sh > /dev/null\nrm -r \"$d\"\n").unwrap();
    fs::write(fx.root.join(".gitignore"), ".bf/\nout-inside-project.txt\n").unwrap();
    let rc = free_run(&p, "ordinary", &["sh", "ordinary.sh"], &fx.root);
    assert!(
        rc.passes(),
        "an ordinary script that reads and writes in its folder and its temporary folder must pass: {}",
        rc.v
    );
    if !sandbox_active(&fx) {
        eprintln!("note: no sandbox on this system; the receipts say sandbox = \"none\"");
        assert_eq!(rc.v["sandbox"], "none");
        return;
    }
    assert_eq!(rc.v["sandbox"], "sandbox-exec");
    // Reading the key fails and the key does not reach the receipt.
    let rc = free_run(&p, "steal", &["cat", key.to_str().unwrap()], &fx.root);
    assert_eq!(rc.v["exit"], 1, "{}", rc.v);
    assert!(!rc.passes());
    assert!(!rc.v.to_string().contains(secret.trim()));
    // The command cannot write under factory/ either.
    let planted = fx.root.join("factory/planted.txt");
    let rc = free_run(&p, "write", &["touch", planted.to_str().unwrap()], &fx.root);
    assert_eq!(rc.v["exit"], 1, "{}", rc.v);
    assert!(!rc.passes());
    assert!(!planted.exists());
}

#[test]
fn the_sandbox_costs_a_little_and_the_policy_can_switch_it_off() {
    let fx = Fx::sandboxed();
    let time = |n: usize, want: &str| {
        let p = fx.project();
        let mut v: Vec<f64> = (0..n)
            .map(|_| {
                let (rc, took) =
                    wall_time::measure(|| free_run(&p, "timed", &["true"], &fx.root));
                assert!(rc.passes(), "{}", rc.v);
                assert_eq!(rc.v["sandbox"], want);
                wall_time::ms(took)
            })
            .collect();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let active = sandbox_active(&fx);
    let with = time(7, if active { "sandbox-exec" } else { "none" });
    fx.set_policy("sandbox = true", "sandbox = false");
    assert!(!sandbox_active(&fx));
    let without = time(7, "none");
    println!("\na command for a verifier: median {with:.0} ms with the sandbox (active: {active}), {without:.0} ms without");
    wall_time::budget("a command with the sandbox", with, 5000.0);
    wall_time::budget("a command without the sandbox", without, 5000.0);
}

// ------------------------------------------------------------ the folders programs are found in

// ------------------------------------------------------------ tokens taken once

// ------------------------------------------------------------ the guard and ordinary commands

#[test]
fn the_state_folder_cannot_be_found_by_its_parent_or_by_variables() {
    let fx = Fx::new();
    let base = fx.state_base.to_string_lossy().to_string();
    assert_eq!(
        guard_decision(
            &fx,
            &fx.root,
            "Grep",
            json!({"pattern": "x", "path": base.clone()})
        ),
        "deny"
    );
    assert_eq!(
        guard_decision(
            &fx,
            &fx.root,
            "Read",
            json!({"file_path": fx.state_dir().join("head.json").to_string_lossy()})
        ),
        "deny"
    );
    for cmd in [
        "cat $BF_STATE_HOME/*/key",
        "cat $XDG_STATE_HOME/blackfactory/*/key",
        format!("cat {base}/*/key").as_str(),
    ] {
        assert_eq!(
            guard_decision(&fx, &fx.root, "Bash", json!({"command": cmd})),
            "deny",
            "{cmd}"
        );
    }
}

// ------------------------------------------------------------ the table counter, bad records, programs

