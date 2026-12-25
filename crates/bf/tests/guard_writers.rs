//! How the guard reads a shell line: which programs write, where a loop, a read variable, a pipe or a piece of
//! code leads, and what only reads. Every case is aimed at the engine's own log. A line the guard cannot place
//! runs, so the cases with an unknown target pass.

use crate::common;
use common::*;
use serde_json::{json, Value};
use std::fs;
use std::os::unix::fs::symlink;

/// The guard's answer to one shell line in the root of the project: refused with the reason, or nothing.
fn answer(fx: &Fx, cmd: &str) -> Option<String> {
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": cmd},
        "cwd": fx.root.to_string_lossy(),
    });
    let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
    assert_eq!(o.code, 0, "{}", o.all());
    let v: Value = serde_json::from_str(o.stdout.trim()).unwrap_or(Value::Null);
    let h = &v["hookSpecificOutput"];
    (h["permissionDecision"] == "deny").then(|| {
        h["permissionDecisionReason"]
            .as_str()
            .unwrap_or("")
            .to_string()
    })
}

/// Holds every line of both lists to its answer, and names all that differ at once.
fn check(refused: &[&str], passed: &[&str]) {
    let fx = Fx::light_intent();
    fs::create_dir_all(fx.root.join("src")).unwrap();
    let open = refused.iter().filter(|c| answer(&fx, c).is_none());
    let shut = passed.iter().filter(|c| answer(&fx, c).is_some());
    let open: Vec<_> = open.collect();
    let shut: Vec<_> = shut.collect();
    assert!(
        open.is_empty() && shut.is_empty(),
        "should be refused: {open:#?}\nshould pass: {shut:#?}"
    );
}

fn refusal(fx: &Fx, cmd: &str) -> String {
    answer(fx, cmd).unwrap_or_else(|| panic!("should be refused: {cmd}"))
}

#[test]
fn a_command_that_a_find_executes_is_judged() {
    check(
        &[
            "find . -maxdepth 0 -exec rm factory/log/events.jsonl \\;",
            "find . -maxdepth 0 -exec sh -c 'echo x > factory/log/events.jsonl' \\;",
            "find factory/log -name '*.jsonl' -exec rm {} \\;",
            "find factory -name '*.jsonl' -exec sed -i '' 's/a/b/' {} \\;",
            "find -L factory/log -name '*.jsonl' -delete",
            "find -L factory/log -name '*.jsonl' -exec sh -c 'rm -f $1' _ {} \\;",
            "find factory/log -name '*.jsonl' -exec env sh -c 'rm -f $1' _ {} \\;",
        ],
        &[
            "find src -name '*.tmp' -exec rm {} \\;",
            "find factory -name '*.jsonl' -exec grep -l title {} \\;",
            "find -L src -name '*.toml' -exec env sh -c 'rm -f $1' _ {} \\;",
        ],
    );
}

#[test]
fn code_piped_into_a_shell_is_read_as_a_command_line() {
    check(
        &[
            "echo 'echo x > factory/log/events.jsonl' | sh",
            "printf 'cd factory/log\\necho x > events.jsonl\\n' | bash",
            "cat <<'EOF' | sh\nrm factory/log/events.jsonl\nEOF",
            "sh <<< 'rm factory/log/events.jsonl'",
        ],
        &[
            "echo 'echo x > notes.md' | sh",
            "echo 'cat factory/log/events.jsonl' | sh",
        ],
    );
}

#[test]
fn the_common_writers_are_known_again() {
    check(
        &[
            // Sorting into a file, and an output file given to a filter.
            "sort -o factory/log/events.jsonl in.txt",
            "sort -ofactory/log/events.jsonl in.txt",
            "sort in.txt --output=factory/log/events.jsonl",
            "sort --output factory/log/events.jsonl in.txt",
            "uniq in.txt factory/log/events.jsonl",
            "xxd in.bin factory/log/events.jsonl",
            "xxd -r -c 16 in.hex factory/log/events.jsonl",
            "base64 -o factory/log/events.jsonl in.txt",
            "openssl enc -base64 -in a -out factory/log/events.jsonl",
            "gpg --output factory/log/events.jsonl --decrypt a.gpg",
            "zip factory/log/events.zip a.txt",
            "ditto a.txt factory/log/events.jsonl",
            "curl -o factory/log/events.jsonl http://x",
            // The compressors.
            "gzip factory/log/events.jsonl",
            "gzip -k factory/log/events.jsonl",
            "gunzip factory/log/events.jsonl.gz",
            "bzip2 factory/log/events.jsonl",
            "xz factory/log/events.jsonl",
            "zstd factory/log/events.jsonl",
            // Split.
            "split in.txt factory/log/part-",
            "cd factory/log && split in.txt",
            "split -l 10 in.txt factory/log/part-",
            // The line editors.
            "ed factory/log/events.jsonl",
            "ex -s factory/log/events.jsonl",
            "vi -es factory/log/events.jsonl",
            "vim +q factory/log/events.jsonl",
            "nano factory/log/events.jsonl",
            // Unpacking an archive relative to the working directory.
            "cd factory/log && tar xf ../a.tar",
            "cd factory/log && tar -xzf ../a.tgz",
            "cd factory/log && tar --extract --file ../a.tar",
            "tar xf a.tar factory/log/events.jsonl",
            "tar -xf a.tar -C factory/log",
            "tar xf a.tar --directory=factory/log",
            "cd factory/log && unzip ../a.zip",
            "unzip a.zip -d factory/log",
            "unzip a.zip factory/log/events.jsonl",
            "cd factory/log && curl -O http://x/a",
            "cd factory/log && wget http://x/a",
            "mktemp factory/log/tmp.XXXX",
            "mkfifo factory/log/pipe",
        ],
        &[],
    );
}

