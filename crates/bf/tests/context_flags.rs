//! The `--space` and `--intent` flags: the names they take and what they act on.

use crate::common;
use bf::session::SessionSource;
use common::*;

#[test]
fn context_without_flags_is_no_intent_until_the_human_names_one() {
    // U-146 (D-51): the flat first intent of an old project is never the current intent by itself, so
    // the context of a command with no flag and no session id names none (was: the flat first intent).
    let fx = Fx::new();
    let c = bf::session::resolve(Some(&fx.root), None, None).unwrap();
    assert_eq!(c.space, "default");
    assert_eq!(c.intent, None);
    assert_eq!(c.source, SessionSource::None);
    assert!(!c.conductor && !c.from_flags());
    let c = bf::session::resolve(Some(&fx.root), None, Some("first")).unwrap();
    assert_eq!(c.intent.as_deref(), Some("first"));
}

#[test]
fn context_takes_the_flags_and_checks_the_names() {
    let fx = Fx::new();
    let c = bf::session::resolve(Some(&fx.root), Some("docs"), Some("site")).unwrap();
    assert_eq!(c.space, "docs");
    assert_eq!(c.intent.as_deref(), Some("site"));
    assert!(c.from_flags());
    let c = bf::session::resolve(Some(&fx.root), Some("docs"), None).unwrap();
    assert_eq!(c.intent, None);
    assert!(bf::session::resolve(Some(&fx.root), Some("Bad Name"), None).is_err());
    assert!(bf::session::resolve(Some(&fx.root), Some("log"), None).is_err());
}

#[test]
fn a_bad_flag_name_is_refused_by_the_command() {
    let fx = Fx::new();
    let o = fx.bf(&["status", "--space", "Bad Name"]);
    assert_eq!(o.code, 2, "{}", o.all());
}

#[test]
fn the_flag_naming_the_first_intent_acts_on_it() {
    let fx = Fx::new();
    let plain = fx.bf(&["status"]);
    let named = fx.bf(&["status", "--intent", "first", "--space", "default"]);
    assert_eq!(plain.code, 0, "{}", plain.all());
    assert_eq!(plain.stdout, named.stdout);
}

#[test]
fn a_space_flag_without_an_intent_is_refused_and_changes_nothing() {
    let fx = Fx::new();
    let before = bf::state::workspace::workspace_count(&fx.project()).unwrap();
    let o = fx.bf(&["status", "--space", "docs"]);
    assert_ne!(o.code, 0, "{}", o.all());
    assert!(o.all().contains("--intent"), "{}", o.all());
    assert_eq!(bf::state::workspace::workspace_count(&fx.project()).unwrap(), before);
    let named = fx.bf(&["status", "--space", "default"]);
    assert_eq!(named.code, 0, "{}", named.all());
}
