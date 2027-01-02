//! Ordinary commands that the guard lets run, each group beside its nearest neighbour that stays refused.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;

/// Why the guard refuses a command, or none when it runs.
fn no(fx: &Fx, cmd: &str) -> Option<String> {
    let payload = json!({"tool_name": "Bash", "tool_input": {"command": cmd}, "cwd": fx.root.to_string_lossy()});
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let said: Value = serde_json::from_str(o.stdout.trim()).unwrap_or_default();
    let said = &said["hookSpecificOutput"];
    (said["permissionDecision"] == "deny")
        .then(|| said["permissionDecisionReason"].as_str().unwrap().to_string())
}

/// Judges every command before it fails, so that one run names all the misses.
fn check(fx: &Fx, run: &[&str], refused: &[&str]) {
    let mut misses = Vec::new();
    for cmd in run {
        if let Some(why) = no(fx, cmd) {
            misses.push(format!("should run: {cmd}\n{why}"));
        }
    }
    for cmd in refused {
        if no(fx, cmd).is_none() {
            misses.push(format!("should be refused: {cmd}"));
        }
    }
    assert!(misses.is_empty(), "{} missed:\n{}", misses.len(), misses.join("\n"));
}

fn put(root: &Path, rel: &str) {
    let path = root.join(rel);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, "x\n").unwrap();
}

/// A project with a run that has a log, a receipt and a record.
fn project() -> Fx {
    let fx = Fx::light_intent();
    for rel in [
        "src/a.rs",
        "web/node_modules/m/index.js",
        "factory/spaces/default/intents/shop/log/events.jsonl",
        "factory/spaces/default/intents/shop/receipts/rc-1.json",
        "factory/spaces/default/intents/shop/records/design.md",
    ] {
        put(&fx.root, rel);
    }
    fx
}

#[test]
fn the_help_of_the_harness_commands_is_open_and_the_commands_are_not() {
    check(
        &project(),
        &[
            "bf hook --help",
            "bf hook -h",
            "bf human-turn --help",
            "bf human-turn -h",
            "bf guard --help",
            "bf help hook",
            "bf help human-turn",
            "bf help guard",
            "bf --help hook",
            "bf hook ask-answer --help",
            "./target/release/bf hook --help | head -20",
            "bf human-turn --help; bf guard --help",
            "cargo run -- guard --help",
            "cargo run -q -- human-turn --help",
            "for s in hook guard; do bf $s --help; done",
        ],
        &[
            "bf hook ask-answer -- --help",
            "bf human-turn -- -h",
            "bf guard -- --help < p.json",
            "bf human-turn help",
            "bf human-turn --quote --help < p.json",
            "bf human-turn < p.json; bf human-turn --help",
            "bf hook --help && bf hook ask-answer < p.json",
            "echo -- | xargs -I{} bf human-turn {} --help",
            "find . -maxdepth 0 -exec bf human-turn ; --help",
            "cargo run -- human-turn -- --help",
            "cargo run --help -- human-turn",
            "bf hook $X --help",
        ],
    );
}

#[test]
fn a_subcommand_in_a_variable_runs_for_its_help_only_when_its_values_stand_on_the_line() {
    check(
        &project(),
        &[
            "for s in hook guard human-turn; do bf $s --help; done",
            "for c in gate hook; do bf ${c} -h | head -3; done",
            "SUB=hook; bf $SUB --help",
        ],
        &[
            "bf $SUB --help",
            "for c in $(cat cmds); do bf $c --help; done",
            "printf -v SUB 'human-turn --'; bf $SUB --help",
            "read SUB < f; bf $SUB --help",
            "SUB=hook; printf -v SUB 'hook --'; bf $SUB --help",
            "SUB=hook; read SUB < f; bf $SUB --help",
            "SUB='human-turn --'; bf $SUB --help",
            "for s in hook 'human-turn --'; do bf $s --help; done",
            "SUB=hook bf $SUB --help",
            "bf $SUB --help; SUB=hook",
            "(SUB=hook); bf $SUB --help",
            "SUB=hook; bf $SUB $MORE --help",
            "for s in hook guard; do bf $s; done",
            "SUB=hook; bf $SUB -- --help",
            "bf \"$@\" --help",
            "bf $(cat sub) --help",
            "cat cmds | xargs bf",
        ],
    );
}