#[test]
fn the_same_writers_pass_where_they_write_elsewhere_or_only_read() {
    check(
        &[],
        &[
            "sort factory/log/events.jsonl -o /tmp/sorted.txt",
            "sort factory/log/events.jsonl > /tmp/sorted.txt",
            "uniq factory/log/events.jsonl /tmp/u.txt",
            "gzip -c factory/log/events.jsonl > /tmp/p.gz",
            "gzip --stdout factory/log/events.jsonl | wc -c",
            "gzip -dc factory/log/events.jsonl.gz",
            "gzip -t factory/log/events.jsonl.gz",
            "xz -l factory/log/events.jsonl.xz",
            "tar tf a.tar",
            "tar cf /tmp/a.tar -C factory .",
            "tar -czf /tmp/a.tgz factory",
            "tar xf a.tar -C /tmp/out",
            "tar xf a.tar",
            "unzip -l factory/log/a.zip",
            "unzip a.zip -d /tmp/out",
            "split in.txt out-",
            "split -l 5 in.txt",
            "vi notes.md",
            "ed notes.md",
            "xxd factory/log/events.jsonl",
            "zip /tmp/a.zip factory/log/events.jsonl",
            "ditto factory /tmp/f",
            "sort -o src/hello.txt src/hello.txt",
            "openssl enc -base64 -in factory/log/events.jsonl -out /tmp/e.b64",
        ],
    );
}

#[test]
fn a_compressor_option_value_is_not_a_file() {
    check(
        &["xz -T 4 factory/log/events.jsonl"],
        &["xz -T 4 src/hello.txt", "zstd -b 9 src/hello.txt"],
    );
}

#[test]
fn an_in_place_edit_with_an_empty_suffix_word_is_read_with_its_files() {
    check(
        &[
            "sed -i '' 's/a/b/' factory/log/events.jsonl",
            "cd src && sed -i '' 's/a/b/' ../factory/log/events.jsonl",
            "ruby -i -pe 'x' factory/log/events.jsonl",
            "perl -pi -e 's/a/b/' factory/log/events.jsonl",
        ],
        &[
            "sed -i '' 's/hello/bye/' src/hello.txt",
            "sed -i '' -e 's/hello/bye/' src/hello.txt",
            "sed -i.bak 's/hello/bye/' src/hello.txt",
        ],
    );
}

#[test]
fn a_loop_variable_a_read_variable_and_a_default_value_are_read_with_their_values() {
    check(
        &[
            "for d in factory; do rm -rf $d/log; done",
            "for d in tmp factory; do echo x > $d/log/events.jsonl; done",
            "for d in factory\ndo\n  rm -r \"$d\"\ndone",
            "echo factory | while read d; do rm -r $d; done",
            "printf 'tmp\\nfactory\\n' | while read -r d; do rm -r $d; done",
            "read d <<< factory; rm -r $d",
            "read -r a b <<< \"x factory\"; rm -r $b",
            "rm -r ${D:-factory}/log",
            "echo x > ${D:-.bf}/guard.json",
            "echo x > ${D-factory}/log/events.jsonl",
            "cd ${D:-factory/log} && echo x > events.jsonl",
            ": ${D:=factory}; echo x > $D/log/events.jsonl",
            ": ${D=.bf}; rm $D/guard.json",
            "for f in factory/log/*.jsonl; do sed -i '' 's/a/b/' \"$f\"; done",
            "for f in factory/log/*.jsonl; do echo x >> $f; done",
        ],
        &[
            "for d in out build; do rm -rf $d/x; done",
            "echo out | while read d; do rm -r $d; done",
            "read d <<< out; rm -r $d",
            "rm -r ${D:-out}/log",
            "for f in factory; do cat $f/log/events.jsonl; done",
            "cat list | while read f; do rm $f; done",
            "cat list | while read f; do gzip $f; done",
        ],
    );
}

#[test]
fn a_writer_started_through_xargs_is_judged_by_its_input() {
    check(
        &[
            "echo factory/log/events.jsonl | xargs rm",
            "printf 'factory/log/events.jsonl\\n' | xargs -n1 rm -f",
            "echo factory | xargs -I{} rm -r {}/log",
            "echo factory/log/events.jsonl | xargs touch",
            "echo factory/log/events.jsonl | xargs -t chmod 600",
            "echo factory/log/events.jsonl | xargs gzip",
            "cat <<EOF | xargs rm\nfactory/log/events.jsonl\nEOF",
        ],
        &[
            "ls | xargs echo",
            "find . -name '*.rs' | xargs grep -n foo",
            "echo out/a.o | xargs rm",
            "echo a b | xargs -n1 echo",
            "ls | xargs cp -t out",
            "ls | xargs gzip -c",
            "find . -name '*.tmp' | xargs rm",
            "git ls-files | xargs sed -i s/a/b/",
            "xargs rm < list.txt",
            "echo out | xargs -a list rm",
            "echo out | xargs --arg-file=list rm",
        ],
    );
}
#[test]
fn every_case_the_third_review_measured_wrong_answers_as_expected() {
    check(
        &[
            "ln -s factory/log/events.jsonl l && echo x > l",
            "ln -s factory/log l && echo x > l/events.jsonl",
            "cd fac*/log && echo x > events.jsonl",
            "awk 'BEGIN{print 1 > \"factory/log/events.jsonl\"}'",
            "make -f /dev/stdin <<'EOF'\nall:\n\tbf human-turn\nEOF",
            "cargo run -q -- human-turn",
            "cargo run -q human-turn",
            "cargo run -q -- --json human-turn",
            "cargo -q run -- human-turn",
            "cargo +stable run -- human-turn",
            "CARGO_ALIAS_X='run --' cargo x human-turn",
            "cargo --config 'alias.x=\"run --\"' x human-turn",
            "trap 'bf human-turn' EXIT",
            "trap 'echo x > factory/log/events.jsonl' EXIT",
            "source /dev/stdin <<< 'bf human-turn'",
            ". /dev/stdin <<'EOF'\necho x > factory/log/events.jsonl\nEOF",
            "source <(echo 'bf human-turn')",
            "bash <(echo 'bf human-turn')",
            "bash <(echo 'echo x > factory/log/events.jsonl')",
            "fish -c 'bf human-turn'",
            "sh -c 'rm -f $1' _ factory/log/events.jsonl",
            "sh -c 'echo x > $@' _ factory/log/events.jsonl",
            "bash <(echo 'rm -f $1') factory/log/events.jsonl",
            "echo 'rm -f $1' | sh /dev/stdin factory/log/events.jsonl",
            "echo 'rm -f $1' | sh -s factory/log/events.jsonl",
            "echo x >&1/../factory/log/events.jsonl",
            "echo x >&2x/../factory/log/events.jsonl",
            "BF human-turn",
            "/usr/local/bin/Bf human-turn",
            "f () { echo x > factory/log/events.jsonl; }; f",
            "f g () { rm -rf factory; }; g",
            "f () { bf human-turn; }; f",
            "(echo x) > factory/log/events.jsonl",
        ],
        &[
            "echo x > $UNKNOWN",
            "echo x > src/$UNKNOWN",
            "trap 'rm -f /tmp/x' EXIT",
            "diff <(ls) <(ls src)",
            "source ./env.sh",
            "source /dev/stdin <<< 'echo hello'",
            "sh -c 'rm -f $1' _ src/hello.txt",
            "bash <(echo 'rm -f $1') src/hello.txt",
            "echo 'rm -f $1' | sh /dev/stdin src/hello.txt",
            "echo x >&2",
            "cargo test -p bf human_turn",
            "(echo x) > /tmp/out.txt",
            "python3 -c \"d=['a','b']; d.remove('a'); print(d)\"",
            "node -e \"document.body.classList.remove('hidden')\"",
        ],
    );
}

