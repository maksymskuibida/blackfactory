//! D-241, R-123 acceptance 3: the four `panel_install` tests that run long on a loaded machine have each a
//! run timeout of their own in `.config/nextest.toml`, at or below the limit the plan names for it from the
//! CI history. This test reads the file and fails, naming the test, when one has no override in a profile
//! or its run timeout (the `slow-timeout` period times `terminate-after`) is over its limit.
//!
//! A run timeout is not a timing limit of the budget (D-222); a real slowdown past the limit still fails.
//! nextest takes a setting from the profile's own overrides first, then the default profile's overrides,
//! then the profile's own value, then the default profile's value; this reads it in that order.

use std::fs;
use std::path::Path;

/// The four tests and their limits in seconds: about six times the highest of the last 40 CI runs.
const LIMITS: [(&str, u64); 4] = [
    (
        "the_panel_is_installed_into_a_project_by_the_rule_of_the_other_files",
        120,
    ),
    ("the_panel_is_installed_into_a_workspace", 120),
    (
        "a_change_in_another_copy_of_the_harness_does_not_reach_the_installs",
        90,
    ),
    (
        "the_map_stop_hook_is_installed_once_and_the_projects_own_hooks_stay",
        90,
    ),
];

/// The run timeout in seconds of a `slow-timeout` value: the period times `terminate-after`; none when the
/// value does not say both.
fn run_timeout(v: &toml::Value) -> Option<u64> {
    let t = v.as_table()?;
    let period = t.get("period")?.as_str()?;
    let secs: u64 = period.strip_suffix('s')?.parse().ok()?;
    let times = t.get("terminate-after")?.as_integer()?;
    Some(secs * u64::try_from(times).ok()?)
}

/// The run timeout an override of `overrides` gives `test` (the first one that names it alone).
fn from_overrides(overrides: Option<&toml::Value>, test: &str) -> Option<Option<u64>> {
    let want = format!("test(=panel_install::{test})");
    overrides?
        .as_array()?
        .iter()
        .find(|o| o.get("filter").and_then(|f| f.as_str()) == Some(want.as_str()))
        .and_then(|o| o.get("slow-timeout"))
        .map(run_timeout)
}

/// Every override of `profile` that sets `slow-timeout` with a filter other than the four exact ones and
/// other than an exact filter on a test outside `panel_install`: nextest takes the first override that
/// matches a test, so such a filter (`all()`, `test(/^panel_install::/)`, a `package(...)`) could
/// give a panel_install test a run timeout this file does not see.
fn broad_overrides(name: &str, profile: &toml::Value) -> Vec<String> {
    let Some(list) = profile.get("overrides").and_then(|o| o.as_array()) else {
        return Vec::new();
    };
    list.iter()
        .filter(|o| o.get("slow-timeout").is_some())
        .filter_map(|o| o.get("filter").and_then(|f| f.as_str()).or(Some("")))
        .filter(|f| {
            let four = LIMITS
                .iter()
                .any(|(t, _)| *f == format!("test(=panel_install::{t})"));
            // Only a single `test(=<name>)` with no operator and no second predicate is an exact filter.
            let other_exact = f.strip_prefix("test(=").and_then(|r| r.strip_suffix(')')).is_some_and(|inner| {
                !inner.contains([' ', '|', '&', '(', ')', '!']) && !inner.contains("panel_install")
            });
            !four && !other_exact
        })
        .map(|f| {
            format!(
                "profile {name}: an override with the filter `{f}` sets slow-timeout and could give a panel_install test a run timeout this test does not see"
            )
        })
        .collect()
}

/// What is wrong with the file `text`: one line for each test and profile that is over its limit or has no
/// override, and one for each broader override that sets `slow-timeout`. The empty list means the file holds.
fn problems(text: &str) -> Vec<String> {
    let doc: toml::Table = text.parse().expect("nextest.toml is TOML");
    let profiles = doc["profile"].as_table().expect("profiles");
    let default = profiles.get("default").expect("the default profile");
    let mut found = Vec::new();
    for (name, profile) in profiles {
        found.extend(broad_overrides(name, profile));
        for (test, limit) in LIMITS {
            let own = from_overrides(profile.get("overrides"), test);
            let inherited = from_overrides(default.get("overrides"), test);
            match own.or(inherited) {
                None => found.push(format!(
                    "{test}: no run timeout override in profile {name} (limit {limit} s)"
                )),
                Some(None) => found.push(format!(
                    "{test}: the override in profile {name} has no period and terminate-after"
                )),
                Some(Some(t)) if t > limit => found.push(format!(
                    "{test}: run timeout {t} s in profile {name} is over its limit of {limit} s"
                )),
                Some(Some(_)) => {}
            }
        }
    }
    found
}