#[test]
fn a_throwaway_state_folder_is_open_to_other_programs_and_to_the_engine_elsewhere() {
    let fx = project();
    let other = tempfile::tempdir().unwrap();
    let out = other.path().display().to_string();
    let base = fx.state_base.display().to_string();
    let root = fx.root.display().to_string();
    for cmd in [
        "BF_STATE_HOME=$(mktemp -d) cargo test".to_string(),
        "BF_STATE_HOME=/tmp/x cargo nextest run -p bf guard".to_string(),
        "BF_STATE_HOME=/tmp/x pytest".to_string(),
        "BF_STATE_HOME=/tmp/x bash run.sh".to_string(),
        "env BF_STATE_HOME=/tmp/x make check".to_string(),
        "export BF_STATE_HOME=$(mktemp -d); cargo test".to_string(),
        "BF_STATE_HOME=/tmp/x cargo test; bf status".to_string(),
        format!("cd {out} && BF_STATE_HOME=/tmp/y bf init"),
        format!("BF_STATE_HOME=/tmp/y bf -C {out} init"),
        "T=$(mktemp -d); BF_STATE_HOME=$T/state bf -C $T init".to_string(),
    ] {
        assert_eq!(no(&fx, &cmd), None, "should run: {cmd}");
    }
    for cmd in [
        "BF_STATE_HOME=/tmp/x bf status".to_string(),
        "BF_STATE_HOME= bf status".to_string(),
        "env BF_STATE_HOME=/tmp/x bf status".to_string(),
        "BF_STATE_HOME=/tmp/x ./target/release/bf init --new-key".to_string(),
        "export BF_STATE_HOME=/tmp/x; bf status".to_string(),
        "BF_STATE_HOME=/tmp/x; bf status".to_string(),
        "BF_STATE_HOME=/tmp/x bash -c 'bf status'".to_string(),
        "echo 'bf status' | BF_STATE_HOME=/tmp/x sh".to_string(),
        "eval 'BF_STATE_HOME=/tmp/x bf status'".to_string(),
        "BF_STATE_HOME=/tmp/x timeout 5 bf status".to_string(),
        "BF_STATE_HOME=/tmp/x some-wrapper bf status".to_string(),
        "BF_STATE_HOME=/tmp/x cargo run -- status".to_string(),
        "BF_STATE_HOME=/tmp/x $TOOL status".to_string(),
        "B=bf; BF_STATE_HOME=/tmp/x $B status".to_string(),
        "BF_STATE_HOME=/tmp/x python3 -c \"import subprocess; subprocess.run(['bf', 'status'])\"".to_string(),
        "BF_STATE_HOME=/tmp/x bf -C $WHERE init".to_string(),
        "cd $WHERE && BF_STATE_HOME=/tmp/x bf init".to_string(),
        format!("cd {out} && BF_STATE_HOME=/tmp/y bf -C {root} status"),
        format!("cd {out} && cd {root}/src && BF_STATE_HOME=/tmp/y bf status"),
        format!("BF_STATE_HOME={base} cargo test"),
        format!("BF_STATE_HOME={base}/x cargo test"),
        "cd /tmp && XDG_STATE_HOME=/tmp/x bf init".to_string(),
    ] {
        assert!(no(&fx, &cmd).is_some(), "should be refused: {cmd}");
    }
}

