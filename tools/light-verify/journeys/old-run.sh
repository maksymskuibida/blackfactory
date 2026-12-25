#!/usr/bin/env bash
# A run made by an engine of the old flow, with a question, two rules and two approved gates, meets the rebuilt
# engine: the detector speaks once, the facts hold what the human said and picked, the check finds every gap that
# is made on purpose, two readers read each promise in two ways, the end of the move waits for the human, and not one
# byte of the old run changes.
# Usage: BF=/path/to/bf LV_OLD_BF=/path/to/old/bf LV_OLD_HARNESS=/path/to/old/harness/claude ./old-run.sh
# Without the two LV_OLD variables it does nothing and says so.
set -u -o pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
if [ -z "${LV_OLD_BF:-}" ] || [ -z "${LV_OLD_HARNESS:-}" ]; then
  echo "not run: name an engine of the old flow in LV_OLD_BF and its harness folder in LV_OLD_HARNESS"
  echo "PASS 0 / FAIL 0 / NOT BUILT 0"
  exit 0
fi
# shellcheck source=lib.sh
. "$HERE/lib.sh"
NEW_BF=$BF
NEW_HARNESS=$HARNESS_DIR
BF=$LV_OLD_BF
HARNESS_DIR=$LV_OLD_HARNESS

journey_begin old-run
make_project
DRAFTS=$WORK/drafts
mkdir -p "$DRAFTS"
WISH="I want a small command line unit converter in Python."
human_says "$WISH"
bfx intent new unitconv --quote "$WISH"
expect_exit 0

# decides WORDS COMMAND...: the human types WORDS, and the old engine's command takes them as its quote.
decides() {
  human_says "$1"
  bfx "${@:2}" --quote "$1"
  expect_exit 0
}
old_put() { # KIND FILE
  bfx record put "$1" --file "$2"
  expect_exit 0
}
old_gate() { # KIND WORDS
  bfx gate open "$1"
  expect_exit 0
  bfx page set "gate-$1-r1" "https://example.invalid/$1"
  decides "$2" gate approve "$1-r1"
}

step "the old engine: a question answered on a page, a rule accepted and one declined"
cat >"$DRAFTS/q.json" <<'J'
{"title": "How many decimals?", "kind": "single", "options": [
  {"key": "A", "text": "Two decimals", "proposed": false, "why": "short"},
  {"key": "B", "text": "Three decimals", "proposed": true, "why": "precise"}]}
J
bfx ask --file "$DRAFTS/q.json" --stage idea
expect_exit 0
human_says "done"
printf '{"choice": "B", "note": "enough for a kitchen scale"}' >"$DRAFTS/a.json"
bfx answer Q-1 --file "$DRAFTS/a.json"
expect_exit 0
printf '{"proposals": [{"text": "Errors go to the error stream.", "touches": "none"}]}' >"$DRAFTS/r1.json"
printf '{"proposals": [{"text": "Every number is a float.", "touches": "none"}]}' >"$DRAFTS/r2.json"
decides "Please write errors where errors belong." rules propose --human --file "$DRAFTS/r1.json"
decides "Maybe use floats everywhere." rules propose --human --file "$DRAFTS/r2.json"
decides "Accept rule P-1." rules accept P-1
decides "No, decline P-2." rules decline P-2

step "the old engine: the idea and the requirements are approved"
decides "I lift the designer for the idea stage." roles lift idea
decides "I lift the designer for the requirements stage." roles lift requirements
bfx checks propose idea-review=off:small requirements-review=off:small --scope default
expect_exit 0
decides "Switch both reviews off." checks set
printf 'title = "A small unit converter"\ntext = "Lengths and masses."\n' >"$DRAFTS/i.toml"
cat >"$DRAFTS/r1.toml" <<'T'
title = "A result has three decimals"
text = "It is rounded half up. A result under 0.001 is written in full. It never uses an exponent."
T
printf 'title = "An unknown unit is refused"\n' >"$DRAFTS/r2.toml"
old_put idea "$DRAFTS/i.toml"
old_put requirement "$DRAFTS/r1.toml"
old_put requirement "$DRAFTS/r2.toml"
old_gate idea "Approved, that is the idea."
old_gate requirements "Yes, these requirements are right."
# A text that somebody wrote by hand into the old rule file: no log knows it.
OLD_RULES=$PROJECT/factory/spaces/default/rules/project.md
printf '\n- Names of units are lower case.\n' >>"$OLD_RULES"
git -C "$PROJECT" add -A
git -C "$PROJECT" commit -q -m "A run of the old flow"

# The old run's own folder: records, log, spool, data.
old_sum() { (cd "$PROJECT/factory/spaces/default/intents/unitconv" && find . -type f -print0 | LC_ALL=C sort -z | xargs -0 cksum); }
BEFORE=$(old_sum)