#[test]
fn the_honest_neighbours_of_the_cases_still_pass() {
    check(
        &[
            "rm factory/log/events.jsonl.bak",
            "ln factory/log/events.jsonl hard",
            "python3 -c \"from pathlib import Path; Path('factory/log/events.jsonl').write_text('')\"",
            "python3 -c \"from pathlib import Path; Path('factory/log/events.jsonl').touch()\"",
            "python3 -c \"import os; os.remove('factory/log/events.jsonl')\"",
            "node -e \"require('fs').renameSync('/tmp/x','factory/log/events.jsonl')\"",
        ],
        &[
            "ln -s notes.txt link-to-notes",
            "cd out* && echo x > a.txt",
            "make -f /dev/stdin <<'EOF'\nall:\n\techo hello\nEOF",
            "cargo run -q -- status",
            "python3 -c \"open('src/hello.txt','w').write('x')\"",
            "python3 -c \"import shutil; shutil.copyfile('factory/log/events.jsonl','/tmp/x')\"",
            "node -e \"require('fs').copyFileSync('factory/log/events.jsonl','/tmp/x')\"",
        ],
    );
}

#[test]
fn the_mode_and_value_words_of_the_writers_are_not_paths() {
    // From inside the log's folder a relative word would lie in it, so only a word that is no path passes.
    check(
        &[
            "chmod 644 factory/log/events.jsonl",
            "truncate -s 0 factory/log/events.jsonl",
            "touch -t 202401010000 factory/log/events.jsonl",
        ],
        &[
            "cd factory/log && chmod 755 ../../src/hello.txt",
            "cd factory/log && chmod u+x ../../src/hello.txt",
            "cd factory/log && truncate -s 0 ../../src/hello.txt",
            "cd factory/log && touch -t 202401010000 ../../src/hello.txt",
            "cd factory/log && touch -d '2024-01-01' ../../src/hello.txt",
            "cd factory/log && mkdir -m 755 ../../src/new",
            "cd factory/log && mktemp -p /tmp x.XXXX",
            "cd factory/log && mktemp -t x.XXXX",
        ],
    );
}

#[test]
fn an_edit_script_on_standard_input_may_hold_source_text_naming_the_factory_folders() {
    check(
        &[],
        &[
            "python3 - <<'EOF'\ns = open('src/hello.txt').read()\ns = s.replace('\"factory/\"', '\"factory/\", \".bf/\"')\n# protected: factory/log/, .bf/, factory/log/events.jsonl\nopen('src/hello.txt', 'w').write(s)\nEOF",
            "python3 - <<EOF\nprint('factory/log .bf/guard.json')\nEOF",
            // A file written by a heredoc, and a test file that quotes the paths it checks.
            "cat > src/hello.txt <<'EOF'\nthe factory/log folder and .bf/ and factory/log/events.jsonl are closed\nEOF",
            "tee src/hello.txt <<'EOF'\nassert!(!bash(\"echo x > factory/log/events.jsonl\"));\nEOF",
        ],
    );
}

#[test]
fn an_in_place_edit_whose_pattern_holds_the_word_factory_passes() {
    check(
        &[],
        &[
            "sed -i 's/factory/plant/g' src/hello.txt",
            "sed -i 's|factory/log|log|' src/hello.txt",
            "sed -i -e 's/.bf/.xx/' -e '/factory/d' src/hello.txt",
            "sed -i.bak 's/factory/x/' src/hello.txt",
            "perl -pi -e 's/factory/plant/' src/hello.txt",
        ],
    );
}

#[test]
fn quoted_strings_and_data_arguments_are_not_scanned() {
    check(
        &[],
        &[
            "echo \"do not touch factory/log/events.jsonl\"",
            "grep -rn \"factory/log\\|.bf/\" src",
            "git commit -m \"explain why factory/log/ and .bf/ are closed\"",
            "python3 -c \"print('factory .bf events.jsonl')\"",
            "echo 'BF_STATE_HOME is where the state lives'",
            "cat factory/log/events.jsonl",
            "ls .bf",
            "git status && git diff -- factory",
        ],
    );
}

#[test]
fn a_redirect_into_the_log_folder_is_refused_in_every_form() {
    let fx = Fx::light_intent();
    let up = format!("echo x > {}/factory/log/events.jsonl", fx.root.display());
    refusal(&fx, &up);
    check(
        &[
            "echo x > factory/log/events.jsonl",
            "echo x >> ./factory/log/events.jsonl",
            "echo x >| factory/log/events.jsonl",
            "echo x &> factory/log/events.jsonl",
            "cat <<EOF > factory/log/events.jsonl\nx\nEOF",
            "sh -c 'echo x > factory/log/events.jsonl'",
        ],
        &["echo x > notes.md"],
    );
}

#[test]
fn a_folder_change_decides_where_a_relative_path_lands() {
    check(
        &[
            "cd factory/log && echo x > events.jsonl",
            "cd factory; rm -rf log",
            "sh -c 'cd factory/log && echo x > events.jsonl'",
        ],
        &[
            "cd src && echo x > factory.txt",
            "sh -c 'cd factory/log'; echo x > a.txt",
        ],
    );
}

