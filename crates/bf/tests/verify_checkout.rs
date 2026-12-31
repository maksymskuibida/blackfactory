//! The checkout that the engine makes for the checks of a verification: what is in it, how long it stays, and what is
//! refused when it cannot be made from this machine.

use crate::common;
use common::*;
use std::fs;
use std::path::{Path, PathBuf};

const DESIGN: &str = "# Design\n\n- N-1 | promise | The page loads in a second.\n";

fn with_design(fx: Fx) -> Fx {
    let dir = fx.project().records_dir();
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("design.md"), DESIGN).unwrap();
    fx
}

fn try_start(fx: &Fx) -> Result<String, bf::refusal::Fail> {
    let by = bf::context::caller::Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let p = fx.project();
    bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &by, &[]).map(|s| s.token)
}

fn start(fx: &Fx) -> String {
    try_start(fx).unwrap()
}

/// The caution at the top of the final page after a record with this proof.
fn caution_with(fx: &Fx, token: &str, proof: &str) -> String {
    let p = fx.project();
    let mut cx = bf::statecache::Cx::new(&p);
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, format!("- N-1 | pass | It loads.\n  {proof}\n")).unwrap();
    let by = bf::context::caller::Caller {
        session: "verifier".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let handed = bf::verify::record::Handed {
        token,
        file: &file,
        dirs: &[],
    };
    bf::verify::record::record(&mut cx, &by, &handed).unwrap();
    let want = bf::flowcmd::gather::Want { content: true };
    let g = bf::flowcmd::gather::gather(&mut cx, None, want).unwrap();
    let standing = bf::flow::decide::decide(&g.input());
    bf::flowcmd::final_page::final_parts(&mut cx, &g, &standing).unwrap().0
}

/// What is missing stands in the brief, in the receipt under its seal, and at the top of the final gate's page.
fn named_everywhere(fx: &Fx, token: &str, receipt: &serde_json::Value, gap: &str) {
    let p = fx.project();
    let log = bf::events::load_log(&p).unwrap().events;
    let start = log.iter().rfind(|e| e["kind"] == "verify.started").unwrap();
    assert!(start["gaps"][0]["gaps"][0].as_str().unwrap().contains(gap), "{start}");
    assert!(receipt["gaps"].as_str().unwrap().contains(gap), "{receipt}");
    let id = receipt["id"].as_str().unwrap();
    let path = p.receipts_dir().join(format!("{id}.toml"));
    let text = fs::read_to_string(&path).unwrap();
    let sound = || bf::evidence::load_receipts(&p).unwrap().iter().all(|r| r.seal_ok);
    assert!(sound());
    fs::write(&path, text.replace(gap, "nothing")).unwrap();
    assert!(!sound(), "it is part of the seal");
    fs::write(&path, &text).unwrap();
    let caution = caution_with(fx, token, &format!("receipts: {id}"));
    assert!(caution.starts_with("Part of the product was not on the machine") && caution.contains(gap), "{caution}");
    // A start says it before anything runs.
    let by = bf::context::caller::Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let again = bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &by, &[]).unwrap();
    assert!(again.brief.contains(gap) && again.gaps[0].contains(gap), "{}", again.brief);
}

/// The name of a check that runs a line of the shell. Nobody can register such a one; the checkout does not ask.
fn check(fx: &Fx, line: &str) -> String {
    let name = format!("check-{}", &bf::util::sha256_hex(line.as_bytes())[..8]);
    registered(&fx.project(), &name, &["sh", "-c", line]);
    name
}

/// The receipt of one run of a line of the shell.
fn run(fx: &Fx, token: &str, line: &str) -> serde_json::Value {
    fx.must(&["verify", "run", "--json", "--token", token, &check(fx, line)]).json()
}

fn holds(fx: &Fx, token: &str, line: &str) {
    let v = run(fx, token, line);
    assert_eq!(v["exit"], 0, "{line}: {v}");
}

fn commit(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let f = dir.join(name);
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(f, text).unwrap();
        git(dir, &["add", "-f", name]);
    }
    git(dir, &["commit", "-q", "-m", "files"]);
}

fn ignore(fx: &Fx, line: &str) {
    fs::create_dir_all(fx.root.join(".git/info")).unwrap();
    fs::write(fx.root.join(".git/info/exclude"), format!("{line}\n")).unwrap();
}

/// The folders the engine made that are still there.
fn kept(fx: &Fx) -> Vec<PathBuf> {
    let temp = fx.state_base.parent().unwrap().join("temp");
    let all = fs::read_dir(temp).into_iter().flatten().flatten();
    all.map(|e| e.path())
        .filter(|f| f.file_name().unwrap().to_string_lossy().starts_with("bf-check-"))
        .collect()
}