step "the engine is swapped: the detector speaks once, in the main session only"
BF=$NEW_BF
HARNESS_DIR=$NEW_HARNESS
stop_hook "some-other-session"
expect_no_out 'default/unitconv'
stop_hook "$MAIN_SESSION"
expect_exit 0
expect_out 'default/unitconv'
expect_out 'migrator'
expect_out 'harness check'
BF_STATE_HOME=$STATE BF_INSTALL_BUILD_COMMAND=true BF_INSTALL_BIN=$BF \
  exec_plain "(setup)" "$PROJECT" bash "$HARNESS_DIR/install.sh" "$PROJECT"
expect_exit 0
bfx harness check
expect_exit 0
bfx next
expect_out 'unitconv'

step "the facts: what was approved, what was picked, which rules were accepted and declined"
bfx oldrun facts default/unitconv --json
expect_exit 0
for want in 'A result has three decimals' 'Yes, these requirements are right' 'Three decimals' 'enough for a kitchen scale' \
  'Errors go to the error stream' 'Every number is a float' 'Accept rule P-1' 'No, decline P-2'; do
  expect_out "$want"
done

step "the migration starts in the same chat"
SAID="Yes, migrate it and call the new one converter."
human_says "$SAID"
bfx intent new converter --quote "$SAID"
expect_exit 0
bfx oldrun start default/unitconv --to converter
expect_exit 0
bfx status
expect_out 'intent: converter'
stop_hook "$MAIN_SESSION"
expect_no_out 'migrator'
bfx next
expect_no_out 'neither migrated nor set aside'

NEW_DIR=$PROJECT/factory/spaces/default/intents/converter
R=$NEW_DIR/records
D=$R/design.md
RUN=default/unitconv
mkdir -p "$R"
chk() { bfx oldrun check $RUN --records "$R"; }
bfx oldrun units $RUN
expect_exit 0
pin() { sed -nE "s/^$1 .*pin ([0-9a-f]+):.*/\1/p" "$WORK/units.txt" | head -1; }
cp "$LAST_ALL" "$WORK/units.txt"
PI=$(pin I-1) P1=$(pin R-1) P2=$(pin R-2)
# change SED-EXPRESSION: one edit of the design; no copy may stay in the folder of the records.
change() { sed "$1" "$D" >"$WORK/design.new" && cp "$WORK/design.new" "$D"; }
# good: files that lack nothing.
good() {
cat >"$D" <<R
# Converter

## 1. Promises

- A-1 | promise | A result has three decimals. [R-1 1]
  1. The last decimal is rounded half up. [R-1 2]
  2. A result under 0.001 is written in full. [R-1 3]
  3. No result is written with an exponent. [R-1 4]
  pins: R-1 $P1
- A-2 | promise | An unknown unit is refused. [R-2 1]
  pins: R-2 $P2
  see: A-1

## 2. Background

- B-1 | idea | A small unit converter for lengths and masses. [I-1 all]
  from: I-1
  pins: I-1 $PI

## 3. What was said

- W-1 | answer | Asked how many decimals, they picked three decimals and wrote: enough for a kitchen scale.
  from: Q-1
- W-2 | rule | Accepted: Errors go to the error stream.
  from: P-1
- W-3 | rule | Declined: Every number is a float.
  from: P-2
- W-4 | rule | Written by hand: Names of units are lower case.
  from: $HAND
R
printf '# Ledger\n\n## Left\n\n- L-1 | note | The converter is not built.\n' >"$NEW_DIR/ledger.md"
}

step "the check names what the new files lack"
HAND=by-hand-none
printf '# Converter\n\n## 1. Promises\n\n- A-1 | promise | A result has three decimals. [R-1 1]\n  pins: R-1 %s\n' "$P1" >"$D"
chk
expect_refused
for w in 'R-2' 'I-1' 'Q-1' 'P-1' 'P-2' 'R-1'; do expect_out "$w"; done
HAND=$(grep -oE 'by-hand-[A-Za-z0-9-]+' "$LAST_ALL" | head -1)
expect_that "the text by hand has an id" test -n "$HAND"
good
carry() { bfx rule propose --level space --space default --text "$1" --why "It held in the earlier run." --from-run $RUN --old-id "$2"; }
carry "Errors go to the error stream." P-1
expect_exit 0
RULE_ONE=$(grep -oE 'RP-[0-9]+' "$LAST_ALL" | head -1)
carry "Names of units are lower case." "$HAND"
expect_exit 0
RULE_TWO=$(grep -oE 'RP-[0-9]+' "$LAST_ALL" | head -1)
chk
expect_refused
expect_out_i 'no other gap'
expect_out '3 of 5 lines of the promises that name approved units are the approved words, unchanged'
bfx next
expect_out 'You accepted it in the earlier run default/unitconv, where it was P-1'
expect_out 'no log says that you accepted it'
if grep -qs 'error stream' "$PROJECT/CLAUDE.md" "$PROJECT/factory/spaces/default/rules.md"; then bad "the move put no rule in force"; else ok "the move put no rule in force"; fi