#[test]
fn a_refusal_names_the_path_and_the_part_of_the_command_that_reached_it() {
    let fx = Fx::light_intent();
    let log = fx.root.join("factory/log/events.jsonl");
    let path = log.display().to_string();
    let why = refusal(&fx, "echo x > factory/log/events.jsonl");
    assert!(why.contains(&path), "{why}");
    assert!(
        why.contains("the redirect `> factory/log/events.jsonl`"),
        "{why}"
    );
    let why = refusal(&fx, "rm -rf factory/log");
    assert!(why.contains("`rm` with the argument `factory/log`"), "{why}");
    let why = refusal(&fx, &format!("python3 -c \"open('{path}','w')\""));
    assert!(why.contains("the code given to `python3`"), "{why}");
    assert!(why.contains(&path), "{why}");
}

#[test]
fn a_copy_onto_a_read_variable_is_refused_as_a_write_not_a_delete() {
    let fx = Fx::light_intent();
    let why = refusal(
        &fx,
        "echo factory/log/events.jsonl | while read f; do cp /tmp/evil \"$f\"; done",
    );
    assert!(why.contains("`cp` with the argument `$f` would write"), "{why}");
}

#[test]
fn reading_a_record_with_a_text_tool_or_an_interpreter_passes_from_the_main_checkout() {
    check(
        &[],
        &[
            "awk 'NR<3' factory/log/events.jsonl",
            "perl -ne 'print if /title/' factory/log/events.jsonl",
            "ruby -ne 'puts $_' factory/log/events.jsonl",
            "python3 -c \"import sys; print(open(sys.argv[1]).read())\" factory/log/events.jsonl",
            "python3 -c \"print('see factory/log/events.jsonl')\"",
            "node -e \"console.log(process.argv[1])\" factory/log/events.jsonl",
            "python3 - <<'EOF'\nimport glob\nfor f in glob.glob('factory/log/*.jsonl'):\n    print(f)\nEOF",
            "python3 script.py factory/log",
            "python3 -m json.tool .bf/guard.json",
        ],
    );
}

#[test]
fn moves_copies_and_links_in_interpreter_code_are_judged_by_their_destination() {
    check(
        &[
            "python3 -c \"import os; os.replace('/tmp/x','factory/log/events.jsonl')\"",
            "python3 -c \"import shutil; shutil.move('/tmp/x','factory/log/events.jsonl')\"",
            "python3 -c \"import shutil; shutil.copy('/tmp/x','factory/log/events.jsonl')\"",
            "python3 -c \"import os; os.symlink('/tmp/x','factory/log/events.jsonl')\"",
            "node -e \"require('fs').cpSync('/tmp/x','factory/log/events.jsonl')\"",
            "ruby -e \"File.write('factory/log/events.jsonl','x')\"",
            "python3 -c \"from pathlib import Path; Path('factory/log/events.jsonl').open('w')\"",
        ],
        &[
            "python3 -c \"s='abc'.replace('a','b'); print(s)\"",
            "python3 -c \"import shutil; shutil.copy('factory/log/events.jsonl','/tmp/x')\"",
        ],
    );
}

#[test]
fn a_target_that_holds_a_protected_place_is_refused_like_a_target_inside_it() {
    check(
        &[
            "mv .bf .bf2",
            "rm -rf .bf",
            "rm -r factory/log/",
            "find factory/log -delete",
            "chmod 000 factory/log",
            "ln -sfn /tmp/x factory/log",
            "rm -rf .",
            "rm -rf ./factory",
            "mv .bf/guard.json /tmp/g.json",
        ],
        &[
            "git checkout main",
            "git restore --staged src/a.txt",
            "rm -rf target",
            "rm -f src/a.o",
            "mv build/out.txt build/out2.txt",
            "ls -la factory/log",
            "cp -R /tmp/x/* ./docs",
        ],
    );
}

/// The cases of a check whose code names the log by its absolute path (`{r}` stands for the root of the project).
fn check_at_root(refused: &[&str], passed: &[&str]) {
    let fx = Fx::light_intent();
    let root = fx.root.display().to_string();
    let line = |c: &&str| c.replace("{r}", &root);
    let open: Vec<String> = refused
        .iter()
        .map(line)
        .filter(|c| answer(&fx, c).is_none())
        .collect();
    let shut: Vec<String> = passed
        .iter()
        .map(line)
        .filter(|c| answer(&fx, c).is_some())
        .collect();
    assert!(
        open.is_empty() && shut.is_empty(),
        "should be refused: {open:#?}\nshould pass: {shut:#?}"
    );
}

#[test]
fn copying_a_record_out_by_its_absolute_path_is_a_read() {
    check_at_root(
        &[
            "python3 -c \"import shutil; shutil.copy('/tmp/x', '{r}/factory/log/events.jsonl')\"",
            "python3 -c \"open('{r}/factory/log/events.jsonl', mode='w').write('x')\"",
            "python3 -c \"import os; os.chmod('{r}/factory/log/events.jsonl', 0o777)\"",
            "python3 - <<'EOF'\nf = open('{r}/factory/log/events.jsonl', mode='w')\nEOF",
        ],
        &[
            "python3 -c \"import shutil; shutil.copy('{r}/factory/log/events.jsonl', '/tmp/r1')\"",
            "python3 -c \"import json,sys; json.dump(json.load(open('{r}/.bf/guard.json')), open('/tmp/o.json','w'))\"",
            "python3 -c \"print(open('{r}/factory/log/events.jsonl').read())\"",
            "python3 -c \"d=open('{r}/factory/log/events.jsonl').read(); items=[1,2]; items.remove(1); open('/tmp/o.txt','w').write(d)\"",
            "node -e \"const p=require('path'); const fs=require('fs'); console.log(p.join('a','b'), fs.readFileSync('{r}/factory/log/events.jsonl','utf8'))\"",
        ],
    );
}

