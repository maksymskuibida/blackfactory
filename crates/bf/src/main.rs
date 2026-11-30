use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicIsize, Ordering};

/// The most memory the guard's judge may hold, in bytes. The judge is `bf guard` run by the hook's own
/// process as a child (`BF_GUARD_JUDGE`); an allocation past this fails and ends the judge, which the
/// hook answers with a refusal. Any other run of the program is not limited.
const JUDGE_MEMORY: isize = 512 << 20;

static CAP: AtomicIsize = AtomicIsize::new(isize::MAX);
static USED: AtomicIsize = AtomicIsize::new(0);

struct Capped;

// SAFETY: every call is passed to the system allocator; the counters only decide whether to refuse.
unsafe impl GlobalAlloc for Capped {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if CAP.load(Ordering::Relaxed) != isize::MAX {
            let now =
                USED.fetch_add(layout.size() as isize, Ordering::Relaxed) + layout.size() as isize;
            if now > CAP.load(Ordering::Relaxed) {
                USED.fetch_sub(layout.size() as isize, Ordering::Relaxed);
                return std::ptr::null_mut();
            }
        }
        System.alloc(layout)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        if CAP.load(Ordering::Relaxed) != isize::MAX {
            USED.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        }
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOC: Capped = Capped;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // The judge is `bf guard` given the hidden argument (and only that; no variable can make it so).
    if args.first().map(String::as_str) == Some("guard")
        && args.iter().any(|a| a == bf::guard::JUDGE_ARG)
    {
        CAP.store(JUDGE_MEMORY, Ordering::Relaxed);
    }
    std::process::exit(bf::cli::main_with(args));
}
