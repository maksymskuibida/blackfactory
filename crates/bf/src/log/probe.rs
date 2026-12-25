//! A test build's look at the locks while a log is being checked: a test sets a probe, and every check
//! of a log (a whole one or the lines after a memo) calls it first, on the thread that checks.

use crate::store::head::Place;
use crate::store::Project;
use std::sync::Mutex;

type Probe = Box<dyn Fn(&Project, Place) + Send + Sync>;
static PROBE: Mutex<Option<Probe>> = Mutex::new(None);

/// Set the probe (or none).
pub fn set(f: Option<Probe>) {
    *PROBE.lock().unwrap_or_else(|e| e.into_inner()) = f;
}

pub(crate) fn checking(p: &Project, place: Place) {
    if let Some(f) = PROBE.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        f(p, place);
    }
}