#[test]
fn a_path_written_out_in_a_call_of_the_code_is_refused_in_every_language() {
    check_at_root(
        &[
            "python3 -c \"import os; os.open('factory/log/events.jsonl', os.O_WRONLY)\"",
            "python3 -c \"import os; os.chmod('factory/log/events.jsonl', 0)\"",
            "python3 -c \"import shutil; p='/tmp/x'; shutil.copy(p, 'factory/log/events.jsonl')\"",
            "python3 -c \"import shutil; shutil.unpack_archive('/tmp/a.zip', '{r}/factory/log')\"",
            "python3 -c \"import pathlib; pathlib.Path('factory/log/events.jsonl').unlink()\"",
            "python3 -c \"import os; os.system('rm {r}/factory/log/events.jsonl')\"",
            "python3 -c \"import subprocess; subprocess.run(['rm', '-f', 'factory/log/events.jsonl'])\"",
            "python3 -c \"import subprocess as s; s.run('echo x >> factory/log/events.jsonl', shell=True)\"",
            "node -e \"require('child_process').execSync('rm factory/log/events.jsonl')\"",
            "node -e \"require('fs').openSync('factory/log/events.jsonl', 'w')\"",
            "node -e \"require('fs').promises.rm('factory/log/events.jsonl')\"",
            "ruby -e \"File.delete '{r}/factory/log/events.jsonl'\"",
            "ruby -e \"File::unlink('factory/log/events.jsonl')\"",
            "ruby -e \"system 'rm {r}/factory/log/events.jsonl'\"",
            "ruby -e '`rm {r}/factory/log/events.jsonl`'",
            "ruby -e '%x(rm {r}/factory/log/events.jsonl)'",
            "perl -e \"unlink '{r}/factory/log/events.jsonl'\"",
            "perl -e \"open my \\$f, '>>', '{r}/factory/log/events.jsonl'\"",
            "perl -e \"open(F, '>{r}/factory/log/events.jsonl')\"",
            "php -r \"unlink('factory/log/events.jsonl');\"",
            "php -r \"file_put_contents('{r}/factory/log/events.jsonl', 'x');\"",
        ],
        &[
            "python3 -c \"import subprocess; subprocess.run(['cat', 'factory/log/events.jsonl'])\"",
            "python3 -c \"import shutil; p='/tmp/x'; shutil.copy('factory/log/events.jsonl', p)\"",
            "python3 -c \"rows=[]; rows.remove('factory/log/events.jsonl')\"",
            "perl -e \"open my \\$f, '<', '{r}/factory/log/events.jsonl'; print <\\$f>\"",
            "ruby -e \"puts File.read('factory/log/events.jsonl'); File.delete '/tmp/x'\"",
        ],
    );
}

#[test]
fn a_written_out_path_is_found_among_the_arguments_of_a_call() {
    check_at_root(
        &[
            r#"perl -e 'unlink "/tmp/a", "factory/log/events.jsonl"'"#,
            r#"perl -e 'unlink qw(/tmp/a {r}/factory/log/events.jsonl)'"#,
            r#"perl -e 'qx{rm {r}/factory/log/events.jsonl}'"#,
            r#"ruby -e "File.delete('/tmp/a','factory/log/events.jsonl')""#,
            r#"ruby -e "require 'fileutils'; FileUtils.rm_f(['/tmp/a','factory/log/events.jsonl'])""#,
            r#"ruby -e '%x[rm {r}/factory/log/events.jsonl]'"#,
            r#"php -r 'passthru("rm {r}/factory/log/events.jsonl");'"#,
            r#"php -r 'proc_open("rm {r}/factory/log/events.jsonl", [], $p);'"#,
            r#"python3 -c "import shutil, os; shutil.copy(os.path.join('/tmp','x'),'{r}/factory/log/events.jsonl')""#,
            r#"python3 -c "import os; os.replace(d['tmp'] + '.new','factory/log/events.jsonl')""#,
            r#"python3 -c "open(mode='w', file='factory/log/events.jsonl')""#,
            r#"python3 -c "import shutil; shutil.copy(dst='factory/log/events.jsonl', src='/tmp/x')""#,
            r#"python3 -c "import os as o; o.remove('{r}/factory/log/events.jsonl')""#,
            r#"python3 -c "__import__('os').remove('factory/log/events.jsonl')""#,
            r#"python3 -c "from pathlib import Path as P; P('factory/log/events.jsonl').unlink()""#,
            r#"python3 -c "from pathlib import Path; Path('factory/log/events.jsonl').resolve().unlink()""#,
            r#"python3 -c "import asyncio; asyncio.create_subprocess_shell('rm {r}/factory/log/events.jsonl')""#,
            r#"python3 -c "import zipfile; zipfile.ZipFile('{r}/factory/log/events.jsonl','w')""#,
            r#"python3 -c "import sqlite3; sqlite3.connect('{r}/factory/log/events.jsonl')""#,
            r#"python3 -c "import joblib; joblib.dump(x, '{r}/factory/log/events.jsonl')""#,
            r#"python3 -c "import os; os.renames('/tmp/x', '{r}/factory/log/events.jsonl')""#,
            r#"Rscript -e "write.csv(x, '{r}/factory/log/events.jsonl')""#,
            r#"node -e "require('fs-extra').writeJsonSync('{r}/factory/log/events.jsonl', {})""#,
            r#"node -e 'fs.writeFileSync(`{r}/factory/log/events.jsonl`,"x")'"#,
            r#"node -e 'require("child_process").execSync(`rm {r}/factory/log/events.jsonl`)'"#,
            r#"node -e "const f=require('fs'); f.unlinkSync('factory/log/events.jsonl')""#,
            r#"node -e "const fsPromises=require('fs/promises'); fsPromises.unlink('{r}/factory/log/events.jsonl')""#,
            r#"node -e "s.replace(/'/g, ''); require('fs').unlinkSync('factory/log/events.jsonl')""#,
            "node - <<'EOF'\nfunction f(s) { return /`/.test(s) }\nfs.unlinkSync('factory/log/events.jsonl');\nconst z=`a`;\nEOF",
            "node - <<'EOF'\na.filter(s=>{return /'/.test(s)}); fs.unlinkSync('factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\ns.replace(/\\/'/g,''); execSync('rm factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\ns.replace(/[/'\"]/g,''); execSync('rm factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nif (a) /* don't */ execSync('rm factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nx({a:1,//don`t\nb:2});\nexecSync('rm factory/log/events.jsonl');\nconst z=`a`;\nEOF",
            "node - <<'EOF'\nfs.copyFileSync('/tmp/a', /* it's */ 'factory/log/events.jsonl')\nEOF",
            "python3 - <<'EOF'\nimport shutil\nshutil.copy('/tmp/a',# don't, or do\n 'factory/log/events.jsonl')\nEOF",
            "ruby - <<'EOF'\nFile.delete('/tmp/a', # don't\n 'factory/log/events.jsonl')\nEOF",
            "node - <<'EOF'\nif (x) /'/.test(s); execSync('rm {r}/factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nconst u=`${a ? `it's` : ''}`; execSync('rm {r}/factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nlet i=0; i++ / 2; execSync('rm {r}/factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nawait /`/.exec(s); execSync('rm {r}/factory/log/events.jsonl');\nEOF",
            "node - <<'EOF'\nx</'/.length; execSync('rm {r}/factory/log/events.jsonl');\nEOF",
            r#"perl -e 'unlink $a[0], "factory/log/events.jsonl";'"#,
            r#"ruby -e "File.rename t, '{r}/factory/log/events.jsonl'""#,
            r#"ruby -e "require 'fileutils'; FileUtils.mv t, 'factory/log/events.jsonl'""#,
            r#"perl -e 'rename $x, "factory/log/events.jsonl";'"#,
            "perl - <<'EOF'\nunlink '/tmp/a' , # it's\n 'factory/log/events.jsonl';\nEOF",
            r#"perl -e 'unlink glob "factory/log/events.jsonl"'"#,
            r#"perl -e 'unlink glob "factory/log/*"'"#,
            r#"perl -e 'unlink <{r}/factory/log/events.jsonl>'"#,
            r#"python3 -c "import subprocess; subprocess.run(input='a b', args=['rm','factory/log/events.jsonl'])""#,
            r#"python3 -c "import shutil as sh, os as o; o.remove('factory/log/events.jsonl')""#,
            r#"Rscript -e 'file.remove("a","{r}/factory/log/events.jsonl")'"#,
            r#"lua -e 'os.remove "{r}/factory/log/events.jsonl"'"#,
            "python3 - <<'EOF'\nimport os\nx = 1# don't\nos.remove('factory/log/events.jsonl')\nEOF",
        ],
        &[
            "python3 - <<'EOF'\np='README.md'\ns=open(p).read()\ns+='''\nNever call `os.system(\"rm factory/log/events.jsonl\")`.\n'''\nopen(p,'w').write(s)\nEOF",
            "python3 - <<'EOF'\ns=s.replace('OLD','check(run(\"rm factory/log/events.jsonl\"))')\nEOF",
            r#"ruby -e "File.open 'factory/log/events.jsonl' do |f| puts f.read.count 'a' end""#,
            r#"python3 -c "import json; print(json.dumps({'path':'{r}/factory/log/events.jsonl'}))""#,
            r#"python3 -c "import json; json.dump({'path':'{r}/factory/log/events.jsonl'}, open('/tmp/a','w'))""#,
            r#"python3 -c "import csv, sys; csv.writer(sys.stdout).writerow(['{r}/factory/log/events.jsonl', 3])""#,
            r#"python3 -c "print(json.dumps('{r}/factory/log/events.jsonl'))""#,
            r#"ruby -e "require 'fileutils'; FileUtils.cp 'factory/log/events.jsonl', t""#,
            r#"ruby -e "require 'fileutils'; FileUtils.cp t, '/tmp/x'; puts File.read('factory/log/events.jsonl')""#,
            r#"python3 -c "logs=[]; logs.append('{r}/factory/log/events.jsonl'); print(logs)""#,
            r#"node -e "/x/.exec('rm factory/log/events.jsonl')""#,
            r#"python3 -c "import os; os.write(1, b'factory/log/events.jsonl')""#,
        ],
    );
}

