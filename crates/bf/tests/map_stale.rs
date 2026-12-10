//! `bf map stale` answers whether the unit map is behind the log, from a small cache beside the head,
//! and the Stop hook of the harness uses it to ask the conductor to republish the map.

mod common;
use common::*;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const URL: &str = "https://pages.example/map";

fn cache(fx: &Fx) -> PathBuf {
    fx.project().head_path().with_file_name("map-state.json")
}

fn stale(fx: &Fx) -> (i32, serde_json::Value) {
    let o = fx.bf(&["map", "stale", "--json"]);
    assert!(o.code == 0 || o.code == 1, "{}", o.all());
    (o.code, o.json())
}

#[test]
fn a_project_with_no_units_is_fresh() {
    let fx = Fx::new();
    let (code, v) = stale(&fx);
    assert_eq!((code, &v["stale"]), (0, &serde_json::json!(false)), "{v}");
    let o = fx.bf(&["map", "stale"]);
    // Every output of an intent names its space and its intent first (S-2).
    assert_eq!(
        (o.code, o.stdout.trim()),
        (0, "space: default  intent: first\nfresh")
    );
}

#[test]
fn the_first_publish_is_stale_with_since_zero_and_clears_when_the_map_is_recorded() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let (code, v) = stale(&fx);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["stale"], true, "{v}");
    assert_eq!(v["first"], true, "{v}");
    assert_eq!(v["since"], 0, "{v}");
    assert_eq!(v["page_url"], "", "{v}");
    assert_eq!(v["record_command"], "bf page set map <url>", "{v}");
    assert!(v["render_command"]
        .as_str()
        .unwrap()
        .starts_with("bf render map"));
    let text = fx.bf(&["map", "stale"]);
    assert_eq!(text.code, 1);
    assert!(
        text.stdout.contains("stale (first publish)"),
        "{}",
        text.stdout
    );
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stale(&fx).0, 0);
}

#[test]
fn a_map_change_after_the_publish_is_stale_with_the_directives_content() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stale(&fx).0, 0);
    fx.must(&["unit", "start", "U-1"]);
    let (code, v) = stale(&fx);
    assert_eq!(code, 1, "{v}");
    assert_eq!(v["first"], false, "{v}");
    assert_eq!(v["page_url"], URL, "{v}");
    assert_eq!(v["record_command"], format!("bf page set map {URL}"), "{v}");
    // The same content as the directive of `bf next`.
    let d = fx.must(&["next", "--json"]).json()["directives"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["action"] == "publish-map")
        .cloned()
        .unwrap();
    for k in [
        "since",
        "render_command",
        "page_url",
        "record_command",
        "note",
    ] {
        assert_eq!(d[k], v[k], "{k}");
    }
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stale(&fx).0, 0);
}

#[test]
fn the_cache_follows_every_append_and_is_rebuilt_when_missing_or_wrong() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    assert_eq!(stale(&fx).0, 1);
    assert!(cache(&fx).is_file(), "the first call writes the cache");
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stale(&fx).0, 0);
    let fresh_cache = fs::read_to_string(cache(&fx)).unwrap();
    fx.must(&["unit", "start", "U-1"]);
    assert_eq!(stale(&fx).0, 1);
    assert_ne!(fs::read_to_string(cache(&fx)).unwrap(), fresh_cache);
    let kept = fs::read_to_string(cache(&fx)).unwrap();
    // A missing cache is rebuilt to the same content.
    fs::remove_file(cache(&fx)).unwrap();
    assert_eq!(stale(&fx).0, 1);
    assert_eq!(fs::read_to_string(cache(&fx)).unwrap(), kept);
    // A cache that is not JSON, or that disagrees with the log, is replaced.
    fs::write(cache(&fx), "garbage").unwrap();
    assert_eq!(stale(&fx).0, 1);
    assert_eq!(fs::read_to_string(cache(&fx)).unwrap(), kept);
    let wrong = kept.replace("\"changed_seq\":", "\"changed_seq\":0,\"x\":");
    fs::write(
        cache(&fx),
        wrong.replace("\"count\":", "\"count\":1,\"y\":"),
    )
    .unwrap();
    assert_eq!(stale(&fx).0, 1);
    assert_eq!(fs::read_to_string(cache(&fx)).unwrap(), kept);
    // Recording the map after the cache was written is seen at once.
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stale(&fx).0, 0);
}

#[test]
fn a_gate_after_the_cache_was_written_is_seen() {
    let fx = Fx::tiny_project();
    fx.human("yes, make this a test run with simulated approvals");
    fx.must(&[
        "test-mode",
        "grant",
        "--quote",
        "yes, make this a test run with simulated approvals",
    ]);
    fx.must(&["run", "start"]);
    fx.answer_plan_questions();
    assert_eq!(stale(&fx).0, 0, "no plan gate open yet");
    fx.must(&["gate", "open", "plan"]);
    let (code, v) = stale(&fx);
    assert_eq!((code, &v["first"]), (1, &serde_json::json!(true)), "{v}");
}

