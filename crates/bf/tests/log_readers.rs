//! A reader holds the lock of a log only while it reads the bytes and the head, and checks them after, so
//! readers do not starve writers.

use crate::common;
use common::*;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// One way to read a log.
type Read = Box<dyn Fn(&bf::store::Project) + Send + Sync>;

/// Whether nothing holds the lock file at `path`: an exclusive hold taken and given back at once.
fn free(path: &PathBuf) -> bool {
    use std::os::unix::io::AsRawFd;
    let Ok(f) = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
    else {
        return false;
    };
    // SAFETY: the descriptor is open for the life of `f`.
    let got = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    if got {
        // SAFETY: as above.
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_UN) };
    }
    got
}

#[test]
fn a_reader_holds_no_lock_of_the_log_while_it_checks_it() {
    let fx = Fx::light_intent();
    let p = fx.project();
    let root = p.root.clone();
    let seen: Arc<Mutex<Vec<(String, String, bool)>>> = Arc::default();
    let s = seen.clone();
    bf::events::probe::set(Some(Box::new(move |q, place| {
        if q.root != root {
            return;
        }
        let path = match place {
            bf::events::Place::Intent => q.engine_lock_file("log.lock"),
            bf::events::Place::Workspace => q.workspace_lock_path("locks/workspace.lock"),
        };
        let reader = std::thread::current().name().unwrap_or("").to_string();
        s.lock()
            .unwrap()
            .push((reader, format!("{place:?}"), free(&path)));
    })));
    // Each reader on a thread of its own, so none is answered from a log remembered by another.
    let readers: Vec<(&str, Read)> = vec![
        ("load", Box::new(|q| drop(bf::events::load_log(q).unwrap()))),
        ("replay", Box::new(|q| drop(bf::state::fold::replay(q).unwrap()))),
        (
            "workspace",
            Box::new(|q| drop(bf::events::load_workspace_log(q).unwrap())),
        ),
        (
            "summary",
            Box::new(|q| drop(bf::standing::summary::read_stored(q, q.space(), q.intent()))),
        ),
        ("guard", Box::new(|q| q.write_guard().unwrap())),
    ];
    for (name, read) in readers {
        let q = p.clone();
        std::thread::Builder::new()
            .name(name.to_string())
            .spawn(move || read(&q))
            .unwrap()
            .join()
            .unwrap_or_else(|_| panic!("{name}"));
    }
    bf::events::probe::set(None);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.iter().any(|(_, pl, _)| pl == "Intent"), "{seen:?}");
    // The renewal of the guard table holds the workspace lock as a writer of the table, and reads the
    // registry of intents under it: only that read is left out here.
    assert!(
        seen.iter()
            .filter(|(r, pl, _)| !(r == "guard" && pl == "Workspace"))
            .all(|(_, _, free)| *free),
        "a check ran with the log's lock held: {seen:?}"
    );
}