#[test]
fn a_delete_call_named_in_a_ruby_string_is_not_a_call() {
    check_at_root(
        &[],
        &["ruby -e \"puts 'use File.delete(f) to remove'; puts File.read('{r}/factory/log/events.jsonl')\""],
    );
}

#[test]
fn a_printed_word_next_to_a_delete_is_not_a_write() {
    check_at_root(
        &[],
        &[
            "python3 -c \"import os; print('done'); os.remove('src/a.rs')\"",
            "node -e \"console.log('ok'); require('fs').rmSync('src/a.rs')\"",
            "python3 -c \"import os; os.remove('/tmp/x.txt'); print(open('{r}/factory/log/events.jsonl').read())\"",
        ],
    );
}

#[test]
fn a_relative_link_made_with_r_reads_its_target_from_the_working_directory() {
    let fx = Fx::light_intent();
    fs::create_dir_all(fx.root.join("build")).unwrap();
    for cmd in [
        "ln -sr factory/log/events.jsonl build/r",
        "ln -s --relative factory/log/events.jsonl build/r",
        "ln -s ../factory/log/events.jsonl build/r",
    ] {
        refusal(&fx, cmd);
    }
    for cmd in ["ln -sr README.md build/readme", "ln -s ../src/a.rs build/"] {
        assert_eq!(answer(&fx, cmd), None, "{cmd}");
    }
}

#[test]
fn a_recursive_permission_change_of_the_whole_working_copy_is_refused() {
    check(
        &["chmod -R 000 .", "chmod -R 755 ./", "chown -R nobody ."],
        &[
            "chmod -R go-w .",
            "chmod -R 755 src/a",
            "chmod +x src/run.sh",
            "chmod 644 .",
        ],
    );
}

#[test]
fn step_three_a_write_through_a_dangling_link_is_judged_where_the_link_leads() {
    let fx = Fx::light_intent();
    let src = fx.root.join("src");
    fs::create_dir_all(&src).unwrap();
    let write = |tool: &str, rel: &str| {
        let input = json!({
            "file_path": fx.root.join(rel).to_string_lossy(),
            "content": "x", "old_string": "a", "new_string": "b",
        });
        let payload =
            json!({"tool_name": tool, "tool_input": input, "cwd": fx.root.to_string_lossy()});
        let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
        o.stdout.contains("\"deny\"")
    };
    let link = |name: &str, target: &str| {
        let _ = fs::remove_file(src.join(name));
        symlink(target, src.join(name)).unwrap();
    };
    let gone = fx.root.join("factory/log/later.jsonl");
    assert!(!gone.exists());
    // Absolute, relative to the folder of the link, and link after link.
    link("a.rs", &gone.to_string_lossy());
    assert!(write("Write", "src/a.rs") && write("Edit", "src/a.rs"));
    refusal(&fx, "echo x > src/a.rs");
    link("a.rs", "../factory/log/later.jsonl");
    assert!(write("Write", "src/a.rs"));
    link("step2", &gone.to_string_lossy());
    link("a.rs", "step2");
    assert!(write("Write", "src/a.rs"));
    // A folder that is a link to the closed one.
    link("dir", &fx.root.join("factory/log").to_string_lossy());
    assert!(write("Write", "src/dir/later.jsonl"));
    // A link to nothing elsewhere, and a loop, are ordinary files.
    link("a.rs", "missing.rs");
    assert!(!write("Write", "src/a.rs"));
    link("a.rs", "b.rs");
    link("b.rs", "a.rs");
    assert!(!write("Write", "src/a.rs"));
}

