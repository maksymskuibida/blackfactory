//! The ordinary sync commits a file of the factory as it lies here. When another text of it was staged, that text is in
//! the commit no more, so the sync keeps it and names the copy.

use crate::common;
use crate::sync_no_branch::{net, put, Clone, Kept};
use common::*;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;

/// The copies in git's own folder of this clone.
fn copies(c: &Clone) -> Vec<PathBuf> {
    let all = fs::read_dir(c.root.join(".git")).unwrap().flatten().map(|e| e.path());
    all.filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("bf-kept-")).collect()
}

fn said(o: &Out) -> Vec<String> {
    let report: Value = serde_json::from_str(&o.stdout).unwrap();
    report["kept"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect()
}

#[test]
fn a_staged_text_that_the_commit_does_not_hold_is_kept_and_named() {
    let n = net();
    let start = Kept::of(&n);
    for key in [false, true] {
        for how in ["new", "changed", "removed", "bytes"] {
            for moved in [false, true] {
                let what = format!("key {key}, {how}, moved {moved}");
                start.put_back();
                let c = n.clone("c", key, &[]);
                let file = n.record(if how == "new" { "mine.md" } else { "one.md" });
                let staged: &[u8] = if how == "bytes" { b"\xff\x00staged \n\n" } else { b"# Staged\n\n" };
                put(&c.root, &file, "");
                fs::write(c.root.join(&file), staged).unwrap();
                c.git(&["add", &file]);
                match how {
                    "removed" => fs::remove_file(c.root.join(&file)).unwrap(),
                    _ => put(&c.root, &file, "# On the disk\n"),
                }
                if moved {
                    n.first_writes("three.md");
                }
                let o = c.run(&["sync", "--json"], "");
                assert_eq!(o.code, 0, "{what}: {}", o.all());
                let kept = copies(&c);
                assert_eq!(kept.len(), 1, "{what}: {}", o.all());
                assert_eq!(fs::read(&kept[0]).unwrap(), staged, "{what}");
                let name = kept[0].file_name().unwrap().to_string_lossy().into_owned();
                let said = said(&o);
                assert!(said.len() == 1 && said[0].contains(&file) && said[0].contains(&name), "{what}: {said:?}");
                // What lies here went, as before.
                let there = git(&n.bare(), &["ls-tree", "main", "--", &file]);
                assert_eq!(there.trim().is_empty(), how == "removed", "{what}");
                if how != "removed" {
                    assert_eq!(git(&n.bare(), &["show", &format!("main:{file}")]), "# On the disk", "{what}");
                }
                let left = c.git(&["status", "--porcelain"]);
                assert!(!left.contains(&file), "{what}: {left}");
            }
        }
    }
}

/// A file and a folder changed places after the file was staged: git takes the entry out of the index without a word.
#[test]
fn a_staged_text_is_kept_when_a_file_and_a_folder_change_places() {
    let n = net();
    let start = Kept::of(&n);
    for key in [false, true] {
        for to_folder in [true, false] {
            for how in ["record", "mockup", "link"] {
                let what = format!("key {key}, to a folder {to_folder}, {how}");
                start.put_back();
                let c = n.clone("c", key, &[]);
                let at = match how {
                    "mockup" => n.record("x").replace("records/x", "mockups/note"),
                    _ => n.record("note"),
                };
                let (file, new) = match to_folder {
                    true => (at.clone(), format!("{at}/index.md")),
                    false => (format!("{at}/x.md"), at.clone()),
                };
                put(&c.root, &file, "only staged\n");
                c.git(&["add", "-f", &file]);
                fs::rename(c.root.join(&at), c.root.join("away")).unwrap();
                match how {
                    "link" => std::os::unix::fs::symlink("nowhere", c.root.join(&at)).unwrap(),
                    _ => put(&c.root, &new, "new\n"),
                }
                fs::remove_dir_all(c.root.join("away")).or_else(|_| fs::remove_file(c.root.join("away"))).unwrap();
                let o = c.run(&["sync", "--json"], "");
                assert_eq!(o.code, 0, "{what}: {}", o.all());
                if c.git(&["ls-files", "--", &file]).trim() == file && how != "link" {
                    assert_eq!(how, "mockup", "{what}: {}", o.all());
                    // Not a file that a sync carries: it is still staged, and nothing was lost.
                    assert_eq!(c.git(&["show", &format!(":{file}")]).trim(), "only staged", "{what}");
                    continue;
                }
                let (kept, said) = (copies(&c), said(&o));
                let words = match (how, to_folder) {
                    ("link", true) => "something else lies there",
                    _ => "lies there no more",
                };
                assert_eq!(kept.len(), 1, "{what}: {}", o.all());
                assert_eq!(fs::read(&kept[0]).unwrap(), b"only staged\n", "{what}");
                assert!(said.len() == 1 && said[0].contains(words), "{what}: {said:?}");
            }
        }
    }
}

/// git takes in the link and not what lies behind it, so a file there with the same text gives nothing back.
#[test]
fn a_staged_text_is_kept_when_its_folder_is_now_a_link() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let (folder, file) = (n.record("d"), n.record("d/x.md"));
    put(&c.root, &file, "only staged\n");
    c.git(&["add", &file]);
    let away = n.tmp.path().join("away");
    fs::rename(c.root.join(&folder), &away).unwrap();
    std::os::unix::fs::symlink(&away, c.root.join(&folder)).unwrap();
    let o = c.run(&["sync", "--json"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(copies(&c).len(), 1, "{}", o.all());
    assert!(said(&o)[0].contains("lies there no more"), "{}", o.all());
}

/// A copy has a name that the disk takes, however long the name of the file is.
#[test]
fn a_file_with_a_long_name_goes_through() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let file = n.record(&["n".repeat(247), ".md".into()].concat());
    put(&c.root, &file, "# Staged\n");
    c.git(&["add", &file]);
    put(&c.root, &file, "# On the disk\n");
    let o = c.run(&["sync", "--json"], "");
    assert_eq!((o.code, copies(&c).len()), (0, 1), "{}", o.all());
}

/// Without a copy nothing is committed, and the steps are ones that help.
#[test]
fn a_copy_that_cannot_be_made_stops_the_sync_and_the_steps_lead_on() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let file = n.record("mine.md");
    put(&c.root, &file, "# Staged\n");
    c.git(&["add", &file]);
    put(&c.root, &file, "# On the disk\n");
    let hash = bf::util::sha256_hex(b"# Staged\n");
    let names: Vec<PathBuf> = [8, 16, 64].iter().map(|n| c.root.join(format!(".git/bf-kept-{}-mine.md", &hash[..*n]))).collect();
    fs::create_dir(&names[0]).unwrap();
    fs::write(&names[1], "cut").unwrap();
    fs::write(&names[2], "cut").unwrap();
    let no = c.no(&["sync"]);
    assert!(no.stderr.contains(&format!("bf-kept-{}*", &hash[..8])), "{}", no.all());
    assert!(no.stderr.contains("move what stands under those names") && !no.stderr.contains("Make room"), "{}", no.all());
    for name in &names {
        fs::rename(name, n.tmp.path().join(name.file_name().unwrap())).unwrap();
    }
    assert_eq!(c.run(&["sync"], "").code, 0);
    assert_eq!(fs::read(&names[0]).unwrap(), b"# Staged\n");
}

