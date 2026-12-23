//! U-120 (D-140): the fixtures of `Fx::new`, `Fx::with_checks` and `Fx::workspace` are copied from a
//! template built once per key under a lock, and a copy holds no path of the folder it was built in.
//! `Fx::new_real()` keeps a real `bf init`.

use crate::common;
use common::*;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The hang guard of every wait for an event the test checks: it only ends a test that would hang.
const GUARD: Duration = Duration::from_secs(20);
/// The limit on the whole of `two_copies_run_at_once`, a time claim of the timing test.
const TWO_COPIES_LIMIT: Duration = Duration::from_secs(20);




fn private_store(dir: &Path, ident: &str) -> TemplateStore {
    TemplateStore::at(dir, ident)
}



#[test]
fn the_switch_is_part_of_the_key() {
    let s = TemplateStore::shared();
    assert_ne!(
        s.key(&Kind::New, Switch::Off),
        s.key(&Kind::New, Switch::All)
    );
    assert_ne!(
        s.key(&Kind::New, Switch::Off),
        s.key(&Kind::WithChecks, Switch::Off)
    );
}

/// A flag one thread sets and another waits for, up to a limit.
#[derive(Default)]
struct Flag(Mutex<u32>, Condvar);

impl Flag {
    fn add(&self) {
        *self.0.lock().unwrap() += 1;
        self.1.notify_all();
    }
    fn wait_for(&self, n: u32, limit: Duration) -> bool {
        let start = Instant::now();
        let mut g = self.0.lock().unwrap();
        while *g < n {
            let left = match limit.checked_sub(start.elapsed()) {
                Some(l) => l,
                None => return false,
            };
            g = self.1.wait_timeout(g, left).unwrap().0;
        }
        true
    }
}

/// Two copies of a template, each waiting inside its copy for the other; the time they took.
fn two_copies_at_a_meeting_point() -> Duration {
    let dir = tempfile::TempDir::new().unwrap();
    let ident = binary_identity();
    // The template exists before the two copies start.
    let _ = private_store(dir.path(), &ident).fixture(&Kind::New, Switch::Off);
    let inside = Arc::new(Flag::default());
    let start = Instant::now();
    let hs: Vec<_> = (0..2)
        .map(|_| {
            let inside = inside.clone();
            let d = dir.path().to_path_buf();
            let ident = ident.clone();
            std::thread::spawn(move || {
                let i2 = inside.clone();
                set_copy_pause(Some(Box::new(move || {
                    i2.add();
                    assert!(
                        i2.wait_for(2, GUARD),
                        "the other copy did not enter its copy within 20 s"
                    );
                })));
                let (fx, _) = private_store(&d, &ident).fixture(&Kind::New, Switch::Off);
                set_copy_pause(None);
                fx.must(&["log", "--verify"]);
            })
        })
        .collect();
    for h in hs {
        h.join().expect("a copy failed");
    }
    start.elapsed()
}

#[test]
fn timing_two_copies_run_at_once_and_end_under_20_s() {
    let took = two_copies_at_a_meeting_point();
    assert!(took < TWO_COPIES_LIMIT, "the two copies took {took:?}");
}







