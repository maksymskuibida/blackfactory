//! Probe of K-20: the commit checks of the consistency script read only the `text` field, so a gone
//! ID or an old title quoted in an acceptance line, a decision option or a threat mitigation goes unreported.

use serde_json::json;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

fn git(dir: &Path, args: &[&str]) {
    let ok = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t"])
        .args(args)
        .current_dir(dir)
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok);
}

#[test]
fn probe_k20_gone_id_and_old_title_in_acceptance_are_reported() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("factory/spaces/s/intents/i/records");
    fs::create_dir_all(&dir).unwrap();
    for (id, title) in [("R-1", "The old name"), ("R-3", "Third")] {
        let body = format!("id = \"{id}\"\nkind = \"requirement\"\ntitle = \"{title}\"\n");
        fs::write(dir.join(format!("{id}.toml")), body).unwrap();
    }
    git(tmp.path(), &["init", "-q", "-b", "main"]);
    git(tmp.path(), &["add", "."]);
    git(tmp.path(), &["commit", "-q", "-m", "records"]);
    let now = json!({"space": "s", "intent": "i", "items": [
        {"id": "R-1", "kind": "requirement", "title": "The new name", "links": []},
        {"id": "R-2", "kind": "requirement", "title": "Second", "links": [], "text": "",
         "acceptance": ["As R-3 says, The old name holds."]}
    ]});
    let file = tmp.path().join("records.json");
    fs::write(&file, now.to_string()).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../harness/claude/skills/design-consistency/scripts/consistency.py");
    let out = Command::new("python3")
        .arg(script)
        .arg("--in")
        .arg(&file)
        .arg("--repo")
        .arg(tmp.path())
        .output()
        .unwrap();
    let said = String::from_utf8(out.stdout).unwrap();
    assert!(said.contains("gone-id R-2 names R-3"), "said: {said:?}");
    assert!(said.contains("old-title R-2 names the old title of R-1"), "said: {said:?}");
}