/// A line of a log that somebody edited in the index keeps its seal and is not the line that lies here.
#[test]
fn a_staged_log_with_an_edited_line_is_kept() {
    let n = net();
    let c = n.clone("c", true, &[]);
    let args = ["cleanup", "add", "copy", "/tmp/x", "--why", "x", "--space", "default", "--intent", "first"];
    assert_eq!(c.run(&args, "").code, 0);
    let log = n.fx.project().log_path();
    let log = log.strip_prefix(&n.fx.root).unwrap().to_str().unwrap().to_string();
    let here = fs::read_to_string(c.root.join(&log)).unwrap();
    let edited = here.replace("/tmp/x", "/tmp/y");
    assert_ne!(edited, here);
    fs::write(c.root.join(&log), &edited).unwrap();
    c.git(&["add", &log]);
    fs::write(c.root.join(&log), &here).unwrap();
    let o = c.run(&["sync", "--json"], "");
    assert_eq!(o.code, 0, "{}", o.all());
    assert_eq!(copies(&c).len(), 1, "{}", o.all());
    assert_eq!(fs::read_to_string(&copies(&c)[0]).unwrap(), edited);
}

/// Nothing is lost here, so nothing is copied and nothing is said.
#[test]
fn a_staged_text_that_the_commit_gives_back_is_not_kept() {
    let n = net();
    for how in ["the same", "a beginning", "only on the disk", "untracked", "a mode", "moved", "copied", "moved after", "line ends", "a link"] {
        let c = n.clone(&how.replace(' ', "-"), false, &[]);
        let file = n.record("one.md");
        let path = c.root.join(&file);
        match how {
            "the same" => {
                put(&c.root, &file, "# Mine\n");
                c.git(&["add", &file]);
            }
            "a beginning" => {
                put(&c.root, &file, "# Mine\n");
                c.git(&["add", &file]);
                put(&c.root, &file, "# Mine\nMore.\n");
            }
            "only on the disk" => put(&c.root, &file, "# Mine\n"),
            "untracked" => {
                c.git(&["rm", "-q", "--cached", &file]);
                put(&c.root, &file, "# Mine\n");
            }
            // The last commit holds the text under the old name.
            "moved" => {
                c.git(&["mv", &file, &n.record("new.md")]);
                put(&c.root, &n.record("new.md"), "# Mine\n");
                put(&c.root, &file, "# Another\n");
            }
            "copied" => {
                fs::copy(&path, c.root.join(n.record("new.md"))).unwrap();
                c.git(&["add", &n.record("new.md")]);
                put(&c.root, &n.record("new.md"), "# Mine\n");
            }
            // It goes along under another name.
            "moved after" => {
                put(&c.root, &n.record("new.md"), "# Mine\n");
                c.git(&["add", &n.record("new.md")]);
                fs::rename(c.root.join(n.record("new.md")), c.root.join(n.record("newer.md"))).unwrap();
                put(&c.root, &n.record("new.md"), "# Another\n");
            }
            "line ends" => {
                c.git(&["config", "core.autocrlf", "true"]);
                put(&c.root, &file, "# Mine\r\n");
                c.git(&["add", &file]);
                put(&c.root, &file, "# Mine\r\nMore.\r\n");
            }
            "a link" => {
                fs::remove_file(&path).unwrap();
                std::os::unix::fs::symlink("two.md", &path).unwrap();
                c.git(&["add", &file]);
            }
            _ => {
                c.git(&["update-index", "--chmod=+x", &file]);
                put(&c.root, &file, "# Mine\n");
            }
        }
        assert!(path.exists());
        let o = c.run(&["sync", "--json"], "");
        assert_eq!(o.code, 0, "{how}: {}", o.all());
        assert!(copies(&c).is_empty() && said(&o).is_empty(), "{how}: {}", o.all());
    }
}