#[test]
fn a_file_of_the_project_that_git_ignores_or_nobody_committed_decides_nothing() {
    let fx = with_design(Fx::light_intent());
    ignore(&fx, "made");
    fs::write(fx.root.join("made"), "by hand\n").unwrap();
    fs::write(fx.root.join("stray"), "by hand\n").unwrap();
    let token = start(&fx);
    for file in ["made", "stray"] {
        let v = run(&fx, &token, &format!("test -f {file}"));
        assert_eq!(v["exit"], 1, "{file}: {v}");
    }
    holds(&fx, &token, "test ! -e stray");
}

#[test]
fn the_runs_of_one_verification_share_a_checkout_and_changed_files_go() {
    let fx = with_design(Fx::light_intent());
    ignore(&fx, "built");
    let token = start(&fx);
    assert!(kept(&fx).is_empty(), "a start makes none");
    holds(&fx, &token, "echo 1 > built");
    holds(&fx, &token, "test -f built");
    let o = fx.refused(&["verify", "run", "--token", &token, &check(&fx, "echo 1 > new")]);
    assert!(o.stderr.contains("changed the files"), "{}", o.stderr);
    holds(&fx, &token, "test ! -e new && test ! -e built");
    // A commit that a run made there does not stay either.
    let head = git(&fx.root, &["rev-parse", "HEAD"]);
    holds(&fx, &token, "git -c user.name=x -c user.email=x@x commit -q --allow-empty -m x");
    holds(&fx, &token, &format!("test $(git rev-parse HEAD) = {head}"));
    assert_eq!(kept(&fx).len(), 1);
}