#[test]
fn outside_a_project_the_command_is_refused_with_exit_two() {
    let tmp = tempfile::TempDir::new().unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_bf"))
        .args(["map", "stale"])
        .current_dir(tmp.path())
        .env("BF_STATE_HOME", tmp.path().join("s"))
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
}

fn hook(dir: &std::path::Path, stdin: &str, path: &str, state: &std::path::Path) -> (i32, String) {
    let script =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../harness/claude/hooks/map-stale.sh");
    // A harness session's variables on this machine must not decide the result: run detached from the
    // harness, `bf` refuses a command that carries them (as `common::hermetic` and `Fx` also scrub).
    let mut c = Command::new("sh")
        .env_remove("CLAUDE_CODE_SESSION_ID")
        .env_remove("BF_SESSION")
        .arg(script)
        .env("PATH", path)
        .env("CLAUDE_PROJECT_DIR", dir)
        .env("BF_STATE_HOME", state)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    c.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    let o = c.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).to_string(),
    )
}

/// A session file as the guard table reads it: the space and intent it is tied to and the conductor mark.
fn tie(fx: &Fx, id: &str, space: Option<&str>, intent: Option<&str>, conductor: bool) {
    let p = fx.project();
    let f = bf::session::files::SessionFile {
        space: space.map(str::to_string),
        intent: intent.map(str::to_string),
        conductor,
        ..Default::default()
    };
    bf::session::files::write(&p, id, &f).unwrap();
}

fn stop_map(fx: &Fx, payload: serde_json::Value) -> String {
    let o = fx.bf_stdin(&fx.root, &["hook", "stop-map"], &payload.to_string());
    assert_eq!(o.code, 0, "a hook always exits 0: {}", o.all());
    o.stdout.trim().to_string()
}

#[test]
fn the_stop_map_hook_blocks_only_the_conductor_session_of_the_intent_with_a_stale_map() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    assert_eq!(stale(&fx).0, 1, "the workspace's map is behind");
    let at = |id: &str| serde_json::json!({"session_id": id, "cwd": fx.root.to_string_lossy()});
    tie(&fx, "conductor", Some("default"), Some("first"), true);
    tie(&fx, "other", Some("default"), Some("first"), false);
    tie(&fx, "spaceonly", Some("default"), None, true);
    tie(&fx, "nowhere", None, None, false);
    // (a) the conductor of the intent: blocked, with the text from the strings file.
    let out = stop_map(&fx, at("conductor"));
    let v: serde_json::Value = serde_json::from_str(&out).expect(&out);
    assert_eq!(v["decision"], "block");
    assert!(v["reason"].as_str().unwrap().contains("Refresh the unit map"));
    // (c) no row, (d) a space only, (e) another session of the same intent, a tied session with no
    // conductor mark and no intent: all silent while the map is behind.
    for id in ["nobody", "spaceonly", "other", "nowhere"] {
        assert_eq!(stop_map(&fx, at(id)), "", "{id}");
    }
    // (f) no session id, an empty one, an agent of the conductor session, a stop already blocked once.
    assert_eq!(stop_map(&fx, serde_json::json!({"cwd": fx.root.to_string_lossy()})), "");
    assert_eq!(stop_map(&fx, at("")), "");
    let mut agent = at("conductor");
    agent["agent_id"] = serde_json::json!("a1");
    assert_eq!(stop_map(&fx, agent), "");
    let mut again = at("conductor");
    again["stop_hook_active"] = serde_json::json!(true);
    assert_eq!(stop_map(&fx, again), "");
    // (b) the conductor with a fresh map: silent.
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(stop_map(&fx, at("conductor")), "");
}

#[test]
fn the_stop_map_hook_answers_for_the_intent_the_session_is_tied_to_not_the_current_one() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    // A session tied to an intent that does not exist gets nothing, whatever the workspace's own map says.
    tie(&fx, "ghost", Some("default"), Some("missing"), true);
    let at = serde_json::json!({"session_id": "ghost", "cwd": fx.root.to_string_lossy()});
    assert_eq!(stop_map(&fx, at), "");
}

