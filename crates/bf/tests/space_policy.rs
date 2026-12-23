//! C-8, D-56, D-57: the policy of each space.

#[test]
fn a_policy_file_of_before_reads_with_the_defaults_for_what_it_lacks() {
    let old = "[limits]\nmax_rounds = 3\n[tiers]\nbuilder = \"cheap\"\n[absent]\njudge_turns = 2\n";
    let pol: bf::store::Policy = toml::from_str(old).unwrap();
    assert!(pol.exec.sandbox);
    assert!(pol.absent.enabled);
    assert!(!pol.human.name_same_wait);
    assert_eq!(pol.repo.sync, "auto");
}

#[test]
fn the_policy_in_force_takes_workspace_sections_from_the_default_and_space_sections_from_the_space() {
    let def: toml::Table =
        toml::from_str("[exec]\nsandbox = false\n[repo]\nsync = \"ask\"\n").unwrap();
    let sp: toml::Table =
        toml::from_str("[exec]\nsandbox = true\n[repo]\nsync = \"auto\"\n").unwrap();
    let pol = bf::policy::space::compose(&def, Some(&sp)).unwrap();
    assert!(!pol.exec.sandbox);
    assert_eq!(pol.repo.sync, "auto");
    let pol = bf::policy::space::compose(&def, None).unwrap();
    assert_eq!(pol.repo.sync, "ask");
}