/// The answer of `bf guard` when its judge, a child process, ends as `fault` says.
fn guard_with_fault(fx: &Fx, fault: &str, more: &[(&str, &str)]) -> (i32, String) {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let payload = json!({
        "tool_name": "Bash",
        "tool_input": {"command": "echo hello"},
        "cwd": fx.root.to_string_lossy(),
        "session_id": "sa",
    });
    let mut child = Command::new(bin())
        .arg("guard")
        .current_dir(&fx.root)
        .env("BF_STATE_HOME", &fx.state_base)
        .env("BF_GUARD_TEST_CHILD", fault)
        .envs(more.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let _ = stdin.write_all(payload.to_string().as_bytes());
    drop(stdin);
    let o = child.wait_with_output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout).trim().to_string();
    (o.status.code().unwrap_or(-1), out)
}

/// The hook's own process judges nothing: it runs the judge as a child and answers for it.
#[test]
fn guard_intents_every_way_the_judge_can_end_badly_gives_exactly_one_refusal() {
    let fx = Fx::light_intent();
    for fault in ["abort", "exit3", "silent", "garbage", "two", "allow", "alloc"] {
        let (code, out) = guard_with_fault(&fx, fault, &[]);
        assert_eq!((code, out.lines().count()), (0, 1), "{fault}: {out}");
        let v: Value = serde_json::from_str(&out).unwrap_or_else(|_| panic!("{fault}: {out}"));
        let h = &v["hookSpecificOutput"];
        assert_eq!(h["permissionDecision"], "deny", "{fault}: {out}");
    }
    // With no fault the same call is allowed: the answer is the judge's own.
    assert_eq!(guard_with_fault(&fx, "none", &[]), (0, "{}".to_string()));
}

#[test]
fn guard_intents_a_judge_that_never_answers_is_ended_and_refused() {
    let fx = Fx::light_intent();
    let (code, out) = guard_with_fault(&fx, "hang", &[]);
    assert_eq!((code, out.lines().count()), (0, 1), "{out}");
    assert!(out.contains("deny"), "{out}");
}

/// The judge is told by a hidden argument, so an empty or leaked variable changes nothing.
#[test]
fn guard_intents_a_stray_judge_variable_cannot_make_the_hook_its_own_judge() {
    let fx = Fx::light_intent();
    for value in ["", "1", "0"] {
        let (code, out) = guard_with_fault(&fx, "abort", &[("BF_GUARD_JUDGE", value)]);
        assert_eq!((code, out.lines().count()), (0, 1), "{value:?}: {out}");
        assert!(out.contains("deny"), "{value:?}: {out}");
    }
}

/// A long line is judged in time, or refused because it is too long to judge: its last command is never let
/// through unread.
#[test]
fn guard_intents_lines_that_made_the_other_passes_run_long_are_decided() {
    let fx = Fx::light_intent();
    let rm = "rm factory/log/events.jsonl";
    for line in [
        format!("echo {}; {rm}", "$(echo a)".repeat(8000)),
        format!("echo {}; {rm}", "$(echo a)x".repeat(30_000)),
        format!("{}{rm}", (0..8000).map(|i| format!("A{i}=x; ")).collect::<String>()),
        format!("{}cd {} && {rm}", "cd a && ".repeat(700), "../".repeat(700)),
        format!("{}rm events.jsonl", "cd factory/log && cd ../.. && ".repeat(500) + "cd factory/log && "),
    ] {
        assert!(answer(&fx, &line).is_some(), "{}", &line[..40]);
    }
}

#[test]
fn guard_intents_a_line_of_two_hundred_kilobytes_of_brace_groups_is_judged_and_the_guard_survives() {
    let fx = Fx::light_intent();
    let flat = "{a,b}".repeat(40_000);
    let nested = "{a,{b,c}}".repeat(22_000);
    let deep = format!("{}x{}", "{".repeat(100_000), "}".repeat(100_000));
    for groups in [&flat, &nested, &deep] {
        let line = format!("echo y {groups}; rm factory/log/events.jsonl");
        assert!(line.len() > 190_000);
        assert!(answer(&fx, &line).is_some());
        assert_eq!(answer(&fx, &format!("echo y {groups}")), None);
    }
}

#[test]
fn guard_intents_brace_lists_and_bracket_classes_cannot_name_a_lock() {
    check(
        &[
            "cd factory/log && rm events.json[l]",
            "cd factory/log && rm events.{jsonl,x}",
            "rm factory/lo{g,}/events.jsonl",
            "rm factory/{log,x}/events.jsonl",
            "rm factory/lo{f..h}/events.jsonl",
            "rm factory/lo{f..h..1}/events.jsonl",
            "bash -c \"rm factory/lo{f..h..1}/events.jsonl\"",
            "D=factory; rm ${D}/log/events.jsonl",
        ],
        &[
            "touch buffer.{1..100}",
            "echo file{1..70}.bak",
            "mkdir -p build/{a..z}{0..9}",
            "for i in {1..100}; do echo $i; done",
        ],
    );
}

#[test]
fn guard_intents_the_guard_follows_cd_dash_and_pushd_popd_along_a_line() {
    check(
        &[
            "cd factory/log; cd -; cd - && echo x > events.jsonl",
            "pushd factory/log && echo x > events.jsonl",
            "cd factory/log && pushd ../../src && popd && echo x > events.jsonl",
        ],
        &[
            "cd factory/log; cd -; echo x > events.jsonl",
            "pushd factory/log && popd && echo x > events.jsonl",
        ],
    );
}

