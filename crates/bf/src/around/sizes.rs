//! How much disk a path holds, measured when the cleanup list is asked for and never inside a hook.
//! Disk use is the blocks a file takes, not its length. A link is not followed and a mount point is not
//! crossed. A measure past its time is cut and says so: the size is then "at least".

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The time one path may take.
pub const DEFAULT_CAP: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Size {
    pub bytes: u64,
    pub files: u64,
    /// The measure was cut at its time: the size is a floor.
    pub partial: bool,
}

/// The disk use of `path`, or `None` for a path that is not there.
pub fn disk_use(path: &Path, cap: Duration) -> Option<Size> {
    let start = Instant::now();
    let top = std::fs::symlink_metadata(path).ok()?;
    let dev = top.dev();
    let mut size = Size {
        bytes: top.blocks() * 512,
        files: 1,
        partial: false,
    };
    if !top.is_dir() {
        return Some(size);
    }
    let mut stack: Vec<PathBuf> = vec![path.to_path_buf()];
    let mut seen_since_check = 0u32;
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            seen_since_check += 1;
            if seen_since_check >= 256 {
                seen_since_check = 0;
                if start.elapsed() > cap {
                    size.partial = true;
                    return Some(size);
                }
            }
            let Ok(md) = entry.metadata() else { continue };
            if md.dev() != dev {
                continue;
            }
            size.bytes += md.blocks() * 512;
            size.files += 1;
            if md.is_dir() {
                stack.push(entry.path());
            }
        }
    }
    Some(size)
}

/// The sizes of many paths, a few at a time. The answer is in the order of the input.
pub fn measure_all(paths: &[PathBuf], threads: usize, cap: Duration) -> Vec<Option<Size>> {
    let threads = threads.clamp(1, 8).min(paths.len().max(1));
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: std::sync::Mutex<Vec<Option<Size>>> = std::sync::Mutex::new(vec![None; paths.len()]);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if i >= paths.len() {
                    break;
                }
                let r = disk_use(&paths[i], cap);
                out.lock().unwrap()[i] = r;
            });
        }
    });
    out.into_inner().unwrap()
}

/// A size as words for a human: `1.5 GB`, `12 MB`, `3 KB`, `0 B`; a floor gets `at least`.
pub fn human(size: &Size) -> String {
    let b = size.bytes as f64;
    let body = if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.0} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{} B", size.bytes)
    };
    if size.partial {
        crate::strings::t("around.size.at_least", &[("size", body.as_str())])
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("bf-sizes-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(path: &Path, n: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut f = std::fs::File::create(path).unwrap();
        f.write_all(&vec![7u8; n]).unwrap();
    }

    #[test]
    fn a_missing_path_has_no_size() {
        assert_eq!(disk_use(Path::new("/nonexistent-bf-x"), DEFAULT_CAP), None);
    }

    #[test]
    fn a_folder_counts_what_is_under_it_by_the_blocks_it_takes() {
        let d = dir("tree");
        put(&d.join("a/one"), 100_000);
        put(&d.join("a/b/two"), 50_000);
        let s = disk_use(&d, DEFAULT_CAP).unwrap();
        assert!(!s.partial);
        assert!(s.bytes >= 150_000, "{}", s.bytes);
        assert!(s.bytes < 150_000 + 200_000, "{}", s.bytes);
        assert_eq!(s.files, 5);
    }

    #[test]
    fn a_link_is_not_followed() {
        let d = dir("link");
        let big = dir("link-big");
        put(&big.join("huge"), 2_000_000);
        std::os::unix::fs::symlink(&big, d.join("to-big")).unwrap();
        let s = disk_use(&d, DEFAULT_CAP).unwrap();
        assert!(s.bytes < 100_000, "{}", s.bytes);
    }

    #[test]
    fn a_measure_past_its_time_is_cut_and_says_so() {
        let d = dir("cut");
        for i in 0..600 {
            put(&d.join(format!("f{i}")), 1);
        }
        let s = disk_use(&d, Duration::ZERO).unwrap();
        assert!(s.partial);
        assert!(s.files < 601);
    }

    #[test]
    fn many_paths_come_back_in_the_order_given() {
        let d = dir("many");
        put(&d.join("small/f"), 10);
        put(&d.join("big/f"), 300_000);
        let paths = vec![d.join("big"), d.join("nothing"), d.join("small")];
        let r = measure_all(&paths, 3, DEFAULT_CAP);
        assert!(r[0].unwrap().bytes > r[2].unwrap().bytes);
        assert_eq!(r[1], None);
    }

    #[test]
    fn a_size_reads_in_words() {
        let s = |b, p| Size {
            bytes: b,
            files: 1,
            partial: p,
        };
        assert_eq!(human(&s(0, false)), "0 B");
        assert_eq!(human(&s(4_000, false)), "4 KB");
        assert_eq!(human(&s(12_000_000, false)), "12 MB");
        assert_eq!(human(&s(1_500_000_000, false)), "1.5 GB");
        assert_eq!(human(&s(1_500_000_000, true)), "at least 1.5 GB");
    }
}