step "every gap made on purpose is refused"
# gap NAME CHANGE PATTERN: the files with one change, a Python expression on their text `t`, are refused and the gap is named.
gap() {
  good
  python3 -I "$MUT" "$D" "$2" || bad "the change could not be made: $1"
  chk
  if [ "$LAST_RC" = 2 ] && ! grep -qi 'no other gap' "$LAST_ALL" && grep -Eq -e "$3" "$LAST_ALL"; then
    ok "gap refused: $1"
  else
    bad "gap: $1 (exit $LAST_RC)"
    show_last
  fi
}
MUT=$WORK/mut.py
printf 'import sys\np,e=sys.argv[1:]; t=open(p).read()\ndef pin(i): return t.split("pins: "+i+" ")[1].split("\\n")[0]\nn=eval(e); assert n!=t\nopen(p,"w").write(n)\n' >"$MUT"
gap "a condition line deleted" 't.replace("  1. The last decimal is rounded half up. [R-1 2]\n","")' 'R-1'
gap "the exponent line deleted" 't.replace("  3. No result is written with an exponent. [R-1 4]\n","")' 'R-1'
gap "a promise deleted" 't.replace("- A-2 | promise | An unknown unit is refused. [R-2 1]\n  pins: R-2 "+pin("R-2")+"\n  see: A-1\n","")' 'R-2'
gap "a rule item deleted" 't.replace("- W-2 | rule | Accepted: Errors go to the error stream.\n  from: P-1\n","")' 'P-1'
gap "a declined rule item deleted" 't.replace("- W-3 | rule | Declined: Every number is a float.\n  from: P-2\n","")' 'P-2'
gap "the answer item deleted" 't.replace("- W-1 | answer | Asked how many decimals, they picked three decimals and wrote: enough for a kitchen scale.\n  from: Q-1\n","")' 'Q-1'
gap "the answer kept as its id" 't.replace("Asked how many decimals, they picked three decimals and wrote: enough for a kitchen scale.","Q-1")' 'Q-1'
gap "a wrong pin" 't.replace("pins: R-2 ","pins: R-2 0")' 'pin'
gap "no pin" 't.replace("  pins: R-2 "+pin("R-2")+"\n","")' 'pin'
gap "a unit that is not there" 't.replace("[R-1 4]","[R-1 4-5]")' 'R-1'
gap "a state part" 't.replace("  see: A-1","  state: built")' 'state'
gap "see names nothing" 't.replace("see: A-1","see: A-9")' 'A-9'
gap "a promise names another in its words" 't.replace("An unknown unit is refused.","An unknown unit is refused as A-1 says.")' 'A-1'
gap "a promise names an old id in its words" 't.replace("An unknown unit is refused.","An unknown unit is refused, as in R-2.")' 'R-2'
gap "a line with no unit" 't.replace("  pins: R-2","  1. It costs nothing.\n  pins: R-2")' 'A-2'
gap "more in a named part" 't.replace("  see: A-1","  more: It also beeps.")' 'more|A-2'
gap "kept and left out at once" 't+"\n## Not carried\n\n- R-1 | partial | It binds nothing. [R-1 4]\n  pins: R-1 "+pin("R-1")+"\n"' 'R-1'
gap "a claim left out whole with no later text" 't.replace("- A-2 | promise | An unknown unit is refused. [R-2 1]\n  pins: R-2 "+pin("R-2")+"\n  see: A-1\n","")+"\n## Not carried\n\n- R-2 | dropped | Nobody needs it. [R-2 all]\n  pins: R-2 "+pin("R-2")+"\n"' 'R-2'
gap "a promise that is only a note" 't.replace("- A-2 | promise","- A-2 | note")' 'R-2'
good

step "two readers in two ways"
bfx oldrun "done" $RUN
expect_refused
bfx gate open early --kind design
expect_refused
bfx oldrun ask $RUN --records "$R"
expect_exit 0
T=$(sed -n 's/^Token: //p' "$LAST_ALL" | head -1)
V=$WORK/v.md