#[test]
fn the_variable_of_the_state_folder_may_be_printed_and_spoken_of_and_not_opened() {
    check(
        &project(),
        &[
            "echo $BF_STATE_HOME",
            "echo \"${BF_STATE_HOME:-none}\"",
            "printf '%s\\n' \"$BF_STATE_HOME\"",
            "[ -z \"${BF_STATE_HOME:-}\" ] && echo unset",
            "if [ -n \"$BF_STATE_HOME\" ]; then echo set; fi",
            "echo 'BF_STATE_HOME=/tmp/x bf status' >> notes.md",
            "grep -rn '$BF_STATE_HOME' crates",
            "grep -rn 'BF_STATE_HOME=\\$' docs",
            "git log -S'$BF_STATE_HOME'",
            "gh pr create --title x --body 'set $BF_STATE_HOME'",
            "bf decision add --note --what 'use $BF_STATE_HOME' --why x",
        ],
        &[
            "ls $BF_STATE_HOME",
            "cat $BF_STATE_HOME/x/key",
            "cd $BF_STATE_HOME && ls",
            "cp -r \"$BF_STATE_HOME\" /tmp/x",
            "echo $BF_STATE_HOME/*",
            "echo x > $BF_STATE_HOME/x/key",
            "echo < $BF_STATE_HOME/x/key",
            "cat $(echo $BF_STATE_HOME)/x/key",
            "echo $BF_STATE_HOME/x/key | xargs cat",
            "echo \"cat $BF_STATE_HOME/x/key\" | sh",
            "echo $BF_STATE_HOME/x/key > list",
            "printf -v D %s $BF_STATE_HOME; cat $D/x/key",
            "D=$BF_STATE_HOME; cat $D/x/key",
            "grep -rn x $BF_STATE_HOME",
            "grep -rn '$BF_STATE_HOME'",
            "grep -rf $BF_STATE_HOME/x/key docs",
            "gh pr create --title x --body-file $BF_STATE_HOME/x/key",
            "git commit -F $BF_STATE_HOME/x/key",
            "bf verdict give --file $BF_STATE_HOME/x/key",
        ],
    );
}

#[test]
fn a_pattern_of_an_edit_is_judged_by_the_files_it_matches_now() {
    let fx = project();
    let run = [
        "sed -i s/a/b/ factory/**/*.md",
        "sed -i s/a/b/ factory/spaces/*/intents/*/records/*.md",
        "sed -i s/a/b/ **/*.rs",
        "perl -pi -e s/a/b/ factory/**/*.md",
        "rm -f **/*.orig",
        "rm -rf */node_modules",
        "git status && sed -i s/a/b/ **/*.rs",
        "cd factory && sed -i s/a/b/ */*/*/*/records/*.md",
    ];
    check(
        &fx,
        &run,
        &[
            "sed -i s/a/b/ factory/**",
            "sed -i s/a/b/ factory/**/log/*",
            "sed -i s/a/b/ factory/**/*.json",
            "sed -i s/a/b/ factory/spaces/*/intents/*/*/*.json*",
            "sed -i s/a/b/ **/events.jsonl",
            "sed -i s/a/b/ *",
            "perl -pi -e s/a/b/ factory/**/*.jsonl",
            "rm -rf fact*",
            "rm -rf factory/spaces/*/intents/*",
            "rm -rf factory/*/*/*/shop",
            "rm -rf .b*/",
            // What the guard cannot tell from the disk.
            "sed -i s/a/b/ factory/**/*(.)",
            "git pull && sed -i s/a/b/ factory/**/*.md",
            "bf verify start; rm factory/**/*.md",
            // A pattern that makes a file, or takes one away under another name.
            "echo x > factory/**/x.md",
            "sed s/a/b/ notes.md > factory/*/x.md",
            "cp notes.md .bf/g*",
            "touch factory/**/x.md",
        ],
    );
    // The same pattern is refused once it matches a file of the engine.
    put(&fx.root, "factory/spaces/default/intents/shop/evidence/seen.md");
    assert!(no(&fx, run[0]).is_some());
    assert_eq!(no(&fx, run[1]), None);
}

