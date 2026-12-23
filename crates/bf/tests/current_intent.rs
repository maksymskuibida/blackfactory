//! U-146 (D-51, D-69, R-4, R-9, S-11, S-12, S-20, J-1, TH-5): the workspace's current intent is the
//! human's. Every creation makes its intent current unless it carries `--do-not-make-current`,
//! archiving it leaves none, a switch with no session id sets it on words, and a command with no
//! session id and none current says that no intent is chosen and names the flag `--intent`.
//!
//! Every test goes through the real hook command and the real commands. The fixture's stand-in that
//! makes the flat first intent current (`Fx::stand_in_current`) is left out where a test speaks of a
//! workspace with none current: such a test passes `BF_TEST_NO_CURRENT` on every command.

use bf::session::current;
use std::fs;

















#[test]
fn an_old_project_has_no_current_intent() {
    use crate::old_project::OldProject;
    let op = OldProject::copy();
    let mut p = bf::store::Project::discover(&op.root).unwrap();
    p.state_base = Some(op.state_base.clone());
    // No path gives the flat first intent: not the reader of the record, nor the context.
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    let c = bf::session::Ctx::resolve(Some(&op.root), None, None).unwrap();
    assert_eq!(c.intent, None);
    // A record that names an intent that is gone, or archived, gives none as well.
    fs::write(
        current::file_in(&p.state_dir()),
        "{\"space\":\"default\",\"intent\":\"nowhere\"}",
    )
    .unwrap();
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    fs::write(current::file_in(&p.state_dir()), "not json").unwrap();
    assert_eq!(bf::session::workspace_current(&p).unwrap(), None);
    fs::remove_file(current::file_in(&p.state_dir())).unwrap();
    let o = op.run_bare(&["status", "--json"]);
    assert_eq!(o.code, 0, "{}", o.all());
    let v = o.json();
    assert!(v["intent"].is_null(), "{v}");
    assert_eq!(v["state"], "none-chosen-no-id", "{v}");
    assert_eq!(v["intents"][0]["intent"], "first", "{v}");
}