#[test]
fn the_stop_hook_script_calls_the_engine_and_otherwise_does_nothing() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    tie(&fx, "conductor", Some("default"), Some("first"), true);
    tie(&fx, "other", Some("default"), Some("first"), false);
    let bin_dir = PathBuf::from(env!("CARGO_BIN_EXE_bf"))
        .parent()
        .unwrap()
        .to_path_buf();
    let path = format!("{}:/usr/bin:/bin", bin_dir.display());
    let st = fx.state_base.clone();
    let body = |id: &str, active: &str| format!(r#"{{"session_id":"{id}","stop_hook_active":{active}}}"#);
    let (code, out) = hook(&fx.root, &body("conductor", "false"), &path, &st);
    assert_eq!(code, 0);
    let v: serde_json::Value = serde_json::from_str(out.trim()).expect(&out);
    assert_eq!(v["decision"], "block");
    assert!(v["reason"].as_str().unwrap().contains("Refresh the unit map"));
    // A session that is not the conductor, and a payload with no session, hear nothing.
    assert_eq!(hook(&fx.root, &body("other", "false"), &path, &st), (0, String::new()));
    assert_eq!(hook(&fx.root, "{}", &path, &st), (0, String::new()));
    // Already blocked once this turn: let the turn end.
    for s in [body("conductor", "true"), r#"{"session_id":"conductor","stop_hook_active": true}"#.to_string()] {
        assert_eq!(hook(&fx.root, &s, &path, &st), (0, String::new()));
    }
    // No bf on the path.
    let (c, o) = hook(&fx.root, &body("conductor", "false"), "/usr/bin:/bin", &st);
    assert_eq!((c, o.as_str()), (0, ""));
    // Not a factory project.
    let tmp = tempfile::TempDir::new().unwrap();
    assert_eq!(hook(tmp.path(), &body("conductor", "false"), &path, &st), (0, String::new()));
    // A fresh map.
    fx.must(&["page", "set", "map", URL]);
    assert_eq!(hook(&fx.root, &body("conductor", "false"), &path, &st), (0, String::new()));
}

fn data(fx: &Fx) -> serde_json::Value {
    let o = fx.must(&["map", "data", "--out", ".bf/pages/map-data", "--json"]);
    o.json()
}

#[test]
fn a_push_counts_as_a_map_update_up_to_the_position_its_data_was_built_at() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    fx.must(&["page", "set", "map", URL]);
    // Data built now; an event that lands after it is not covered by the push.
    let early = data(&fx)["covers"].as_u64().unwrap();
    fx.must(&["unit", "start", "U-1", "--json"]);
    let (code, v) = stale(&fx);
    assert_eq!((code, &v["push"]), (1, &serde_json::json!(true)), "{v}");
    let later = fx.bf(&["map", "pushed", "--covers", &early.to_string()]);
    assert_eq!(later.code, 0, "{}", later.all());
    assert_eq!(stale(&fx).0, 1, "the start came after the data");
    // A push built after the last change makes the map fresh, with no publish.
    let d2 = data(&fx);
    fx.must(&["map", "pushed", "--covers", &d2["covers"].to_string()]);
    assert_eq!(stale(&fx).0, 0);
    // The push is in the log as its own kind and the cache followed it.
    let log = fx.must(&["log", "--json"]).stdout;
    assert!(log.contains("map.pushed"), "{log}");
    fs::remove_file(cache(&fx)).unwrap();
    assert_eq!(stale(&fx).0, 0, "a rebuilt cache agrees");
}

#[test]
fn a_push_is_refused_without_a_live_map_page_or_past_the_end_of_the_log() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let o = fx.bf(&["map", "pushed", "--covers", "1"]);
    assert_eq!(o.code, 2, "{}", o.all());
    fx.must(&["page", "set", "map", URL]);
    let o = fx.bf(&["map", "pushed", "--covers", "999999"]);
    assert_eq!(o.code, 2, "{}", o.all());
    let o = fx.bf(&["map", "pushed", "--covers", "x"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn the_data_files_are_the_view_data_cut_into_rows_with_the_head_last() {
    let fx = Fx::tiny_project();
    fx.start_test_run();
    let d = data(&fx);
    let rows = d["rows"].as_array().unwrap();
    assert_eq!(rows.last().unwrap()["path"], "map-data/head", "{d}");
    assert_eq!(rows[0]["path"], "map-data/p0", "{d}");
    assert_eq!(
        d["record_command"],
        format!("bf map pushed --covers {}", d["covers"])
    );
    let read = |r: &serde_json::Value| -> serde_json::Value {
        serde_json::from_str(
            &fs::read_to_string(fx.root.join(r["file"].as_str().unwrap())).unwrap(),
        )
        .unwrap()
    };
    let head = read(rows.last().unwrap());
    assert_eq!(head["live_rev"], bf::events::MAP_LIVE_REV);
    assert_eq!(head["covers"], d["covers"]);
    assert_eq!(head["parts"].as_u64().unwrap() as usize, rows.len() - 1);
    let mut text = String::new();
    for (i, r) in rows[..rows.len() - 1].iter().enumerate() {
        let row = read(r);
        assert_eq!(
            (&row["rev"], row["i"].as_u64()),
            (&head["rev"], Some(i as u64))
        );
        assert!(serde_json::to_string(&row).unwrap().len() < 256 * 1024);
        text.push_str(row["text"].as_str().unwrap());
    }
    // The joined text is what `bf view map` prints (the build time aside).
    let mut joined: serde_json::Value = serde_json::from_str(&text).unwrap();
    let mut view = fx.must(&["view", "map"]).json();
    joined["built_at"] = serde_json::json!("");
    view["built_at"] = serde_json::json!("");
    assert_eq!(joined, view);
}