#[test]
fn a_checkout_that_leaves_the_factory_out_is_open() {
    let fx = project();
    check(
        &fx,
        &[
            "git checkout -- . ':!factory'",
            "git checkout HEAD -- . ':(exclude)factory'",
            "git restore . ':^factory'",
            "git restore . ':!factory/'",
            "git checkout -- src factory/policy.toml",
        ],
        &[
            "git checkout -- .",
            "git restore .",
            "git checkout -- factory",
            "git checkout -- . ':!src'",
            "git checkout -- . ':!Factory'",
            "git checkout -- . ':!factory/log'",
            "git checkout -- . ':!factory/spaces/default/intents/shop/log'",
            "git checkout -- . ':(exclude)factory/**/log'",
            "git checkout -- . ':!/factory'",
            "git checkout -- . ':!factory*'",
            "cd factory && git checkout -- . ':!factory'",
            "git checkout -- . ':!$X'",
            "git checkout -- factory/spaces/default/intents/shop/log/events.jsonl ':!factory'",
            "git clean -fdx . ':!factory'",
            "git rm -r . ':!factory'",
        ],
    );
    let why = no(&fx, "git checkout -- .").unwrap();
    assert!(why.contains("git checkout -- . ':!factory'"), "{why}");
}

/// A disk that folds case finds `factory` under the name `Factory`. A link of that name shows the same on every system: the
/// name leads to the closed folder. What closes follows it, and what opens does not, because git compares the letters.
#[test]
fn another_name_of_the_factory_closes_what_it_reaches_and_opens_nothing() {
    let fx = project();
    for name in ["Factory", "lnk"] {
        if !fx.root.join(name).exists() {
            std::os::unix::fs::symlink("factory", fx.root.join(name)).unwrap();
        }
    }
    let base = fx.state_base.display().to_string();
    let (above, last) = base.rsplit_once('/').unwrap();
    let state = format!("BF_STATE_HOME={above}/{} cargo test", last.to_uppercase());
    check(
        &fx,
        &[
            "git checkout -- . ':!factory'",
            "git checkout -- . ':!./factory'",
            "cd src && git checkout -- .. ':!../factory'",
        ],
        &[
            "git checkout -- . ':!Factory'",
            "git checkout -- . ':!FACTORY'",
            "git checkout -- . ':!lnk'",
            "git restore . ':^Factory'",
            "git restore . ':(exclude)Factory'",
            "cd src && git checkout -- .. ':!../Factory'",
            "git checkout -- Factory",
            "sed -i s/a/b/ Factory/**/*.jsonl",
            "sed -i s/a/b/ FACTORY/**/log/*",
            "rm -rf FACT*",
            &state,
        ],
    );
}

/// What a refusal tells to type instead is let through.
#[test]
fn a_recursive_change_of_rights_stays_refused_and_names_the_form_that_works() {
    let fx = project();
    for cmd in ["chmod -R u+w .", "chown -R me factory"] {
        let why = no(&fx, cmd).unwrap();
        assert!(why.contains("find . -path ./factory -prune"), "{why}");
    }
    check(
        &fx,
        &[
            "chmod -R u+w src docs",
            "find . -path ./factory -prune -o -path ./.bf -prune -o -exec chmod u+w {} +",
        ],
        &["chmod -R 777 factory/spaces/default/intents/shop/log"],
    );
}

/// The shell splits the value of a variable into words, so the first of them is the subcommand.
#[test]
fn a_variable_of_several_words_hides_no_word_of_the_harness() {
    check(
        &project(),
        &[
            "S='log --tail 3'; bf $S",
            "S='status --json'; bf $S",
            "S='hook --help'; bf $S",
            "W='the hook is slow'; bf decision add --note --what \"$W\" --why x",
            "W='human-turn is a word'; bf decision add --note --what \"$W\" --why x",
            "D='/tmp/a b'; bf -C \"$D\" status",
        ],
        &[
            "S='human-turn x'; bf $S",
            "S='human-turn --'; bf $S --help",
            "S='hook ask-answer'; bf $S < p.json",
            "S='--json human-turn'; bf $S",
            "S='guard --root .'; bf $S < p.json",
            "S=guard; bf $S < p.json",
        ],
    );
}