/// The first sync of a repository without a commit. And a sync that ends with a "no" after its commit names the copy too.
#[test]
fn the_copy_is_named_before_the_first_commit_and_with_a_no() {
    let n = net();
    let c = n.clone("c", false, &[]);
    let file = n.record("mine.md");
    put(&c.root, &file, "# Staged\n");
    c.git(&["add", &file]);
    put(&c.root, &file, "# On the disk\n");
    fs::rename(n.bare(), n.tmp.path().join("away.git")).unwrap();
    let no = c.run(&["sync"], "");
    assert_eq!(no.code, 2, "{}", no.all());
    assert_eq!(copies(&c).len(), 1);
    let name = copies(&c)[0].file_name().unwrap().to_string_lossy().into_owned();
    assert!(no.stderr.contains(&name), "{}", no.all());

    let fx = Fx::light_intent();
    let tmp = tempfile::tempdir().unwrap();
    git(tmp.path(), &["init", "--bare", "-q", "-b", "main", "bare.git"]);
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    git(&fx.root, &["init", "-q", "-b", "main"]);
    git(&fx.root, &["remote", "add", "origin", tmp.path().join("bare.git").to_str().unwrap()]);
    git(&fx.root, &["config", "branch.main.remote", "origin"]);
    git(&fx.root, &["config", "branch.main.merge", "refs/heads/main"]);
    let file = fx.project().records_dir().join("mine.md");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "# Staged\n").unwrap();
    git(&fx.root, &["add", file.to_str().unwrap()]);
    fs::write(&file, "# On the disk\n").unwrap();
    fx.may_go_to(tmp.path().join("bare.git").to_str().unwrap());
    let o = fx.must(&["sync", "--json"]);
    assert_eq!(said(&o).len(), 1, "{}", o.all());
}
