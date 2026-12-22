//! The retry check of `tools/nextest_profiles.py` (R-122 acceptance 10): a retry of the timing filter is
//! accepted in `timing` and `extended` and refused in any other profile.

use std::path::Path;
use std::process::Command;

const FILTER: &str = "test(/^timing::/) | test(/(^|::)timing_/)";

/// The failures `retry_problems` names for a config in which `extended` and `other` retry the timing filter.
fn problems(other: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = format!(
        "import sys; sys.dont_write_bytecode = True; sys.path.insert(0, 'tools'); import nextest_profiles as n\n\
         f = {FILTER:?}\n\
         ov = [{{'filter': f, 'retries': 2}}]\n\
         c = {{'profile': {{'default': {{'default-filter': 'not (' + f + ')'}}, 'extended': {{'overrides': ov}}}}}}\n\
         c['profile'].setdefault({other:?}, {{}})['overrides'] = ov\n\
         print('\\n'.join(n.retry_problems(c)))"
    );
    let out = Command::new("python3").args(["-I", "-c", &script]).current_dir(root).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn a_timing_retry_is_accepted_in_timing() {
    let found = problems("timing");
    assert!(found.trim().is_empty(), "{found}");
}

#[test]
fn a_timing_retry_is_refused_in_default() {
    let found = problems("default");
    assert!(found.contains("profile default retries timing tests"), "{found}");
}