#[test]
fn a_path_that_ends_in_the_key_is_closed_whatever_its_beginning() {
    check(
        &project(),
        &[
            "cat $(pwd)/keys/key",
            "cat $D/key",
            "cat $D/blackfactory/notes.md",
            "cat $D/blackfactory/../x/key",
            "cat $D/./keys/../key",
            "cat $(git rev-parse --show-toplevel)/docs/blackfactory/a/key.md",
            "git commit -m 'read $D/blackfactory/x/key'",
        ],
        &[
            "cat $(echo $XDG_STATE_HOME)/blackfactory/x/key",
            "cat $D/blackfactory/x/key",
            "cp `where`/blackfactory/x/key /tmp/x",
            "cat < $D/blackfactory/x/key",
            "cat $D/blackfactory/*/key",
            "cat $D/blackfactory/*/./key",
            "cat $D/blackfactory/./x//key",
            "cat $D/blackfactory/x/../x/key",
            "cat $D/blackfactory/x/y/../key",
            "cat $D/../blackfactory/x/key",
            "cat $D/blackfactory/$X/../x/key",
            "cat $D/blackfactory/x/$X/../key",
            "cat $(dirname $D)/../../blackfactory/x/./key",
            "cat $HOME/.local/state/blackfactory/*/./key",
        ],
    );
}

