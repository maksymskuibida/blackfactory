//! Small helpers: time, hashing, atomic writes, glob matching.

use crate::base::crash;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Current UTC time as RFC 3339 with second precision.
pub fn now() -> String {
    rfc3339(now_secs())
}

/// The time in milliseconds, for the order of lines that two machines write within one second.
pub fn now_ms() -> u64 {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    // The time that a test tells holds here too.
    let told = now_secs();
    if told == ms / 1000 {
        ms
    } else {
        told * 1000
    }
}

pub fn now_secs() -> u64 {
    // A test build may be told the time: a fixture made long ago is read at the minute it was
    // made, so a unit in flight is not idle for the limit of its policy. A release build has no such
    // variable.
    #[cfg(feature = "test_seam")]
    if let Some(t) = std::env::var("BF_TEST_NOW")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        return t;
    }
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn rfc3339(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

/// The seconds of a time as `rfc3339` writes it, or as a person does: a space for the `T`, no seconds, an offset
/// from UTC. A time with no zone is one of UTC. `None` for any other text.
pub fn secs_of(text: &str) -> Option<u64> {
    let text = text.trim();
    let (date, rest) = (text.get(..10)?, text.get(10..)?);
    let number = |s: &str| -> Option<i64> {
        let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        s.parse().ok().filter(|_| digits)
    };
    let mut parts = date.split('-').map(number);
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    let zone_at = rest.find(['Z', 'z', '+', '-', ' ']).unwrap_or(rest.len());
    let (clock, zone) = (&rest[..zone_at], rest[zone_at..].trim());
    let mut parts = clock.split('.').next()?.split(':').map(number);
    let (hour, min) = (parts.next()??, parts.next()??);
    let sec = parts.next().unwrap_or(Some(0))?;
    if hour > 23 || min > 59 || sec > 60 {
        return None;
    }
    let offset = match zone {
        "" | "Z" | "z" | "UTC" => 0,
        _ => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let digits = zone.strip_prefix(['+', '-'])?.replace(':', "");
            let hours = number(digits.get(..2)?)?;
            sign * (hours * 3600 + number(digits.get(2..)?).unwrap_or(0) * 60)
        }
    };
    // Days-from-civil (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 1;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + hour * 3600 + min * 60 + sec - offset).ok()
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// An HMAC-SHA256 key made ready once, for many messages under the same key.
#[derive(Clone)]
pub struct HmacKey {
    inner: Sha256,
    outer: Sha256,
}

impl HmacKey {
    pub fn new(key: &[u8]) -> HmacKey {
        const B: usize = 64;
        let mut k = if key.len() > B {
            Sha256::digest(key).to_vec()
        } else {
            key.to_vec()
        };
        k.resize(B, 0);
        let ipad: Vec<u8> = k.iter().map(|b| b ^ 0x36).collect();
        let opad: Vec<u8> = k.iter().map(|b| b ^ 0x5c).collect();
        let mut inner = Sha256::new();
        inner.update(ipad);
        let mut outer = Sha256::new();
        outer.update(opad);
        HmacKey { inner, outer }
    }

    /// The tag of a message, as hex; the same as `hmac_sha256_hex` with the key this was made from.
    pub fn hex(&self, msg: &[u8]) -> String {
        let mut inner = self.inner.clone();
        inner.update(msg);
        let mut outer = self.outer.clone();
        outer.update(inner.finalize());
        hex(&outer.finalize())
    }
}

/// HMAC-SHA256, as hex.
pub fn hmac_sha256_hex(key: &[u8], msg: &[u8]) -> String {
    const B: usize = 64;
    let mut k = if key.len() > B {
        Sha256::digest(key).to_vec()
    } else {
        key.to_vec()
    };
    k.resize(B, 0);
    let mut inner = Sha256::new();
    inner.update(k.iter().map(|b| b ^ 0x36).collect::<Vec<u8>>());
    inner.update(msg);
    let mut outer = Sha256::new();
    outer.update(k.iter().map(|b| b ^ 0x5c).collect::<Vec<u8>>());
    outer.update(inner.finalize());
    hex(&outer.finalize())
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(DIGITS[(b >> 4) as usize] as char);
        s.push(DIGITS[(b & 15) as usize] as char);
    }
    s
}

pub fn sha256_file(path: &Path) -> io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 65_536];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// Write a file atomically: write a sibling temp file, then rename over the target.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    atomic_write_of("file", path, bytes)
}

/// The same for a file that a test of a crash names by `what` (see `base::crash`).
pub(crate) fn atomic_write_of(what: &str, path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    // One name for each write, so two threads of one process writing the same file never share it.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = path.with_extension(format!("tmp{}-{n}", std::process::id()));
    let write = || -> io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        crash::write(&mut f, bytes, what)?;
        f.flush()?;
        Ok(())
    };
    // A write that did not come through leaves no file of its own beside the place.
    let done = write().and_then(|()| {
        crash::at(what, "ready");
        fs::rename(&tmp, path)
    });
    crash::at(what, "moved");
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

