//! A screen kind with no driver guide is driven with tools the human approves at the ui gate: a
//! driver decision proposes them, the ui gate refuses to open without one, the ui gate page shows it,
//! and only the content the gate approved counts as approved.

mod common;
use common::Fx;
use std::fs;

const SCREEN: &str = "id=\"S-1\"\nkind=\"screen\"\ntitle=\"The voice prompt\"\ninterface=\"voice\"\n";
const DRIVER: &str = "id=\"D-1\"\nkind=\"decision\"\ntitle=\"Driver for voice\"\nstage=\"ui\"\ndriver=\"voice\"\ntools=[\"say\", \"whisper-cli\"]\nchosen=\"Speak the prompt with say, record the answer, read it back with whisper-cli.\"\n";

/// Only the built-result UI/UX verification on: it is the one that uses the approved tools.
fn only_built_uiux(fx: &Fx) {
    let changes: Vec<String> = bf::checks::all()
        .iter()
        .filter(|c| c.name != "built-uiux-verification")
        .map(|c| format!("{}=off:not needed in this test", c.name))
        .collect();
    let mut a: Vec<&str> = vec!["checks", "propose"];
    a.extend(changes.iter().map(|x| x.as_str()));
    fx.must(&a);
    fx.human("Yes, switch the others off.");
    fx.must(&["checks", "set", "--quote", "switch the others off"]);
}

fn replace(fx: &Fx, kind: &str, text: &str) {
    let f = fx.root.join("replace.toml");
    fs::write(&f, text).unwrap();
    let o = fx.bf(&["record", "put", kind, "--file", f.to_str().unwrap(), "--replace"]);
    assert_eq!(o.code, 0, "{}", o.all());
}

fn drivers(fx: &Fx) -> serde_json::Value {
    fx.must(&["uiux", "drivers", "--json"]).json()["drivers"].clone()
}

#[test]
fn a_driver_decision_names_its_kind_its_tools_and_its_steps() {
    let fx = Fx::new();
    for (bad, says) in [
        ("id=\"D-1\"\nkind=\"decision\"\ntitle=\"t\"\ntools=[\"say\"]\nchosen=\"x\"\n", "set `driver`"),
        ("id=\"D-1\"\nkind=\"decision\"\ntitle=\"t\"\ndriver=\"voice\"\nchosen=\"x\"\n", "needs `tools`"),
        ("id=\"D-1\"\nkind=\"decision\"\ntitle=\"t\"\ndriver=\"voice\"\ntools=[\"say\"]\n", "needs `chosen`"),
        ("id=\"D-1\"\nkind=\"decision\"\ntitle=\"t\"\ndriver=\"web\"\ntools=[\"curl\"]\nchosen=\"x\"\n", "has a driver guide"),
    ] {
        let o = fx.put("decision", bad);
        assert_ne!(o.code, 0, "{bad}: {}", o.all());
        assert!(o.all().contains(says), "{bad}: {}", o.all());
    }
    let o = fx.put("decision", DRIVER);
    assert_eq!(o.code, 0, "{}", o.all());
}

#[test]
fn the_ui_gate_needs_a_driver_decision_for_a_kind_with_no_guide_and_approving_it_approves_the_tools()
{
    let fx = Fx::with_checks();
    only_built_uiux(&fx);
    assert_eq!(fx.put("screen", SCREEN).code, 0);
    // A guided kind takes no decision.
    let o = fx.put("screen", "id=\"S-2\"\nkind=\"screen\"\ntitle=\"The page\"\ninterface=\"web\"\n");
    assert_eq!(o.code, 0, "{}", o.all());
    let o = fx.refused(&["gate", "open", "ui"]);
    assert!(o.stderr.contains("`voice` has no driver guide"), "{}", o.stderr);
    assert!(!o.stderr.contains("`web`"), "{}", o.stderr);
    let d = drivers(&fx);
    assert_eq!(d.as_array().unwrap().len(), 1, "{d}");
    assert_eq!(d[0]["kind"], "voice");
    assert_eq!(d[0]["decision"], serde_json::Value::Null, "{d}");

    assert_eq!(fx.put("decision", DRIVER).code, 0);
    fx.must(&["gate", "open", "ui"]);
    // The page shows the decision for the human, in its own section.
    let v = fx.must(&["view", "gate", "ui", "--json"]).json();
    let sec = v["sections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "decision")
        .unwrap_or_else(|| panic!("a drivers section: {v}"))
        .clone();
    assert_eq!(sec["title"], "Drivers", "{sec}");
    assert!(sec["hint"].as_str().unwrap().contains("approves them"), "{sec}");
    assert_eq!(sec["rows"][0]["id"], "D-1", "{sec}");
    // Proposed, not yet approved.
    assert_eq!(drivers(&fx)[0]["approved"], false);
    fx.human("I approve the ui gate.");
    fx.must(&["gate", "approve", "ui", "--quote", "I approve the ui gate."]);
    let d = drivers(&fx);
    assert_eq!(d[0]["decision"], "D-1", "{d}");
    assert_eq!(d[0]["approved"], true, "{d}");
    assert_eq!(d[0]["tools"][1], "whisper-cli", "{d}");
    // A changed decision is no longer what the human approved.
    replace(&fx, "decision", &DRIVER.replace("whisper-cli", "another-tool"));
    assert_eq!(drivers(&fx)[0]["approved"], false);
}

#[test]
fn the_ui_gate_asks_for_no_driver_decision_while_the_built_verification_is_off() {
    let fx = Fx::with_checks();
    let changes: Vec<String> = bf::checks::all()
        .iter()
        .map(|c| format!("{}=off:not needed in this test", c.name))
        .collect();
    let mut a: Vec<&str> = vec!["checks", "propose"];
    a.extend(changes.iter().map(|x| x.as_str()));
    fx.must(&a);
    fx.human("Yes, switch them off.");
    fx.must(&["checks", "set", "--quote", "switch them off"]);
    assert_eq!(fx.put("screen", SCREEN).code, 0);
    fx.must(&["gate", "open", "ui"]);
}

#[test]
fn a_desktop_screen_on_macos_has_a_guide_and_on_another_platform_needs_a_driver_decision() {
    let fx = Fx::with_checks();
    only_built_uiux(&fx);
    let mac = "id=\"S-1\"\nkind=\"screen\"\ntitle=\"The menu bar item\"\ninterface=\"desktop\"\nplatform=\"macOS\"\n";
    assert_eq!(fx.put("screen", mac).code, 0);
    assert_eq!(drivers(&fx).as_array().unwrap().len(), 0);
    fx.must(&["gate", "open", "ui"]);
    let fx = Fx::with_checks();
    only_built_uiux(&fx);
    let linux = mac.replace("macOS", "linux");
    assert_eq!(fx.put("screen", &linux).code, 0);
    let o = fx.refused(&["gate", "open", "ui"]);
    assert!(o.stderr.contains("`desktop` has no driver guide"), "{}", o.stderr);
    // A desktop driver decision is allowed: desktop has a guide only on macOS.
    let d = "id=\"D-1\"\nkind=\"decision\"\ntitle=\"Driver for desktop\"\ndriver=\"desktop\"\ntools=[\"xdotool\"]\nchosen=\"Click the tray item with xdotool.\"\n";
    let o = fx.put("decision", d);
    assert_eq!(o.code, 0, "{}", o.all());
    fx.must(&["gate", "open", "ui"]);
}