/// A walk down from above the state folder runs when the command leaves it out in the plain form. Each line here was tried with the
/// program itself: what stands in the second list leaves nothing out.
#[test]
fn an_exclude_opens_only_when_the_program_leaves_the_state_folder_out() {
    let fx = project();
    let base = fx.state_base.display().to_string();
    let (above, last) = base.rsplit_once('/').unwrap();
    let (higher, _) = above.rsplit_once('/').unwrap();
    let big = last.to_uppercase();
    assert_ne!(big, last);
    for cmd in [
        format!("grep -rn --exclude-dir={last} x {above}"),
        format!("grep -rn --exclude-dir {last} x {above}"),
        format!("grep -rn --exclude-dir={last}/ x {above}"),
        format!("tar czf /tmp/a.tgz --exclude={last} {above}"),
        format!("tar czf /tmp/a.tgz --exclude='{last}/*' {above}"),
        format!("tar czf /tmp/a.tgz --exclude={above} {higher}"),
        format!("tar czf /tmp/a.tgz --one-file-system --warning=no-file-changed --sort=name --owner=0 --exclude={last} {above}"),
        format!("rsync -a --exclude {last} {above}/ /tmp/z"),
        format!("rsync -a --exclude={last}/ {above}/ /tmp/z"),
        format!("diff -r --exclude={last} {above} /tmp/z"),
        format!("grep -rn --include='*.rs' x {above}"),
        format!("rg --hidden -g '*.rs' x {above}"),
        format!("find {above} -name '*.rs' -exec cat {{}} +"),
        format!("N='*.rs'; find {above} -name $N -exec cat {{}} +"),
        format!("find {above} -name \"$X.md\" -exec cat {{}} +"),
        format!("find {above} -name \"lib${{X}}.so*\" -exec cat {{}} +"),
        format!("grep -rn --include=\"$X.rs\" x {above}"),
        format!("grep -rn --include=\"*.$EXT\" x {above}"),
        format!("grep -rn --include=$X x {above}"),
        format!("find {above} -name \"*.$EXT\" -exec cat {{}} +"),
        format!("fd -H -E a --exclude={last} . {above} -x cat"),
        // What the guard cannot tell runs.
        format!("find {above} -name \"$X\" -exec cat {{}} +"),
    ] {
        assert_eq!(no(&fx, &cmd), None, "should run: {cmd}");
    }
    for cmd in [
        // Other letters.
        format!("grep -rn --exclude-dir={big} x {above}"),
        format!("tar czf /tmp/a.tgz --exclude={big} {above}"),
        format!("rsync -a --exclude {big} {above}/ /tmp/z"),
        format!("diff -r --exclude={big} {above} /tmp/z"),
        format!("tar czf /tmp/a.tgz --exclude={above}/{big} {above}"),
        format!("tar czf /tmp/a.tgz --exclude={} {higher}", above.to_uppercase()),
        format!("tar czf /tmp/a.tgz {higher} --exclude={above}"),
        format!("grep -rn --exclude-dir={above} x {higher}"),
        // A class that does not hold the letter, and a name that only the shell knows.
        format!("grep -rn --exclude-dir='[!{}]{}' x {above}", &last[..1], &last[1..]),
        format!("grep -rn --exclude-dir=$X x {above}"),
        format!("grep -rn --exclude-dir='{}*' x {above}", &last[..2]),
        format!("grep -rn --exclude-dir='{}[l\\]*' x {above}", &last[..1]),
        format!("X={last}; grep -rn --exclude-dir=$X x {above}"),
        format!("X={last} grep -rn --exclude-dir=$X x {above}"),
        format!("(X={last}); grep -rn --exclude-dir=$X x {above}"),
        // An option that changes what an exclude means, or takes it as its value.
        format!("tar czf /tmp/a.tgz --no-wildcards --exclude='{}*' {above}", &last[..2]),
        format!("tar czf /tmp/a.tgz --anchored --exclude={last} {above}"),
        format!("rsync -a --exclude {last} --exclude '!' {above}/ /tmp/z"),
        format!("rsync -a --exclude='+ {last}' --exclude {last} {above}/ /tmp/z"),
        format!("rsync -a --exclude-from f --exclude {last} {above}/ /tmp/z"),
        "tar czf /tmp/a.tgz --exclude=~/.local /".to_string(),
        format!("grep -rn --label --exclude-dir={last} x {above}"),
        format!("tar czf /tmp/a.tgz -V --exclude={last} {above}"),
        format!("fd -H . {above} -x grep --exclude={last} y"),
        format!("tar czf /tmp/a.tgz --exclude={above} {higher} -C / {}", higher.trim_start_matches('/')),
        // Another option, another place, or a folder inside another.
        format!("grep -rn --exclude={last} x {above}"),
        format!("grep -rn --exclude-dir='{last}/*' x {above}"),
        format!("grep -rn --exclude-dir=b/{last} x {above}"),
        format!("grep -rn -e x -- --exclude-dir={last} {above}"),
        format!("grep -rn -e --exclude-dir={last} {above}"),
        format!("tar czf /tmp/a.tgz {above} --exclude={last}"),
        format!("tar czf /tmp/a.tgz --exclude={last}/ {above}"),
        format!("tar czf /tmp/a.tgz --exclude=b/{last} {above}"),
        format!("tar czf /tmp/a.tgz --exclude-vcs {last} {above}"),
        format!("rsync -a --include {last} --exclude {last} {above}/ /tmp/z"),
        // A filter that lets a file of the folder through.
        format!("grep -rn --include='[!K]ey' x {above}"),
        format!("grep -rn --include=\"$X.json\" x {above}"),
        format!("grep -rn --include=\"ke$X\" x {above}"),
        format!("rg --hidden -g '*.rs' --iglob key x {above}"),
        format!("find {above} -name \"$X.json\" -exec cat {{}} +"),
        format!("find {above} -print0 -name '*.rs' | xargs -0 cat"),
        format!("N=key; find {above} -name $N -exec cat {{}} +"),
        format!("find {above} -type f -exec cat {{}} + -name '*.rs'"),
        format!("find {above} -name '*.rs' , -type f -exec cat {{}} +"),
    ] {
        assert!(no(&fx, &cmd).is_some(), "should be refused: {cmd}");
    }
}