#[test]
fn the_checkout_goes_with_its_verification() {
    let fx = with_design(Fx::light_intent());
    let token = start(&fx);
    holds(&fx, &token, "true");
    let first = kept(&fx);
    // The next verification takes the place of the one before.
    let newer = fx.must(&["verify", "abandon", "V-1", "--why", "Over."]);
    assert!(kept(&fx).is_empty(), "{first:?} {}", newer.all());
    let token = start(&fx);
    holds(&fx, &token, "true");
    let token = start(&fx);
    holds(&fx, &token, "true");
    let now = kept(&fx);
    assert!(now.len() == 1 && now[0].to_string_lossy().ends_with("V-3"), "{now:?}");
    // A record takes it away too.
    let verifier = bf::context::caller::Caller {
        session: "verifier".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let ident = format!("verify record {token}");
    let key = fx.project().read_key().unwrap();
    bf::context::caller::write_pass_in(&key, &fx.state_dir(), &ident, &verifier).unwrap();
    let file = fx.root.parent().unwrap().join("results.md");
    fs::write(&file, "- N-1 | pass | It loads.\n  steps: Opened it.\n").unwrap();
    fx.must(&["verify", "record", "--token", &token, "--file", file.to_str().unwrap()]);
    assert!(kept(&fx).is_empty());
}

#[test]
fn a_checkout_in_use_stays_and_an_old_one_of_another_intent_goes() {
    let fx = with_design(Fx::light_intent());
    let token = start(&fx);
    let mark = fx.root.parent().unwrap().join("under-way");
    let line = format!("touch '{}'; sleep 2; test -f seed.txt || test -d .git", mark.display());
    std::thread::scope(|s| {
        let long = s.spawn(|| run(&fx, &token, &line));
        while !mark.exists() {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        fx.must(&["verify", "abandon", "V-1", "--why", "Too slow."]);
        assert_eq!(kept(&fx).len(), 1, "a run is under way in it");
        assert_eq!(long.join().unwrap()["exit"], 0);
    });
    // One of another intent stays until nobody used it for a week.
    let mine = kept(&fx).remove(0);
    let name = mine.file_name().unwrap().to_string_lossy().into_owned();
    let words: Vec<&str> = name.split('-').collect();
    let other = mine.with_file_name(format!("bf-check-{}-00000000-V-1", words[2]));
    fs::create_dir(&other).unwrap();
    let lock = fs::File::create(other.join("lock")).unwrap();
    let token = start(&fx);
    holds(&fx, &token, "true");
    assert!(!mine.exists() && other.exists());
    let week = std::time::Duration::from_secs(8 * 24 * 60 * 60);
    lock.set_modified(std::time::SystemTime::now() - week).unwrap();
    holds(&fx, &token, "true");
    assert!(!other.exists());
    // A link in its place is not followed.
    let place = kept(&fx).remove(0);
    fs::remove_dir_all(&place).unwrap();
    std::os::unix::fs::symlink(&fx.root, &place).unwrap();
    let o = fx.refused(&["verify", "run", "--token", &token, &check(&fx, "true")]);
    assert!(o.stderr.contains("is taken by"), "{}", o.stderr);
}

#[test]
fn describe_and_head_answer_as_in_the_project() {
    let fx = with_design(Fx::light_intent());
    git(&fx.root, &["tag", "-a", "v1.0", "-m", "one"]);
    commit(&fx.root, &[("more.txt", "more\n")]);
    let (head, said) = (git(&fx.root, &["rev-parse", "HEAD"]), git(&fx.root, &["describe"]));
    assert!(said.starts_with("v1.0-1-g"), "{said}");
    let token = start(&fx);
    holds(&fx, &token, &format!("test $(git describe) = {said} && test $(git rev-parse HEAD) = {head}"));
    holds(&fx, &token, "! git symbolic-ref -q HEAD && test -z \"$(git status --porcelain)\"");
    let receipts = bf::evidence::load_receipts(&fx.project()).unwrap();
    assert!(receipts.iter().all(|r| r.seal_ok && r.v["commit"] == head.as_str()));
}

#[test]
fn a_sparse_checkout_of_the_project_leaves_nothing_out() {
    let fx = with_design(Fx::light_intent());
    commit(&fx.root, &[("in/a.txt", "a\n"), ("out/b.txt", "b\n")]);
    git(&fx.root, &["sparse-checkout", "set", "in", "factory"]);
    assert!(!fx.root.join("out/b.txt").exists());
    let token = start(&fx);
    holds(&fx, &token, "test -f in/a.txt && test -f out/b.txt");
}

#[test]
fn submodules_are_filled_from_this_machine_and_a_missing_one_is_named() {
    let fx = with_design(Fx::light_intent());
    let base = fx.root.parent().unwrap().to_path_buf();
    for name in ["inner", "part"] {
        fs::create_dir_all(base.join(name)).unwrap();
        git(&base.join(name), &["init", "-q", "-b", "main"]);
    }
    let allow = "protocol.file.allow=always";
    commit(&base.join("inner"), &[("i.txt", "inner\n")]);
    let add = |to: &Path, name: &str| {
        let from = base.join(name).to_string_lossy().into_owned();
        git(to, &["-c", allow, "submodule", "--quiet", "add", &from, &format!("mods/{name}")]);
    };
    add(&base.join("part"), "inner");
    commit(&base.join("part"), &[("p.txt", "part\n")]);
    add(&fx.root, "part");
    commit(&fx.root, &[("top.txt", "top\n")]);
    let there = "test -f mods/part/p.txt && test -f mods/part/mods/inner/i.txt";
    // The submodule in the submodule was never fetched.
    let token = start(&fx);
    let v = run(&fx, &token, "test -f mods/part/p.txt && test -z \"$(ls mods/part/mods/inner)\"");
    assert_eq!(v["exit"], 0, "{v}");
    named_everywhere(&fx, &token, &v, "the submodule mods/part/mods/inner at the commit");
    let token = start(&fx);
    holds(&fx, &token, "true");
    git(&fx.root, &["-c", allow, "submodule", "--quiet", "update", "--init", "--recursive"]);
    // The verification that is under way sees what was fetched.
    holds(&fx, &token, there);
    holds(&fx, &token, there);
    // Taken out of the project's folder, it is still in what git kept.
    git(&fx.root, &["submodule", "--quiet", "deinit", "-f", "mods/part"]);
    let token = start(&fx);
    holds(&fx, &token, there);
}

#[test]
fn a_submodule_commit_that_only_a_linked_worktree_has_is_found() {
    let fx = with_design(Fx::light_intent());
    let base = fx.root.parent().unwrap().to_path_buf();
    let part = base.join("part");
    fs::create_dir_all(&part).unwrap();
    git(&part, &["init", "-q", "-b", "main"]);
    commit(&part, &[("p.txt", "one\n")]);
    let allow = "protocol.file.allow=always";
    git(&fx.root, &["-c", allow, "submodule", "--quiet", "add", part.to_str().unwrap(), "part"]);
    commit(&fx.root, &[("top.txt", "top\n")]);
    let tree = base.join("tree");
    git(&fx.root, &["worktree", "add", "-q", "-b", "feat", tree.to_str().unwrap()]);
    git(&tree, &["-c", allow, "submodule", "--quiet", "update", "--init"]);
    commit(&part, &[("new.txt", "two\n")]);
    git(&tree.join("part"), &["-c", allow, "pull", "-q", "origin", "main"]);
    git(&tree, &["commit", "-qam", "bump"]);
    let by = bf::context::caller::Caller {
        session: "asker".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let p = fx.project();
    let dirs = [tree.display().to_string()];
    let s = bf::verify::start::start(&mut bf::statecache::Cx::new(&p), &by, &dirs).unwrap();
    holds(&fx, &s.token, "test -f part/new.txt");
}

#[test]
fn files_that_a_partial_clone_never_fetched_are_left_out_and_named() {
    let fx = with_design(Fx::light_intent());
    commit(&fx.root, &[("in/a.txt", "a\n"), ("out/b.txt", "b\n"), ("out/c.txt", "c\n")]);
    // The project becomes a partial clone of what it was.
    let base = fx.root.parent().unwrap().to_path_buf();
    git(&base, &["clone", "-q", "--bare", fx.root.to_str().unwrap(), "hub"]);
    git(&base.join("hub"), &["config", "uploadpack.allowFilter", "true"]);
    let hub = format!("file://{}", base.join("hub").display());
    git(&base, &["clone", "-q", "--filter=blob:none", "--sparse", &hub, "partial"]);
    git(&base.join("partial"), &["sparse-checkout", "set", "in", "factory"]);
    fs::remove_dir_all(fx.root.join(".git")).unwrap();
    fs::rename(base.join("partial/.git"), fx.root.join(".git")).unwrap();
    fs::remove_dir_all(fx.root.join("out")).unwrap();
    git(&base, &["-C", "hub", "config", "uploadpack.allowFilter", "false"]);
    let token = start(&fx);
    let line = "test -f in/a.txt && test ! -e out/b.txt && test ! -e out/c.txt";
    holds(&fx, &token, line);
    let v = run(&fx, &token, line);
    assert_eq!(v["exit"], 0, "{v}");
    named_everywhere(&fx, &token, &v, "2 files that this partial clone never fetched, such as out/b.txt");
}

/// Puts `text` into the project's store of Git LFS and gives its pointer.
fn stored(fx: &Fx, text: &[u8]) -> (PathBuf, String) {
    let oid = bf::util::sha256_hex(text);
    let dir = fx.root.join(".git/lfs/objects").join(&oid[..2]).join(&oid[2..4]);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(&oid), text).unwrap();
    let head = "version https://git-lfs.github.com/spec/v1";
    (dir.join(&oid), format!("{head}\noid sha256:{oid}\nsize {}\n", text.len()))
}

#[test]
fn files_of_git_lfs_come_from_the_store_and_a_missing_one_is_named() {
    let fx = with_design(Fx::light_intent());
    let (kept, pointer) = stored(&fx, b"real\0data\n");
    let rule = "*.bin filter=lfs diff=lfs merge=lfs -text\n";
    commit(&fx.root, &[(".gitattributes", rule), ("a b.bin", &pointer), ("none.bin", ""), ("t.txt", "t\n")]);
    let token = start(&fx);
    let same = format!("cmp 'a b.bin' '{}'", kept.display());
    holds(&fx, &token, &same);
    // Written again with the same content, git has to read it anew, and it is no edit.
    holds(&fx, &token, "cp 'a b.bin' x && cat x > 'a b.bin' && rm x && test -z \"$(git status --porcelain)\"");
    let adds = check(&fx, "echo 1 >> 'a b.bin'");
    assert!(fx.refused(&["verify", "run", "--token", &token, &adds]).stderr.contains("changed the files"));
    holds(&fx, &token, &same);
    fs::remove_file(&kept).unwrap();
    let token = start(&fx);
    let v = run(&fx, &token, "head -n 1 'a b.bin' | grep -q ^version");
    assert_eq!(v["exit"], 0, "{v}");
    named_everywhere(&fx, &token, &v, "the contents of 1 Git LFS files, which are only pointers, such as a b.bin");
}

#[test]
fn what_was_fetched_before_the_runs_is_no_caution_and_a_start_with_no_run_is_one() {
    let fx = with_design(Fx::light_intent());
    let (kept, pointer) = stored(&fx, b"real\n");
    commit(&fx.root, &[(".gitattributes", "*.bin filter=lfs\n"), ("a.bin", &pointer)]);
    fs::remove_file(&kept).unwrap();
    let token = start(&fx);
    fs::write(&kept, b"real\n").unwrap();
    let v = run(&fx, &token, "grep -q real a.bin");
    assert_eq!(v["exit"], 0, "{v}");
    let proof = format!("receipts: {}", v["id"].as_str().unwrap());
    assert_eq!(caution_with(&fx, &token, &proof), "");
    fs::remove_file(&kept).unwrap();
    let token = start(&fx);
    let said = caution_with(&fx, &token, "steps: Opened it.");
    assert!(said.contains("when the final check began") && said.contains("a.bin"), "{said}");
}

#[test]
fn a_filter_of_the_repositorys_own_settings_works_in_the_checkout() {
    let fx = with_design(Fx::light_intent());
    git(&fx.root, &["config", "filter.up.smudge", "tr a-z A-Z"]);
    git(&fx.root, &["config", "filter.up.clean", "tr A-Z a-z"]);
    commit(&fx.root, &[(".gitattributes", "*.up filter=up\n"), ("w.up", "word\n")]);
    let token = start(&fx);
    holds(&fx, &token, "grep -q WORD w.up");
    // One that reads a key in git's own folder, and the files that the settings ignore.
    fs::create_dir_all(fx.root.join(".git/crypt")).unwrap();
    fs::write(fx.root.join(".git/crypt/key"), "k").unwrap();
    // The state of what git is doing in the project is no part of it.
    for name in ["rebase-merge", "rebase-apply", "sequencer"] {
        fs::create_dir_all(fx.root.join(".git").join(name)).unwrap();
        fs::write(fx.root.join(".git").join(name).join("todo"), "x").unwrap();
    }
    let reads = "cat \"$(git rev-parse --git-common-dir)/crypt/key\" >/dev/null && tr ";
    git(&fx.root, &["config", "filter.up.smudge", &format!("{reads} a-z A-Z")]);
    git(&fx.root, &["config", "filter.up.clean", &format!("{reads} A-Z a-z")]);
    fs::write(fx.root.join(".git/mine"), "gen\n").unwrap();
    git(&fx.root, &["config", "core.excludesFile", ".git/mine"]);
    let token = start(&fx);
    holds(&fx, &token, "grep -q WORD w.up && touch w.up gen");
    holds(&fx, &token, "grep -q WORD w.up && test -f gen && test -z \"$(ls .git | grep -E 'rebase|sequencer|bf-')\"");
}

#[test]
fn a_failing_check_behind_a_shell_word_is_refused_or_keeps_its_exit() {
    let fx = with_design(Fx::light_intent());
    let token = start(&fx);
    for (i, word) in ["|", "||", ";", "&&", "&"].iter().enumerate() {
        registered(&fx.project(), &format!("x{i}"), &["false", word, "true"]);
        let o = fx.refused(&["verify", "run", "--token", &token, &format!("x{i}")]);
        assert!(o.stderr.contains(&format!("`{word}`")), "{}", o.stderr);
    }
    assert!(bf::evidence::load_receipts(&fx.project()).unwrap().is_empty());
    assert_eq!(run(&fx, &token, "exit 3")["exit"], 3);
    // A shell that the verifier starts itself ends as its line does, which the shown command says.
    let v = run(&fx, &token, "false | true");
    assert!(v["exit"] == 0 && v["command"] == "sh -c false | true", "{v}");
}

#[test]
fn a_failed_run_of_the_same_check_is_shown_beside_the_proof() {
    let fx = with_design(Fx::light_intent());
    ignore(&fx, "built");
    let token = start(&fx);
    // One check, whose end hangs on what another run built.
    let check = || run(&fx, &token, "test -f built")["id"].as_str().unwrap().to_string();
    let bad = check();
    holds(&fx, &token, "echo 1 > built");
    let good = check();
    holds(&fx, &token, "rm built");
    let late = check();
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("results.md");
    fs::write(&file, format!("- N-1 | pass | It loads.\n  receipts: {good}\n")).unwrap();
    let by = bf::context::caller::Caller {
        session: "verifier".into(),
        agent: String::new(),
        agent_type: String::new(),
    };
    let handed = bf::verify::record::Handed {
        token: &token,
        file: &file,
        dirs: &[],
    };
    let p = fx.project();
    let mut cx = bf::statecache::Cx::new(&p);
    assert!(bf::verify::record::record(&mut cx, &by, &handed).unwrap().passing);
    let shown = fx.must(&["verify", "show", "--json"]).json();
    let failed = &shown["results"][0]["receipts"][0]["failed_runs"];
    assert_eq!(*failed, serde_json::json!([bad, late]), "{shown}");
}