/// Add a line at the end of a file of lines. A process that was killed may have left the last one without its end: the new
/// one then begins on a line of its own, so that the torn one costs itself alone. Everything goes in one write.
pub(crate) fn append_line(file: &Path, line: &str) -> io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .read(true)
        .open(file)?;
    let mut text = String::with_capacity(line.len() + 2);
    if f.metadata()?.len() > 0 {
        let mut last = [0u8; 1];
        f.seek(SeekFrom::End(-1))?;
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            text.push('\n');
        }
    }
    text.push_str(line);
    text.push('\n');
    crash::write(&mut f, text.as_bytes(), "line")
}

/// The text of a file of lines, empty when it cannot be read. A line that was cut inside a letter costs itself alone.
pub(crate) fn lines_text(file: &Path) -> String {
    let bytes = fs::read(file).unwrap_or_default();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Put the finished file `from` at `to`, where no file may lie yet: the error `AlreadyExists` says that one does. The
/// file is there whole or not at all. `from` is gone afterwards, whatever came of it.
///
/// A second name for the same file does it, because that fails where the name is taken. Some network drives and mounts
/// of containers know no second names. There the file is moved, which would write over another one, so whoever moves
/// holds the file `lock` while it looks and moves.
pub(crate) fn place_new(from: &Path, to: &Path, lock: &Path) -> io::Result<()> {
    let done = match second_name(from, to) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => move_new(from, to, lock),
        done => done,
    };
    crash::at("receipt", "placed");
    let _ = fs::remove_file(from);
    done
}

fn second_name(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(feature = "test_seam")]
    if std::env::var_os("BF_TEST_NO_SECOND_NAMES").is_some() {
        return Err(io::ErrorKind::Unsupported.into());
    }
    fs::hard_link(from, to)
}

fn move_new(from: &Path, to: &Path, lock: &Path) -> io::Result<()> {
    if let Some(dir) = lock.parent() {
        fs::create_dir_all(dir)?;
    }
    let alone = fs::File::create(lock)?;
    alone.lock()?;
    // A link that leads nowhere holds the name too.
    match fs::symlink_metadata(to) {
        Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
        Err(e) => Err(e),
    }
}

/// A word as a shell reads it back: as it is when it holds plain signs alone, else in quotes.
pub fn shell_word(w: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+@,:=%".contains(c);
    match !w.is_empty() && w.chars().all(plain) {
        true => w.to_string(),
        false => format!("'{}'", w.replace('\'', "'\\''")),
    }
}

/// `n` random bytes as hex, from the operating system.
pub fn random_hex(n: usize) -> io::Result<String> {
    let mut f = fs::File::open("/dev/urandom")?;
    let mut buf = vec![0u8; n];
    f.read_exact(&mut buf)?;
    Ok(hex(&buf))
}

pub fn median(v: &mut [f64]) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

pub fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let i = ((v.len() as f64 - 1.0) * p).round() as usize;
    v[i]
}

/// The text with a blank for each control character but the end of a line, and trimmed. Another program takes some of them
/// for the end of a line or for a blank, and would find no text where this one sees some.
pub fn without_controls(text: &str) -> String {
    let text = text.replace(|c: char| c.is_control() && c != '\n', " ");
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_is_written_as_the_logs_write_it() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn a_time_is_read_as_the_logs_and_as_a_person_write_it() {
        for at in [0, 951_782_399, 951_868_800, 1_700_000_000, 4_102_444_799] {
            assert_eq!(secs_of(&rfc3339(at)), Some(at));
        }
        for same in [
            "2023-11-14 22:13:20",
            "2023-11-14T22:13:20.5Z",
            "2023-11-14T23:13:20+01:00",
            "2023-11-14T17:43:20 -0430",
        ] {
            assert_eq!(secs_of(same), Some(1_700_000_000), "{same}");
        }
        assert_eq!(secs_of("2023-11-14 22:13"), Some(1_699_999_980));
        for none in [
            "",
            "today",
            "2023-11-14",
            "2023-13-14T00:00Z",
            "2023-11-14T25:00Z",
        ] {
            assert_eq!(secs_of(none), None, "{none}");
        }
    }

    #[test]
    fn hmac_matches_the_rfc_4231_vector() {
        // Test case 2 of RFC 4231.
        assert_eq!(
            hmac_sha256_hex(b"Jefe", b"what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn stats() {
        let mut v = vec![3.0, 1.0, 2.0];
        assert_eq!(median(&mut v), 2.0);
        assert_eq!(percentile(&mut v, 1.0), 3.0);
    }
}
