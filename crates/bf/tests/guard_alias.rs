//! The guard reads a cargo alias the line sets by every form a shell has, so a finding is not filed as the
//! human's through one: `export`, `declare`, `typeset`, `read`, `printf -v`, and also `env NAME=...`,
//! `readonly -x` and `local -x`, with the name written out or read at run time.

use bf::guard::decide;
use bf::strings::t;
use serde_json::{json, Value};

const ROOT: &str = "/nonexistent-root";

fn table() -> Value {
    json!({"v": 1, "root": ROOT, "allow": "abstain", "protected": [],
        "repos": [{"path": ROOT}], "work_prefix": "/nonexistent-root/.bf/work", "deny_commands": []})
}

fn run(cmd: &str) -> bf::guard::Decision {
    let v = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "session_id": "s1",
        "cwd": ROOT, "agent_type": "builder"});
    decide(&v, &table())
}

fn is_filing_refusal(d: &bf::guard::Decision) -> bool {
    let a = [("agent", "builder")];
    !d.allow
        && (d.reason.contains(&t("human_finding.guard.because", &a))
            || d.reason.contains(&t("human_finding.guard.opaque.because", &a)))
}

#[test]
fn an_alias_set_through_env_readonly_or_local_is_read_like_an_export() {
    for cmd in [
        "env CARGO_ALIAS_X='run --' cargo x checkpoint finding K-1 --human --quote x",
        "env 'CARGO_ALIAS_X=run -- checkpoint finding --human' cargo x K-1 --quote x",
        "readonly -x CARGO_ALIAS_X='run --'; cargo x checkpoint finding K-1 --human --quote x",
        "local -x CARGO_ALIAS_X='run -- checkpoint finding --human'; cargo x K-1 --quote x",
        // The name read at run time.
        "env \"$N=run --\" cargo x checkpoint finding K-1 --human --quote x",
        "env \"$N=run -- checkpoint finding --human\" cargo x K-1 --quote x",
        "readonly -x $N='run --'; cargo x checkpoint finding K-1 --human --quote x",
        "local -x $N='run --'; cargo x checkpoint finding K-1 --human --quote x",
        "export $N='run -- checkpoint finding --human'; cargo x K-1 --quote x",
        "printf -v $N 'run -- checkpoint finding --human'; export $N; cargo x K-1 --quote x",
        // A literal name whose value `read` or `printf -v` fills.
        "printf -v CARGO_ALIAS_X 'run -- checkpoint finding --human'; export CARGO_ALIAS_X; cargo x K-1",
        "read CARGO_ALIAS_X <<< 'run --'; export CARGO_ALIAS_X; cargo x checkpoint finding K-1 --human",
    ] {
        let d = run(cmd);
        assert!(is_filing_refusal(&d), "{cmd}: {}", d.reason);
    }
}

#[test]
fn ordinary_variables_and_aliases_that_file_nothing_stay_free() {
    for cmd in [
        "env \"$N=build\" cargo x",
        "env RUST_LOG=debug cargo test",
        "readonly -x LEVEL=debug; cargo test",
        "local -x CARGO_ALIAS_X=build; cargo x",
    ] {
        let d = run(cmd);
        assert!(!is_filing_refusal(&d), "{cmd}: {}", d.reason);
    }
}
