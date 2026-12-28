//! `bf guard`: the hook that checks a tool call before it runs.
//!
//! The hook's process reads the payload and hands the judging to a child run of this same program (the
//! judge, marked by a hidden argument). However the judge ends, the hook's process prints exactly one
//! answer: a refusal unless the judge gave a usable one and ended well.

use super::{read_stdin, Args};
use crate::guard;
use crate::hook::MakeCx;
use crate::refusal::R;
use std::path::PathBuf;

pub(crate) fn cmd_guard(args: &Args, make_cx: &MakeCx) -> R<()> {
    let root = args
        .flag("root")
        .map(|x| x.to_string())
        .or_else(|| std::env::var("BF_ROOT").ok());
    if !args.has(&guard::JUDGE_ARG[2..]) {
        let input = read_stdin();
        let payload: serde_json::Value = serde_json::from_str(&input).unwrap_or_default();
        let session = crate::gates::payload_session(&payload);
        for dir in [payload["cwd"].as_str(), root.as_deref()]
            .into_iter()
            .flatten()
        {
            crate::context::unguarded::mark(std::path::Path::new(dir), session);
        }
        let o = guard::run_hook_isolated(&input, root.as_deref());
        crate::shell::keep_readings();
        // A notice rides on an allowed call: it is said, and it never refuses.
        let o = crate::hook::around::with_notice(&o, root.as_deref(), &input, make_cx);
        // So does the name of a copy that the hook kept of a log.
        let was: Option<serde_json::Value> = serde_json::from_str(&o).ok();
        let now = was.clone().and_then(|v| crate::hook::with_copies(Some(v)));
        let o = match now {
            Some(v) if was.as_ref() != Some(&v) => v.to_string(),
            _ => o,
        };
        println!("{o}");
        return Ok(());
    }
    // The judge.
    #[cfg(feature = "test_seam")]
    inject_fault();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
    let o = guard::run_hook(&read_stdin(), &cwd, root.as_deref());
    println!("{o}");
    Ok(())
}

/// The test seam of the judge's ends: a way to make the child end badly, so the tests can show the hook
/// still answers once, with a refusal. Never part of a release build.
#[cfg(feature = "test_seam")]
fn inject_fault() {
    use std::io::Write;
    match std::env::var("BF_GUARD_TEST_CHILD").as_deref() {
        Ok("abort") => std::process::abort(),
        Ok("exit3") => std::process::exit(3),
        Ok("silent") => std::process::exit(0),
        Ok("garbage") => {
            println!("not an answer");
            std::process::exit(0)
        }
        Ok("two") => {
            println!("{{}}");
            println!("{{}}");
            std::process::exit(0)
        }
        Ok("allow") => {
            println!("{{}}");
            std::process::exit(7)
        }
        Ok("alloc") => {
            // More than the judge's memory cap: the allocation fails and the program aborts.
            let v: Vec<u8> = Vec::with_capacity(4 << 30);
            std::hint::black_box(&v);
            println!("{{}}");
            let _ = std::io::stdout().flush();
            std::process::exit(0)
        }
        Ok("hang") => loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
        },
        _ => {}
    }
}
