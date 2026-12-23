#!/usr/bin/env bash
set -u -o pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
# shellcheck source=lib.sh
. "$HERE/lib.sh"
# shellcheck source=setup.sh
. "$HERE/setup.sh"
# M-1 and M-2 (must NOT refuse): the engine never stops an edit. Records, the policy and the instructions are
# free for every session and agent. Editing, adding, removing a promise and editing the policy stop no command;
# the engine notes the policy edit on the list for the human.
begin m01-edits-never-stopped

new_scratch_project
reach_design_approved
POLICY=$PROJ/factory/policy.md      # FLAG: the policy is a data file Claude may edit; its name is a guess

step "M-1: the guard lets every session and agent edit the records, the policy and the instructions"
for who in "main:::" "builder:builder:agent-b1:" "reviewer:reviewer:agent-r1:"; do
  label=${who%%:*}; rest=${who#*:}; atype=${rest%%:*}; rest=${rest#*:}; aid=${rest%%:*}
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$RECORDS/design.md" "content=# x"
  expect_guard_allows "$label: a record"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$POLICY" "content=# policy"
  expect_guard_allows "$label: the policy"
  guard_call "$MAIN_SESSION" "$atype" "$aid" Write "file_path=$PROJ/.claude/skills/x/SKILL.md" "content=# skill"
  expect_guard_allows "$label: an instruction file"
  guard_bash "$MAIN_SESSION" "$atype" "$aid" "git add -A && git commit -m x"
  expect_guard_allows "$label: git commit"
done
write_records            # the Write above was only a guard question; the real records are as before

step "no command stops after an edit, an addition, a removal or a policy edit"
edit_promise N-1 "The tool prints the word hello, then a newline."
add_promise N-9 "The tool prints a final newline."
remove_promise N-3
printf '# Policy\n\nA merge may happen while the human is away.\n' >"$POLICY"
printf '# Where the work stands\n\n## Now\n\n- L-1 | item | The edits are in.\n' >"$(dirname "$RECORDS")/ledger.md"   # Claude writes the ledger file
git_commit_all "edits"
for c in "status" "next" "ledger --json" "log --verify" "waiting" "absent status"; do
  # shellcheck disable=SC2086
  bfx $c
  expect_ok "'$c' still runs"
done

step "the engine puts the policy edit on the list for the human"
as_main next
expect_out 'polic' "the checklist names the policy edit"
git_commit_all "the state before the gate"
give_verdicts fix "The same promise in more words."      # a gate waits for the judge's verdicts, not for the policy
bf_gate_open look-policy look
expect_ok "a look gate opens"
if grep -rqi 'polic' "$DATA"/gate-look-policy*; then ok "the page data of the gate names the policy edit"; else bad "the page data of the gate does not name the policy edit"; fi

summary