# verdicts blind|seen [only ID..]: the file of a reader that finds nothing wrong, in the way without or with the brackets.
cat >"$WORK/verdicts.py" <<'P'
import sys,json
t=open(sys.argv[1]).read(); d=json.JSONDecoder().raw_decode(t[t.find("{"):])[0]; way=sys.argv[2]
a=sys.argv[3:]; only=a[1:] if a[:1]==["only"] else None
print("# Verdicts\n\n## Items\n")
for i in d["items"]:
    if only is not None and i["id"] not in only: continue
    c=i.get("conditions") or []; named=any(x["units"] for x in c)
    if way=="blind":
        if not i.get("promise"): continue
        if named:
            print("- %s | units | Clear.\n  mark: %s"%(i["id"],i["mark"]))
            for n,x in enumerate(c): print("  line: %d | %s"%(n,"; ".join("%s %s"%(p,q) for p,q in x["units"]) or "none"))
            continue
    print("- %s | pass | Compared.\n  mark: %s"%(i["id"],i["mark"]))
    if i.get("promise"):
        for x in c:
            for p,q in x["units"]: print("  keeps: %s %s | %s"%(p,q,x["words"]))
P
verdicts() { bfx oldrun readback $RUN --records "$R" --json; python3 -I "$WORK/verdicts.py" "$LAST_ALL" "$@" >"$V"; }
rd() { as_agent "$1" "$2" oldrun read $RUN --records "$R" --token "$T" --file "$V"; }
verdicts seen
rd s0 reviewer
expect_refused
verdicts blind
rd m1 migrator
expect_refused
bfx oldrun read $RUN --records "$R" --token "$T" --file "$V"
expect_refused
sed -i.orig 's/line: 2 | R-1 3/line: 2 | none/' "$V"
rd b0 reviewer
expect_exit 0
chk
expect_refused
expect_out '[Ff]ailed'

step "a failed promise is mended, read again, and only it"
change 's/A result under 0.001 is written in full\./A result smaller than 0.001 is written in full./'
verdicts blind
rd b1 reviewer
expect_exit 0
verdicts seen
rd s1 reviewer
expect_exit 0
chk
expect_exit 0
change 's/An unknown unit is refused\./A unit that is not known is refused./'
chk
expect_refused
expect_out 'Unread: A-2\.'

step "words that do not stand in the promise are no verdict"
verdicts seen only A-2
sed -i.orig 's/| A unit that is not known is refused\./| Something else is said./' "$V"
rd s2 reviewer
expect_refused
verdicts seen only A-2
rd s2 reviewer
expect_exit 0
chk
expect_exit 0

step "done waits for the gate, the rules and the approval as it stands"
bfx oldrun "done" $RUN
expect_refused
# To keep a proposed rule is to ask for it, so these words do not close it.
human_says "Keep $RULE_TWO."
bfx word --quote "$LAST_HUMAN" --decline "$RULE_TWO"
expect_refused
human_says "I do not want $RULE_TWO."
bfx word --quote "$LAST_HUMAN" --decline "$RULE_TWO"
expect_exit 0
chk
expect_exit 0
expect_out 'declined after the move'
human_says "Yes, make it a rule that errors go to the error stream."
bfx verdict ask --proposal "$RULE_ONE" --quote "$LAST_HUMAN"
expect_exit 0
VT=$("${UTIL[@]}" token "$LAST_OUT" "$LAST_ALL")
printf -- '- factory/spaces/default/rules.md | asked | The words ask for this rule.\n' >"$WORK/rv.md"
as_agent judge-9 judge verdict give --token "$VT" --file "$WORK/rv.md"
expect_exit 0
expect_that "the rule stands in the rule file of the space" grep -q 'error stream' "$PROJECT/factory/spaces/default/rules.md"
if grep -qs 'error stream' "$PROJECT/CLAUDE.md"; then bad "no rule of the old run is one of the whole factory"; else ok "no rule of the old run is one of the whole factory"; fi
chk
expect_exit 0
expect_out_i 'in force'
bfx oldrun "done" $RUN
expect_refused
bfx gate open design --kind design
expect_exit 0
flow_approve_gate design "Yes, this is what I approved before."
cp "$D" "$WORK/approved.md"

step "a rule or answer item deleted after the yes ends no move"
python3 -I "$MUT" "$D" 't.replace("- W-3 | rule | Declined: Every number is a float.\n  from: P-2\n","")'
bfx oldrun "done" $RUN
expect_refused
cp "$WORK/approved.md" "$D"

step "an edit after the yes that the judge calls a fix"
change 's/No result is written with an exponent\./A result is never written with an exponent./'
bfx oldrun "done" $RUN
expect_refused
flow_verdict "A-1:fix"
flow_verdict_give
bfx oldrun "done" $RUN
expect_refused
verdicts seen only A-1
rd s3 reviewer
expect_exit 0
bfx oldrun "done" $RUN
expect_exit 0
bfx oldrun list
expect_out 'unitconv +moved'
bfx next
expect_no_out 'neither migrated nor set aside'
expect_that "the old run's folder is byte for byte as before" test "$BEFORE" = "$(old_sum)"
bfx log --verify
expect_exit 0
finish