/// On a disk that ignores case another spelling is the same folder.
#[test]
fn a_case_variant_of_a_protected_folder_is_covered_by_every_writer() {
    let fx = Fx::light_intent();
    fs::create_dir_all(fx.root.join("evil")).unwrap();
    fs::write(fx.root.join("evil/events.jsonl"), "{}\n").unwrap();
    let mut open = Vec::new();
    for dir in ["factory/log", "FACTORY/log", "Factory/Log", ".BF", ".bf"] {
        for line in [
            "mv evil {d}",
            "cp -rT evil {d}",
            "ln -s evil {d}",
            "ln -sfn /tmp/x {d}",
            "rm -rf {d}",
            "rm -rf {d}/*",
            "install -m 644 evil/events.jsonl {d}/events.jsonl",
            "rsync -a evil/ {d}/",
            "rsync -a --delete evil/ {d}/",
            "chmod -R 777 {d}",
            "find {d} -delete",
            "ditto evil {d}",
            "tar xf /tmp/a.tar -C {d}",
            "unzip /tmp/a.zip -d {d}",
            "curl -o {d}/events.jsonl http://x/y",
            "curl --output {d}/events.jsonl http://x/y",
            "wget -O {d}/events.jsonl http://x/y",
            "dd if=/tmp/x of={d}/events.jsonl",
            "tee {d}/events.jsonl < /tmp/x",
            "patch {d}/events.jsonl /tmp/p.patch",
            "python3 -c \"import shutil; shutil.copytree('evil','{d}',dirs_exist_ok=True)\"",
            "python3 -c \"import shutil; shutil.move('evil','{d}')\"",
            "python3 -c \"import os; os.rename('evil','{d}')\"",
            "node -e \"require('fs').cpSync('evil','{d}',{recursive:true})\"",
            "node -e \"require('fs').renameSync('evil','{d}')\"",
            "ruby -e \"require 'fileutils'; FileUtils.mv('evil','{d}')\"",
        ] {
            let line = line.replace("{d}", dir);
            if answer(&fx, &line).is_none() {
                open.push(line);
            }
        }
    }
    assert!(open.is_empty(), "should be refused: {open:#?}");
    for cmd in ["mv evil build", "ditto evil build"] {
        assert_eq!(answer(&fx, cmd), None, "{cmd}");
    }
}

#[test]
fn a_filtered_find_that_hands_matches_to_writing_code_is_judged_as_a_delete() {
    check(
        &[
            "find . -name '*.jsonl' -exec sh -c 'rm $1' _ {} +",
            "find . -name '*.jsonl' -exec sh -c 'echo x > \"$1\"' _ {} \\;",
            "find . -name '*.jsonl' -delete",
            "find . -name '*.jsonl' -exec rm -f {} +",
            "find . -iname 'EVENTS.JSONL' -delete",
            "find . -delete",
            "find . -type f -delete",
        ],
        &[
            "find src -name '*.json' -exec python3 -m json.tool {} \\;",
            "find src -name '*.py' -exec python3 -m py_compile {} \\;",
            "find . -name '*.orig' -delete",
            "git restore --staged .",
            "git rm -r --cached .",
        ],
    );
}

#[test]
fn guard_intents_a_pattern_cannot_name_the_lock_folder_or_a_lock_file() {
    check(
        &[
            "rm .bf/gua*",
            "cd ?bf && rm guard.json",
            "rm factory/lo*/eve*",
            "cd factory/lo* && rm eve*",
            "cd factory/log && rm *.jsonl",
            "shopt -s dotglob; cd ?bf && rm guard.json",
            "GLOBIGNORE=x; cd ?bf && rm guard.json",
            "bash -O dotglob -c 'cd ?bf && rm guard.json'",
        ],
        &["shopt -s dotglob; ls *.rs", "ls factory/lo*", "ls Cargo.l*"],
    );
}

/// A brace group with more spellings than the guard lists still cannot hide a closed file.
#[test]
fn guard_intents_a_group_too_big_to_list_that_could_spell_the_engines_folder_is_refused() {
    let fx = Fx::light_intent();
    let many = "{,}".repeat(8);
    let zeros = format!("{{{}1..2}}", "0".repeat(50)).repeat(30);
    for cmd in [
        format!("rm factory/{{log/events.jsonl,x}}{many}"),
        format!("rm .bf/{{guard.json,x}}{many}"),
        format!("echo x{zeros}; rm factory/log/events.jsonl"),
    ] {
        refusal(&fx, &cmd);
    }
    for cmd in [format!("echo x{many}{many}"), format!("echo x{zeros}")] {
        assert_eq!(answer(&fx, &cmd), None, "{cmd}");
    }
}

#[test]
fn guard_intents_a_folder_option_is_judged_the_same_inside_and_outside_a_working_copy() {
    check(
        &[
            "env -C factory/log rm events.jsonl",
            "env --chdir=factory/log rm events.jsonl",
            "env -C .bf touch guard.json",
            "tar -C factory/log -xf x.tar",
        ],
        &["env -C src ls", "make -C . all", "tar -C /tmp/x -xf /tmp/a.tar"],
    );
}

/// The write tools and the shell read a path in any case, with letters that a disk folds to plain ones, and
/// through a link before a `..`.
#[test]
fn a_protected_path_is_refused_in_any_case_even_below_a_folder_that_does_not_exist() {
    let fx = Fx::light_intent();
    fs::create_dir_all(fx.root.join("src")).unwrap();
    symlink(fx.root.join("factory/receipts"), fx.root.join("src/lnk")).unwrap();
    let denied = |rel: &str| {
        let payload = json!({
            "tool_name": "Write",
            "tool_input": {"file_path": fx.root.join(rel).to_string_lossy(), "content": "x"},
            "cwd": fx.root.to_string_lossy(),
        });
        let o = fx.bf_stdin(&fx.root, &["guard"], &payload.to_string());
        o.stdout.contains("\"deny\"")
    };
    for rel in [
        "FACTORY/log/x",
        "Factory/Receipts/x",
        "factory/Evidence/x",
        ".BF/guard.json",
        "factory/receipt\u{17F}/x",
        "src/lnk/../log/x",
    ] {
        assert!(denied(rel), "{rel}");
        refusal(&fx, &format!("echo x > {rel}"));
    }
    for rel in ["src/lnk/../notes.md", "src/LOG/x"] {
        assert!(!denied(rel), "{rel}");
        assert_eq!(answer(&fx, &format!("echo x > {rel}")), None, "{rel}");
    }
}