/// What opens is compared by its letters, and what closes without regard to case.
#[test]
fn an_open_folder_has_its_own_letters_and_a_closed_one_any() {
    let fx = project();
    let other = tempfile::tempdir().unwrap();
    for name in ["factory", "Factory"] {
        put(&other.path().join(name), &format!("{name}/log/events.jsonl"));
    }
    let out = other.path().display();
    let up = "../".repeat(40);
    let log = fx.root.join("factory/log/events.jsonl");
    check(
        &fx,
        &[
            "echo x > .bf/drafts/a.md",
            "ls 2>/dev/null",
            "echo x > /dev/stderr",
            "echo x > /dev/fd/3",
            "echo x > /dev/fd/$N",
        ],
        &[
            &format!("echo x > /dev/{up}{}", log.strip_prefix("/").unwrap().display()),
            &format!("cp -r {out}/factory/factory ."),
            &format!("cp -r {out}/Factory/Factory ."),
            &format!("cp -r {out}/Factory/* ."),
            "find . -delete -name '*.orig'",
            "X=events.jsonl; find . -name \"$X\" -delete",
            "find . -name \"$X.jsonl\" -delete",
            "exec 3< .; echo x > /dev/fd/3/factory/log/events.jsonl",
        ],
    );
    // Only where `/dev/fd` is a link into `/proc` does this lead to the folder of the command.
    if Path::new("/dev/fd/../cwd").is_dir() {
        check(&fx, &[], &["echo x > /dev/fd/../cwd/factory/log/events.jsonl"]);
    }
}

/// On a disk that folds case `.bf/DRAFTS` is the open folder itself, and on another disk it is a closed name. The disk decides, not
/// the system. A link of that name gives the first answer on every disk.
#[test]
fn an_open_folder_in_other_letters_is_open_only_where_it_is_that_folder() {
    let fx = project();
    let names = [("drafts", "DRAFTS"), ("work", "Work")];
    let at = |name: &str| fx.root.join(".bf").join(name);
    for (own, other) in names {
        fs::create_dir_all(at(own)).unwrap();
        let cmd = format!("echo x > .bf/{other}/a.md");
        if !is_same_folder(&at(own), &at(other)) {
            check(&fx, &[], &[&cmd]);
            std::os::unix::fs::symlink(own, at(other)).unwrap();
        }
        assert!(is_same_folder(&at(own), &at(other)));
        check(&fx, &[&cmd], &[]);
    }
}

fn is_same_folder(one: &Path, other: &Path) -> bool {
    fs::canonicalize(other).is_ok_and(|other| other == fs::canonicalize(one).unwrap())
}

/// A refusal of an exclude or of a filter names it, and the form that it tells to type is let through.
#[test]
fn a_refused_exclude_names_the_form_that_works() {
    let fx = project();
    let base = fx.state_base.display().to_string();
    let (above, last) = base.rsplit_once('/').unwrap();
    for (wrong, form) in [
        (format!("tar czf /tmp/a.tgz -C {above} --exclude=./{last} ."), format!("--exclude={last}")),
        (format!("tar czf /tmp/a.tgz --exclude='*/{last}' {above}"), format!("--exclude={last}")),
        (format!("rsync -a --exclude='/{last}' {above}/ /tmp/z"), format!("--exclude={last}")),
        (format!("rsync -a --exclude='{last}/***' {above}/ /tmp/z"), format!("--exclude={last}")),
        (format!("grep -rn --exclude={last} x {above}"), format!("--exclude-dir={last}")),
    ] {
        let why = no(&fx, &wrong).unwrap_or_else(|| panic!("should be refused: {wrong}"));
        assert!(why.contains(&format!("`{form}`")), "{why}");
    }
    check(
        &fx,
        &[
            &format!("tar czf /tmp/a.tgz -C {above} --exclude={last} ."),
            &format!("rsync -a --exclude={last} {above}/ /tmp/z"),
        ],
        &[],
    );
    for (line, option) in [
        (format!("tar czf /tmp/a.tgz --anchored --exclude={last} {above}"), "--anchored"),
        (format!("rsync -a --exclude-from=f --exclude={last} {above}/ /tmp/z"), "--exclude-from=f"),
    ] {
        let why = no(&fx, &line).unwrap();
        assert!(why.contains(&format!("Drop `{option}`")), "{why}");
    }
    let why = no(&fx, "grep -rn --exclude=x y /").unwrap();
    assert!(why.contains(&format!("`--exclude-dir={last}`")), "{why}");
    let why = no(&fx, &format!("find {above} -name \"$X.json\" -exec cat {{}} +")).unwrap();
    assert!(why.contains("$X.json") && why.contains("Write the value"), "{why}");
}