#[test]
fn each_of_the_four_tests_has_a_run_timeout_at_or_below_its_limit_in_every_profile() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/nextest.toml");
    let text = fs::read_to_string(&file).unwrap();
    let found = problems(&text);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_test_over_its_limit_or_without_an_override_is_named() {
    let t = "the_panel_is_installed_into_a_workspace";
    let one = |extra: &str| {
        format!(
            "[profile.default]\nslow-timeout = {{ period = \"60s\", terminate-after = 5 }}\n{extra}"
        )
    };
    // No override at all: every test is named.
    let none = problems(&one(""));
    assert_eq!(none.len(), LIMITS.len(), "{none:?}");
    assert!(none.iter().any(|l| l.starts_with(t)), "{none:?}");
    // One test with an override over its limit (121 s) is named; the others without are named too.
    let over = problems(&one(&format!(
        "[[profile.default.overrides]]\nfilter = \"test(=panel_install::{t})\"\nslow-timeout = {{ period = \"60s\", terminate-after = 3 }}\n"
    )));
    assert!(
        over.iter().any(|l| l.starts_with(t) && l.contains("over")),
        "{over:?}"
    );
    // An override at the limit holds; the profile's own value does not hide a missing one.
    let at = problems(&one(&format!(
        "[[profile.default.overrides]]\nfilter = \"test(=panel_install::{t})\"\nslow-timeout = {{ period = \"60s\", terminate-after = 2 }}\n"
    )));
    assert!(!at.iter().any(|l| l.starts_with(t)), "{at:?}");
    // A second profile is held to the same limits: its own override over the limit is named.
    let two = problems(&format!(
        "{}[profile.other]\n[[profile.other.overrides]]\nfilter = \"test(=panel_install::{t})\"\nslow-timeout = {{ period = \"130s\", terminate-after = 1 }}\n",
        one(&format!(
            "[[profile.default.overrides]]\nfilter = \"test(=panel_install::{t})\"\nslow-timeout = {{ period = \"60s\", terminate-after = 2 }}\n"
        ))
    ));
    assert!(
        two.iter()
            .any(|l| l.starts_with(t) && l.contains("profile other")),
        "{two:?}"
    );
}

#[test]
fn a_broader_override_that_sets_slow_timeout_is_named() {
    let base = "[profile.default]\nslow-timeout = { period = \"60s\", terminate-after = 5 }\n";
    let exact = |t: &str, n: u32| {
        format!(
            "[[profile.default.overrides]]\nfilter = \"test(=panel_install::{t})\"\nslow-timeout = {{ period = \"30s\", terminate-after = {n} }}\n"
        )
    };
    let all_four: String = LIMITS.iter().map(|(t, _)| exact(t, 2)).collect();
    assert!(problems(&format!("{base}{all_four}")).is_empty());
    // A broad filter ahead of them, in the default profile or in another one, is named.
    for filter in [
        "all()",
        "test(/^panel_install::/)",
        "package(bf)",
        "test(=timing::x) | all()",
    ] {
        let broad = format!(
            "[[profile.default.overrides]]\nfilter = \"{filter}\"\nslow-timeout = {{ period = \"600s\", terminate-after = 1 }}\n"
        );
        let found = problems(&format!("{base}{broad}{all_four}"));
        assert!(found.iter().any(|l| l.contains(filter)), "{found:?}");
        let other = format!(
            "{base}{all_four}[profile.other]\n[[profile.other.overrides]]\nfilter = \"{filter}\"\nslow-timeout = {{ period = \"600s\", terminate-after = 1 }}\n"
        );
        let found = problems(&other);
        assert!(
            found
                .iter()
                .any(|l| l.contains("profile other") && l.contains(filter)),
            "{found:?}"
        );
    }
    // An exact filter on another test, and an override that sets no slow-timeout, are left alone.
    let fine = format!(
        "{base}{all_four}[[profile.default.overrides]]\nfilter = \"test(=timing::x)\"\nslow-timeout = {{ period = \"60s\", terminate-after = 9 }}\n[[profile.default.overrides]]\nfilter = \"all()\"\nretries = 1\n"
    );
    assert!(problems(&fine).is_empty());
}
